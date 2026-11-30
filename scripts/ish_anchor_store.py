"""Offline iSH fixture: local enrollment, monotonic updates, and challenge signing."""

import argparse
import base64
import fcntl
import hashlib
import hmac
import json
import os
import re
import subprocess
import time
from pathlib import Path

ROOT = Path("/root/anchor-test/independent-fixture")
KEY = Path("/root/anchor-test/test-private.pem")
NAMESPACE = "fixture-iphone-anchor"
FINGERPRINT = "225bd8c3b0694bdc2bbea5791fb75aea531d9c7eb1b48eccd2ccf082ff17e7d2"
PRODUCTION_USE_ALLOWED = False


class StoreError(Exception):
    pass


def canonical(value):
    return json.dumps(value, ensure_ascii=True, sort_keys=True, separators=(",", ":")).encode("ascii")


def validate(pin):
    if (
        type(pin) is not dict
        or set(pin) != {"key", "version_id", "revision", "sha256"}
        or pin["key"] != "fixture/iphone-anchor"
        or type(pin["revision"]) is not int
        or not 1 <= pin["revision"] <= 2**64 - 1
        or pin["version_id"] != f"fixture-v{pin['revision']}"
        or type(pin["sha256"]) is not str
        or not re.fullmatch("[0-9a-f]{64}", pin["sha256"])
    ):
        raise StoreError("invalid_fixture_pin")
    return pin


def fixture_pin(revision, digest):
    return validate({
        "key": "fixture/iphone-anchor", "version_id": f"fixture-v{revision}",
        "revision": revision, "sha256": digest,
    })


def sync_directory(root):
    fd = os.open(root, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def envelope(pin):
    state = {"namespace": NAMESPACE, "fingerprint": FINGERPRINT, "pin": pin}
    return {"state": state, "sha256": hashlib.sha256(canonical(state)).hexdigest()}


def write_pending(root, pin):
    with (root / "pending").open("xb") as stream:
        stream.write(canonical(envelope(pin)))
        stream.flush()
        os.fsync(stream.fileno())
    sync_directory(root)
    # Leave the pending marker in place until the new state is durable.
    with (root / "next").open("xb") as stream:
        stream.write(canonical(envelope(pin)))
        stream.flush()
        os.fsync(stream.fileno())
    os.replace(root / "next", root / "state")
    sync_directory(root)
    (root / "pending").unlink()
    sync_directory(root)


def load_state(root):
    if any(os.path.lexists(root / name) for name in ("pending", "next")):
        raise StoreError("interrupted_update")
    with (root / "state").open("rb") as stream:
        data = stream.read(4097)
    if len(data) > 4096:
        raise StoreError("invalid_fixture_state")
    value = json.loads(data)
    if type(value) is not dict or type(value.get("state")) is not dict:
        raise StoreError("invalid_fixture_state")
    pin = validate(value["state"].get("pin"))
    if not hmac.compare_digest(data, canonical(envelope(pin))):
        raise StoreError("invalid_fixture_state")
    return pin


def operate(root, operation, value=None):
    if operation == "init-fixture":
        root.mkdir(mode=0o700)
        sync_directory(root.parent)
        lock_mode = "xb"
    else:
        lock_mode = "rb"
    with (root / "lock").open(lock_mode) as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if operation == "init-fixture":
            pin = fixture_pin(3, hashlib.sha256(b"fixture-anchor").hexdigest())
            write_pending(root, pin)
            return pin
        pin = load_state(root)
        if operation == "advance-fixture":
            proposed = validate(value)
            if proposed["revision"] <= pin["revision"]:
                raise StoreError("revision_not_increasing")
            write_pending(root, proposed)
            return proposed
        if operation in ("sign", "sign-report"):
            return sign_challenge(pin, *value, report=operation == "sign-report")
        raise StoreError("unknown_operation")


def challenge_checksum(nonce, expires_at):
    """Detect transfer errors independently of the signature verification."""
    return hashlib.sha256(canonical({
        "purpose": "rialo-iphone-challenge-transfer-v1",
        "namespace": NAMESPACE,
        "nonce": nonce,
        "expires_at": expires_at,
    })).hexdigest()


def sign_challenge(pin, nonce, expires_at, checksum, *, report=False):
    now = time.time()
    if not re.fullmatch("[0-9a-f]{64}", nonce) or not now < expires_at <= now + 600:
        raise StoreError("invalid_challenge")
    if not re.fullmatch("[0-9a-f]{64}", checksum) or not hmac.compare_digest(
        challenge_checksum(nonce, expires_at), checksum
    ):
        raise StoreError("challenge_checksum_mismatch")
    message = canonical({
        **pin, "purpose": "rialo-external-anchor-pin-v1",
        "namespace": NAMESPACE, "nonce": nonce, "expires_at": expires_at,
    })
    public = subprocess.run(
        ["openssl", "pkey", "-in", str(KEY), "-pubout", "-outform", "DER"],
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=15, check=True,
    ).stdout
    if not hmac.compare_digest(hashlib.sha256(public).hexdigest(), FINGERPRINT):
        raise StoreError("unexpected_fixture_key")
    signed = subprocess.run(
        ["openssl", "dgst", "-sha256", "-sign", str(KEY)],
        input=message, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=15, check=True,
    ).stdout
    if not 8 <= len(signed) <= 72 or time.time() >= expires_at:
        raise StoreError("signature_unavailable")
    encoded = base64.b64encode(signed).decode("ascii")
    if report:
        payload_hash = hashlib.sha256(message).hexdigest()
        signature_hash = hashlib.sha256(signed).hexdigest()
        return f"RIALO1 {payload_hash} {signature_hash} {encoded}"
    return encoded


def main():
    parser = argparse.ArgumentParser()
    commands = parser.add_subparsers(dest="operation", required=True)
    commands.add_parser("init-fixture")
    advance = commands.add_parser("advance-fixture")
    advance.add_argument("revision", type=int)
    advance.add_argument("sha256")
    for operation in ("sign", "sign-report"):
        sign = commands.add_parser(operation)
        sign.add_argument("nonce")
        sign.add_argument("expires_at", type=int)
        sign.add_argument("checksum")
    args = parser.parse_args()
    try:
        os.umask(0o077)
        value = None
        if args.operation == "advance-fixture":
            value = fixture_pin(args.revision, args.sha256)
        elif args.operation in ("sign", "sign-report"):
            value = (args.nonce, args.expires_at, args.checksum)
        result = operate(ROOT, args.operation, value)
        print(result if args.operation in ("sign", "sign-report") else "fixture state: OK")
        return 0
    except StoreError as error:
        print(f"fixture state: STOP ({error})")
    except (OSError, ValueError, subprocess.SubprocessError):
        print("fixture state: STOP (storage_or_signing_error)")
    return 1


if __name__ == "__main__":
    raise SystemExit(main())

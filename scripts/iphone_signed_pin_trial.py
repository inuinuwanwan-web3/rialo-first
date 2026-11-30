"""Interactive offline signature round trip for the enrolled iPhone test key."""

import argparse
import base64
import binascii
import hashlib
import hmac
import re
import shlex

from b2_external_anchor import AnchorPin, ReadError, TrustedPinSource
from ish_anchor_store import challenge_checksum
from signed_trusted_pin import SignedPin, SignedTrustedPinSource, signing_bytes

NAMESPACE = "fixture-iphone-anchor"
PIN = AnchorPin("fixture/iphone-anchor", "fixture-v3", 3, hashlib.sha256(b"fixture-anchor").hexdigest())
PUBLIC_KEY = b"""-----BEGIN PUBLIC KEY-----
MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEBwo3utdG44vKN5+hEouU6RBo+eNi
F00ZZEEZ8pfbdsP4+II6WqHvRYSoQwBkyXlQGrZRmJh0d3ehdmUnXOR7+Q==
-----END PUBLIC KEY-----
"""
FINGERPRINT = "225bd8c3b0694bdc2bbea5791fb75aea531d9c7eb1b48eccd2ccf082ff17e7d2"


TRIAL_AGE_SECONDS = 600
TEST_KEY_PATH = "/root/anchor-test/test-private.pem"


class _TrialPinSource(SignedTrustedPinSource):
    _challenge_age_seconds = TRIAL_AGE_SECONDS


def iphone_command(challenge):
    payload = shlex.quote(signing_bytes(challenge, PIN).decode("ascii"))
    return (
        f"printf '%s' {payload} | "
        f"openssl dgst -sha256 -sign {shlex.quote(TEST_KEY_PATH)} | "
        'openssl base64 -A; printf "\\n"'
    )


def managed_command(challenge, *, report=False):
    checksum = challenge_checksum(challenge.nonce, challenge.expires_at)
    operation = "sign-report" if report else "sign"
    return (
        f"python3 /root/anchor-test/ish_anchor_store.py {operation} "
        f"{challenge.nonce} {challenge.expires_at} {checksum}"
    )


def parse_signature_report(line, challenge):
    if len(line) > 240:
        raise ReadError("signature_report_invalid")
    fields = line.split()
    if len(fields) != 4 or fields[0] != "RIALO1" or any(
        re.fullmatch("[0-9a-f]{64}", digest) is None for digest in fields[1:3]
    ):
        raise ReadError("signature_report_invalid")
    _, payload_hash, signature_hash, encoded = fields
    try:
        der = base64.b64decode(encoded, validate=True)
    except (ValueError, binascii.Error):
        raise ReadError("signature_report_invalid") from None
    if not 8 <= len(der) <= 72:
        raise ReadError("signature_report_invalid")
    if not hmac.compare_digest(hashlib.sha256(der).hexdigest(), signature_hash):
        raise ReadError("signature_transfer_mismatch")
    expected = hashlib.sha256(signing_bytes(challenge, PIN)).hexdigest()
    if not hmac.compare_digest(expected, payload_hash):
        raise ReadError("signature_payload_mismatch")
    return SignedPin(challenge, PIN, encoded)


def exchange_report(challenge):
    print("Paste the next line into iSH:", flush=True)
    print(managed_command(challenge, report=True), flush=True)
    line = input(f"Paste the entire RIALO1 line within {TRIAL_AGE_SECONDS} seconds: ")
    return parse_signature_report(line, challenge)


def exchange(challenge, *, managed=False):
    print("Paste the next line into iSH:", flush=True)
    command = managed_command(challenge) if managed else iphone_command(challenge)
    print(command, flush=True)
    signature = input(f"Paste the Base64 signature within {TRIAL_AGE_SECONDS} seconds: ").strip()
    return SignedPin(challenge, PIN, signature)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--managed", action="store_true", help="sign from the independently stored iSH fixture")
    args = parser.parse_args()
    try:
        source: TrustedPinSource = _TrialPinSource(
            PUBLIC_KEY, FINGERPRINT, lambda challenge: exchange(challenge, managed=args.managed),
            lambda namespace: PIN.revision if namespace == NAMESPACE else None,
        )
        verified = source(NAMESPACE) == PIN
    except (ReadError, KeyboardInterrupt):
        verified = False
    print("iPhone signature round trip:", "PASS" if verified else "FAIL")
    return 0 if verified else 1


if __name__ == "__main__":
    raise SystemExit(main())

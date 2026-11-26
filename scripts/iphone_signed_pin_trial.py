"""Interactive offline signature round trip for the enrolled iPhone test key."""

import argparse
import hashlib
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


def managed_command(challenge):
    checksum = challenge_checksum(challenge.nonce, challenge.expires_at)
    return (
        "python3 /root/anchor-test/ish_anchor_store.py sign "
        f"{challenge.nonce} {challenge.expires_at} {checksum}"
    )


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

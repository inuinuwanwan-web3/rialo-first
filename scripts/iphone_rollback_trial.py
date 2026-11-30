"""Offline fixture rehearsal with an optional, explicitly approved iSH signature."""

import argparse
import hashlib

from b2_external_anchor import AnchorPin, ReadError
from iphone_signed_pin_trial import FINGERPRINT, NAMESPACE, PIN, PUBLIC_KEY, _TrialPinSource, exchange_report
from registry_checkpoint_fixture import checkpoint_bytes, verify_fixture_pair

PRODUCTION_USE_ALLOWED = False
CURRENT_REGISTRY = b"fixture-anchor"
OLD_REGISTRY = b"fixture-anchor revision 2"
OLD_PIN = AnchorPin(PIN.key, "fixture-v2", 2, hashlib.sha256(OLD_REGISTRY).hexdigest())


def rehearse(pin_source):
    current_checkpoint = checkpoint_bytes(PIN)
    old_checkpoint = checkpoint_bytes(OLD_PIN)
    current = verify_fixture_pair(CURRENT_REGISTRY, current_checkpoint, pin_source)
    if current != PIN:
        raise ReadError("unexpected_trial_pin")
    # Hold the verified pin only within this rehearsal. The second comparison
    # models a local restore during the same trial, without a second signature.
    try:
        verify_fixture_pair(OLD_REGISTRY, old_checkpoint, lambda _: current)
    except ReadError as error:
        if error.args == ("registry_and_checkpoint_mismatch",):
            return
        raise
    raise ReadError("rollback_was_accepted")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--approved-phone-signature", action="store_true")
    args = parser.parse_args()
    try:
        # Prove the old pair would pass if the authority were also old.
        verify_fixture_pair(OLD_REGISTRY, checkpoint_bytes(OLD_PIN), lambda _: OLD_PIN)
        if not args.approved_phone_signature:
            rehearse(lambda _: PIN)
            print("Synthetic rehearsal: PASS (no challenge issued)")
            return 0
        report_status = "signature_report_unavailable"

        def receive(challenge):
            nonlocal report_status
            try:
                report = exchange_report(challenge)
            except ReadError as error:
                report_status = str(error)
                raise
            report_status = "signature_or_freshness_rejected"
            return report

        source = _TrialPinSource(
            PUBLIC_KEY, FINGERPRINT, receive,
            lambda namespace: PIN.revision if namespace == NAMESPACE else None,
        )
        try:
            rehearse(source)
        except ReadError as error:
            if error.args == ("trusted_anchor_pin_unavailable",):
                print(f"Signature verification stopped: {report_status}")
            raise
    except (ReadError, KeyboardInterrupt):
        print("iPhone rollback rehearsal: FAIL")
        return 1
    print("Current Registry/Checkpoint: PASS")
    print("Simultaneous rollback rejected: PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

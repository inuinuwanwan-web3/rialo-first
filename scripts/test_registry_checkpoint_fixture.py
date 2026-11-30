import base64
import hashlib
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec

import ish_anchor_store as ish
from b2_external_anchor import AnchorPin, ReadError
from registry_checkpoint_fixture import checkpoint_bytes, verify_fixture_pair
from signed_trusted_pin import EnrolledTrustedPinSource, IndependentEnrollment, SignedPin


class RegistryCheckpointFixtureTests(unittest.TestCase):
    def setUp(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.phone = root / "independent-iphone"
        self.registry = root / "registry"
        self.checkpoint = root / "checkpoint"
        self.old_registry = b"fixture-anchor"
        self.new_registry = b"fixture-anchor revision 4"
        self.old_pin = self.pin(3, self.old_registry)
        self.new_pin = self.pin(4, self.new_registry)
        ish.operate(self.phone, "init-fixture")
        ish.operate(self.phone, "advance-fixture", ish.fixture_pin(4, self.new_pin.digest))
        self.restore(self.new_registry, self.new_pin)

        # Test-only in-memory key. Local OpenSSL calls are mocked below.
        self.key = ec.generate_private_key(ec.SECP256R1())
        public = self.key.public_key()
        self.der = public.public_bytes(serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo)
        self.pem = public.public_bytes(serialization.Encoding.PEM, serialization.PublicFormat.SubjectPublicKeyInfo)
        self.fingerprint = hashlib.sha256(self.der).hexdigest()
        self.sign_calls = 0

    @staticmethod
    def pin(revision, registry):
        return AnchorPin("fixture/iphone-anchor", f"fixture-v{revision}", revision,
                         hashlib.sha256(registry).hexdigest())

    def restore(self, registry, checkpoint_pin):
        self.registry.write_bytes(registry)
        self.checkpoint.write_bytes(checkpoint_bytes(checkpoint_pin))

    def enrollment(self, namespace):
        if namespace != ish.NAMESPACE:
            return None
        pin = ish.load_state(self.phone)
        return IndependentEnrollment(
            self.fingerprint, AnchorPin(pin["key"], pin["version_id"], pin["revision"], pin["sha256"])
        )

    def openssl(self, args, *, input=None, **kwargs):
        if args[1] == "pkey":
            return subprocess.CompletedProcess(args, 0, stdout=self.der)
        self.sign_calls += 1
        return subprocess.CompletedProcess(
            args, 0, stdout=self.key.sign(input, ec.ECDSA(hashes.SHA256()))
        )

    def exchange(self, challenge, *, corrupt_checksum=False):
        enrolled = self.enrollment(challenge.namespace)
        checksum = ish.challenge_checksum(challenge.nonce, challenge.expires_at)
        if corrupt_checksum:
            checksum = ("0" if checksum[0] != "0" else "1") + checksum[1:]
        fixture = ish.load_state(self.phone)
        with patch.object(ish, "FINGERPRINT", self.fingerprint), patch.object(
            ish.subprocess, "run", side_effect=self.openssl,
        ):
            signature = ish.sign_challenge(fixture, challenge.nonce, challenge.expires_at, checksum)
        return SignedPin(challenge, enrolled.pin, signature)

    def verify(self, exchange=None):
        source = EnrolledTrustedPinSource(self.pem, self.enrollment, exchange or self.exchange)
        return verify_fixture_pair(self.registry.read_bytes(), self.checkpoint.read_bytes(), source)

    def test_current_registry_and_checkpoint_are_accepted(self):
        self.assertEqual(self.verify(), self.new_pin)
        self.assertEqual(self.sign_calls, 1)

    def test_registry_only_rollback_is_rejected(self):
        self.registry.write_bytes(self.old_registry)
        with self.assertRaisesRegex(ReadError, "^registry_mismatch$"):
            self.verify()

    def test_checkpoint_only_rollback_is_rejected(self):
        self.checkpoint.write_bytes(checkpoint_bytes(self.old_pin))
        with self.assertRaisesRegex(ReadError, "^checkpoint_mismatch$"):
            self.verify()

    def test_matching_old_pair_is_rejected_against_current_iphone_state(self):
        self.restore(self.old_registry, self.old_pin)
        with self.assertRaisesRegex(ReadError, "^registry_and_checkpoint_mismatch$"):
            self.verify()
        self.assertEqual(self.enrollment(ish.NAMESPACE).pin, self.new_pin)

    def test_valid_previous_signature_is_rejected_on_fresh_challenge(self):
        from dataclasses import replace

        captured = []

        def record(challenge):
            captured.append(self.exchange(challenge))
            return captured[-1]

        self.assertEqual(self.verify(record), self.new_pin)
        with self.assertRaisesRegex(ReadError, "^trusted_anchor_pin_unavailable$"):
            self.verify(lambda challenge: replace(captured[0], challenge=challenge))
        self.assertEqual(self.sign_calls, 1)

    def test_signature_and_checksum_tampering_are_rejected(self):
        def bad_signature(challenge):
            response = self.exchange(challenge)
            der = base64.b64decode(response.signature_base64, validate=True)
            altered = der[:-1] + bytes([der[-1] ^ 1])
            return SignedPin(challenge, response.pin, base64.b64encode(altered).decode("ascii"))

        with self.assertRaisesRegex(ReadError, "^trusted_anchor_pin_unavailable$"):
            self.verify(bad_signature)
        with self.assertRaisesRegex(ReadError, "^trusted_anchor_pin_unavailable$"):
            self.verify(lambda challenge: self.exchange(challenge, corrupt_checksum=True))
        self.assertEqual(self.sign_calls, 1)

    def test_missing_independent_anchor_stops_without_signature(self):
        (self.phone / "state").unlink()
        with self.assertRaisesRegex(ReadError, "^trusted_anchor_pin_unavailable$"):
            self.verify()
        self.assertEqual(self.sign_calls, 0)


    def test_live_rehearsal_uses_one_verified_pin_for_both_snapshots(self):
        from unittest.mock import Mock

        from iphone_rollback_trial import NAMESPACE, PIN, rehearse

        source = Mock(return_value=PIN)
        rehearse(source)
        source.assert_called_once_with(NAMESPACE)
        source.return_value = None
        with self.assertRaisesRegex(ReadError, "^trusted_anchor_pin_unavailable$"):
            rehearse(source)

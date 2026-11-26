import base64
import hashlib
import unittest
from dataclasses import replace
from unittest.mock import Mock

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec

from b2_external_anchor import AnchorPin, ReadError, read_anchor_for_consumer
from signed_trusted_pin import (
    EnrolledTrustedPinSource, IndependentEnrollment, SignedPin, SignedTrustedPinSource, signing_bytes,
)


class SignedTrustedPinTests(unittest.TestCase):
    def setUp(self):
        # Test-only ephemeral key in memory.
        self.key = ec.generate_private_key(ec.SECP256R1())
        public = self.key.public_key()
        self.pem = public.public_bytes(serialization.Encoding.PEM, serialization.PublicFormat.SubjectPublicKeyInfo)
        der = public.public_bytes(serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo)
        self.fingerprint = hashlib.sha256(der).hexdigest()
        self.pin = AnchorPin("fixture/anchor", "v3", 3, "a" * 64)
        self.clock = Mock(return_value=1000)
        self.floor = Mock(return_value=3)

    def sign(self, challenge, pin=None, key=None):
        pin = self.pin if pin is None else pin
        key = self.key if key is None else key
        signature = key.sign(signing_bytes(challenge, pin), ec.ECDSA(hashes.SHA256()))
        return SignedPin(challenge, pin, base64.b64encode(signature).decode("ascii"))

    def source(self, exchange):
        return SignedTrustedPinSource(self.pem, self.fingerprint, exchange, self.floor, clock=self.clock)

    def test_valid_signature(self):
        self.assertEqual(self.source(self.sign)("fixture"), self.pin)
        self.floor.assert_called_once_with("fixture")

    def test_namespace_and_challenge_substitution_rejected(self):
        for change in ({"namespace": "other"}, {"nonce": "0" * 64}, {"expires_at": 5000}):
            with self.subTest(change=change):
                self.assertIsNone(self.source(lambda c: self.sign(replace(c, **change)))("fixture"))

    def test_expiration_and_backward_clock_rejected(self):
        for received in (1120, 999):
            self.clock.side_effect = [1000, received]
            self.assertIsNone(self.source(self.sign)("fixture"))

    def test_signed_older_revision_rejected(self):
        self.assertIsNone(self.source(lambda c: self.sign(c, replace(self.pin, revision=2)))("fixture"))

    def test_signed_response_cannot_be_replayed(self):
        cached = []
        def exchange(challenge):
            if not cached:
                cached.append(self.sign(challenge))
            return cached[0]
        source = self.source(exchange)
        self.assertEqual(source("fixture"), self.pin)
        self.assertIsNone(source("fixture"))

    def test_public_key_substitution_rejected(self):
        other = ec.generate_private_key(ec.SECP256R1())
        other_pem = other.public_key().public_bytes(
            serialization.Encoding.PEM, serialization.PublicFormat.SubjectPublicKeyInfo
        )
        with self.assertRaisesRegex(ReadError, "untrusted_pin_public_key"):
            SignedTrustedPinSource(other_pem, self.fingerprint, self.sign, self.floor)
        self.assertIsNone(self.source(lambda c: self.sign(c, key=other))("fixture"))

    def test_tampering_and_invalid_base64_rejected(self):
        for transform in (
            lambda r: replace(r, pin=replace(r.pin, digest="b" * 64)),
            lambda r: replace(r, signature_base64="!"),
        ):
            self.assertIsNone(self.source(lambda c: transform(self.sign(c)))("fixture"))

    def test_unavailable_independent_revision_blocks_consumer_reads(self):
        inventory, evidence, exchange = Mock(), Mock(), Mock()
        self.floor.return_value = None
        with self.assertRaisesRegex(ReadError, "trusted_anchor_pin_unavailable"):
            read_anchor_for_consumer("fixture", self.source(exchange), inventory, evidence, now=None)
        exchange.assert_not_called()
        inventory.list_object_versions.assert_not_called()
        evidence.assert_not_called()


    def test_exact_independent_enrollment_accepts_only_current_pin(self):
        state = IndependentEnrollment(self.fingerprint, self.pin)
        for offered in (self.pin, replace(self.pin, revision=4), replace(self.pin, digest="b" * 64)):
            source = EnrolledTrustedPinSource(self.pem, lambda _: state, lambda c: self.sign(c, offered))
            self.assertEqual(source("fixture"), self.pin if offered == self.pin else None)

    def test_rolled_back_registry_and_checkpoint_cannot_supply_current_pin(self):
        old = replace(self.pin, version_id="v2", revision=2, digest="b" * 64)
        registry = checkpoint = old
        inventory, evidence = Mock(), Mock()
        state = IndependentEnrollment(self.fingerprint, self.pin)
        source = EnrolledTrustedPinSource(
            self.pem, lambda _: state, lambda challenge: self.sign(challenge, checkpoint),
        )
        self.assertEqual(registry, checkpoint)
        with self.assertRaisesRegex(ReadError, "trusted_anchor_pin_unavailable"):
            read_anchor_for_consumer("fixture", source, inventory, evidence, now=None)
        inventory.list_object_versions.assert_not_called()
        evidence.assert_not_called()

    def test_stale_public_key_after_rotation_is_rejected_before_exchange(self):
        new_key = ec.generate_private_key(ec.SECP256R1()).public_key()
        der = new_key.public_bytes(serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo)
        state = IndependentEnrollment(hashlib.sha256(der).hexdigest(), self.pin)
        exchange = Mock()
        source = EnrolledTrustedPinSource(self.pem, lambda _: state, exchange)
        self.assertIsNone(source("fixture"))
        exchange.assert_not_called()

    def test_changed_or_missing_enrollment_fails_closed(self):
        state = IndependentEnrollment(self.fingerprint, self.pin)
        for updated in (None, replace(state, pin=replace(self.pin, revision=4))):
            source = EnrolledTrustedPinSource(
                self.pem, Mock(side_effect=(state, updated)), self.sign,
            )
            self.assertIsNone(source("fixture"))

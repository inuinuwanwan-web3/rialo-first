import base64
import hashlib
import io
import subprocess
import unittest
from contextlib import redirect_stdout
from unittest.mock import patch

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec

import iphone_rollback_trial as rollback
import iphone_signed_pin_trial as trial
import ish_anchor_store as ish
from b2_external_anchor import ReadError
from signed_trusted_pin import PinChallenge


class IPhoneSignatureReportTests(unittest.TestCase):
    def setUp(self):
        self.challenge = PinChallenge(trial.NAMESPACE, "1" * 64, 1600)
        self.key = ec.generate_private_key(ec.SECP256R1())
        public = self.key.public_key()
        self.pem = public.public_bytes(serialization.Encoding.PEM, serialization.PublicFormat.SubjectPublicKeyInfo)
        self.der = public.public_bytes(serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo)
        self.fingerprint = hashlib.sha256(self.der).hexdigest()
        self.pin = ish.fixture_pin(trial.PIN.revision, trial.PIN.digest)

    def report(self):
        def openssl(args, *, input=None, **kwargs):
            output = self.der if args[1] == "pkey" else self.key.sign(input, ec.ECDSA(hashes.SHA256()))
            return subprocess.CompletedProcess(args, 0, stdout=output)

        with patch.object(ish.time, "time", return_value=1000), patch.object(
            ish, "FINGERPRINT", self.fingerprint
        ), patch.object(ish.subprocess, "run", side_effect=openssl) as command:
            report = ish.sign_challenge(
                self.pin, self.challenge.nonce, self.challenge.expires_at,
                ish.challenge_checksum(self.challenge.nonce, self.challenge.expires_at), report=True,
            )
        self.assertEqual(command.call_count, 2)
        return report

    def run_trial(self, line, *, received=1001):
        clock = iter((1000, received))
        # Use the real timed verifier, replacing only the fixture key, clock, and nonce.
        def factory(_pem, _fingerprint, exchange, minimum):
            return trial._TrialPinSource(
                self.pem, self.fingerprint, exchange, minimum, clock=lambda: next(clock),
            )
        with patch.object(rollback, "_TrialPinSource", side_effect=factory), patch(
            "signed_trusted_pin.secrets.token_hex", return_value=self.challenge.nonce
        ), patch("sys.argv", ["trial", "--approved-phone-signature"]), patch(
            "builtins.input", return_value=line
        ), redirect_stdout(io.StringIO()) as output:
            code = rollback.main()
        return code, output.getvalue()

    @staticmethod
    def alter_signature(line, *, replace_hash):
        fields = line.split()
        der = base64.b64decode(fields[3], validate=True)
        altered = der[:-1] + bytes([der[-1] ^ 1])
        fields[3] = base64.b64encode(altered).decode("ascii")
        if replace_hash:
            fields[2] = hashlib.sha256(altered).hexdigest()
        return " ".join(fields)

    def test_report_accepts_valid_signature_and_rejects_rollback(self):
        code, output = self.run_trial(self.report())
        self.assertEqual(code, 0)
        self.assertIn("sign-report", output)
        self.assertIn("Current Registry/Checkpoint: PASS", output)
        self.assertIn("Simultaneous rollback rejected: PASS", output)

    def test_signature_transfer_mismatch_is_reported(self):
        code, output = self.run_trial(self.alter_signature(self.report(), replace_hash=False))
        self.assertEqual(code, 1)
        self.assertIn("signature_transfer_mismatch", output)

    def test_payload_mismatch_and_malformed_report_are_rejected(self):
        fields = self.report().split()
        fields[1] = "0" * 64
        for line, reason in ((" ".join(fields), "signature_payload_mismatch"),
                             ("RIALO1", "signature_report_invalid")):
            with self.assertRaisesRegex(ReadError, reason):
                trial.parse_signature_report(line, self.challenge)

    def test_matching_hashes_do_not_bypass_ecdsa_or_expiry(self):
        cryptographic_failure = self.alter_signature(self.report(), replace_hash=True)
        for line, received in ((cryptographic_failure, 1001), (self.report(), 1600)):
            code, output = self.run_trial(line, received=received)
            self.assertEqual(code, 1)
            self.assertIn("signature_or_freshness_rejected", output)

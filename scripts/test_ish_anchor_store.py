import hashlib
import shlex
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import ish_anchor_store as store
import iphone_signed_pin_trial as trial
from signed_trusted_pin import PinChallenge, signing_bytes


class IshAnchorStoreTests(unittest.TestCase):
    def setUp(self):
        directory = self.enterContext(tempfile.TemporaryDirectory())
        self.root = Path(directory) / "fixture"

    def init(self):
        return store.operate(self.root, "init-fixture")

    def test_monotonic_updates_and_no_reinitialization(self):
        self.assertEqual(self.init()["revision"], 3)
        newer = store.fixture_pin(4, "a" * 64)
        self.assertEqual(store.operate(self.root, "advance-fixture", newer), newer)
        for pin in (store.fixture_pin(3, "a" * 64), store.fixture_pin(4, "b" * 64)):
            with self.assertRaisesRegex(store.StoreError, "revision_not_increasing"):
                store.operate(self.root, "advance-fixture", pin)
        with self.assertRaises(FileExistsError):
            self.init()
        self.assertEqual(store.load_state(self.root), newer)

    def test_interrupted_replace_stops_read_sign_and_update(self):
        self.init()
        newer = store.fixture_pin(4, "a" * 64)
        with patch.object(store.os, "replace", side_effect=OSError):
            with self.assertRaises(OSError):
                store.operate(self.root, "advance-fixture", newer)
        with patch.object(store, "sign_challenge") as sign:
            with self.assertRaisesRegex(store.StoreError, "interrupted_update"):
                store.operate(self.root, "sign", ("0" * 64, 1200, "0" * 64))
            sign.assert_not_called()
        with self.assertRaisesRegex(store.StoreError, "interrupted_update"):
            store.operate(self.root, "advance-fixture", newer)

    def test_corruption_and_missing_state_fail_closed(self):
        self.init()
        state = self.root / "state"
        data = state.read_bytes()
        state.write_bytes(data.replace(b"fixture-v3", b"fixture-v4"))
        with self.assertRaises(store.StoreError):
            store.load_state(self.root)
        state.unlink()
        with self.assertRaises(FileNotFoundError):
            store.operate(self.root, "sign", ("0" * 64, 1200, "0" * 64))
        with self.assertRaises(FileExistsError):
            self.init()

    def test_signature_input_matches_wsl_and_uses_existing_key_path(self):
        pin = self.init()
        challenge = PinChallenge(trial.NAMESPACE, "1" * 64, 1200)
        fake_public = b"fixture public bytes"
        fingerprint = hashlib.sha256(fake_public).hexdigest()
        with patch.object(store, "FINGERPRINT", fingerprint), patch.object(store.time, "time", return_value=1000):
            with patch.object(store.subprocess, "run", side_effect=(
                subprocess.CompletedProcess([], 0, stdout=fake_public),
                subprocess.CompletedProcess([], 0, stdout=b"fixture-signature"),
            )) as run:
                nonce, expires, checksum = shlex.split(trial.managed_command(challenge))[-3:]
                signature = store.sign_challenge(pin, nonce, int(expires), checksum)
        self.assertTrue(signature)
        self.assertEqual(run.call_args.kwargs["input"], signing_bytes(challenge, trial.PIN))
        self.assertEqual(run.call_args.args[0][-1], "/root/anchor-test/test-private.pem")

    def test_sign_rejects_wrong_key_and_invalid_challenge(self):
        pin = self.init()
        with patch.object(store.time, "time", return_value=1000):
            with patch.object(store.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, stdout=b"wrong")) as run:
                for nonce, expires in (("bad", 1200), ("1" * 64, 1000), ("1" * 64, 1601)):
                    with self.assertRaisesRegex(store.StoreError, "invalid_challenge"):
                        store.sign_challenge(pin, nonce, expires, store.challenge_checksum(nonce, expires))
                run.assert_not_called()
                with self.assertRaisesRegex(store.StoreError, "unexpected_fixture_key"):
                    store.sign_challenge(pin, "1" * 64, 1200, store.challenge_checksum("1" * 64, 1200))
                run.assert_called_once()


    def test_transferred_nonce_expiry_and_checksum_corruption_stop_before_key_use(self):
        pin = self.init()
        nonce = "00f748a7a186df677b8296edb512cb304d932324a64ab740ce97cf306e4cd380"
        changed_nonce = nonce[:31] + "9" + nonce[32:55] + "8" + nonce[56:]
        expires = 1200
        checksum = store.challenge_checksum(nonce, expires)
        changed_checksum = ("1" if checksum[0] == "0" else "0") + checksum[1:]
        with patch.object(store.time, "time", return_value=1000), patch.object(store.subprocess, "run") as run:
            for args in (
                (changed_nonce, expires, checksum),
                (nonce, expires + 1, checksum),
                (nonce, expires, changed_checksum),
                (nonce, expires, ""),
            ):
                with self.subTest(args=args), self.assertRaisesRegex(
                    store.StoreError, "challenge_checksum_mismatch"
                ):
                    store.sign_challenge(pin, *args)
            run.assert_not_called()

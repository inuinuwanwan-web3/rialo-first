"""P-256 verification adapter for an independently managed anchor pin."""

import base64
import hashlib
import hmac
import json
import re
import secrets
import time
from dataclasses import dataclass, field
from typing import Callable

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec

from b2_external_anchor import AnchorPin, ReadError

PRODUCTION_USE_ALLOWED = False
MAX_AGE_SECONDS = 120


@dataclass(frozen=True)
class PinChallenge:
    namespace: str
    nonce: str
    expires_at: int


@dataclass(frozen=True)
class SignedPin:
    challenge: PinChallenge
    pin: AnchorPin
    signature_base64: str = field(repr=False)


def signing_bytes(challenge: PinChallenge, pin: AnchorPin) -> bytes:
    """Canonical ASCII JSON, sorted keys, compact separators, no final newline."""
    return json.dumps(
        {
            "purpose": "rialo-external-anchor-pin-v1",
            "namespace": challenge.namespace,
            "nonce": challenge.nonce,
            "expires_at": challenge.expires_at,
            "key": pin.key,
            "version_id": pin.version_id,
            "revision": pin.revision,
            "sha256": pin.digest,
        },
        ensure_ascii=True, sort_keys=True, separators=(",", ":"), allow_nan=False,
    ).encode("ascii")


def _valid_text(value, max_bytes):
    return (
        type(value) is str
        and bool(value)
        and len(value) <= max_bytes
        and value.isprintable()
        and len(value.encode("utf-8")) <= max_bytes
    )


class SignedTrustedPinSource:
    """Verify a fresh response using a separately enrolled public-key fingerprint."""

    _challenge_age_seconds = MAX_AGE_SECONDS

    def __init__(
        self,
        public_key_pem: bytes,
        trusted_fingerprint: str,
        exchange: Callable[[PinChallenge], SignedPin],
        minimum_revision: Callable[[str], int | None],
        *,
        clock: Callable[[], float] = time.time,
    ):
        try:
            key = serialization.load_pem_public_key(public_key_pem)
            if not isinstance(key, ec.EllipticCurvePublicKey) or not isinstance(key.curve, ec.SECP256R1):
                raise ValueError
            der = key.public_bytes(serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo)
            if not hmac.compare_digest(hashlib.sha256(der).hexdigest(), trusted_fingerprint):
                raise ValueError
        except (TypeError, ValueError):
            raise ReadError("untrusted_pin_public_key") from None
        self._key = key
        self._exchange = exchange
        self._minimum_revision = minimum_revision
        self._clock = clock

    def __call__(self, namespace: str) -> AnchorPin | None:
        try:
            return self._read(namespace)
        except Exception:
            return None

    def _read(self, namespace):
        if not _valid_text(namespace, 256):
            return None
        minimum = self._minimum_revision(namespace)
        if type(minimum) is not int or not 0 <= minimum <= 2**64 - 1:
            return None
        issued = self._clock()
        challenge = PinChallenge(namespace, secrets.token_hex(32), int(issued) + self._challenge_age_seconds)
        response = self._exchange(challenge)
        received = self._clock()
        if (
            type(response) is not SignedPin
            or type(response.challenge) is not PinChallenge
            or type(response.challenge.expires_at) is not int
            or response.challenge != challenge
            or not issued <= received < challenge.expires_at
        ):
            return None
        pin = response.pin
        if (
            type(pin) is not AnchorPin
            or not _valid_text(pin.key, 1024)
            or not _valid_text(pin.version_id, 1024)
            or type(pin.revision) is not int
            or not minimum <= pin.revision <= 2**64 - 1
            or type(pin.digest) is not str
            or not re.fullmatch("[0-9a-f]{64}", pin.digest)
            or type(response.signature_base64) is not str
            or not 1 <= len(response.signature_base64) <= 100
        ):
            return None
        signature = base64.b64decode(response.signature_base64, validate=True)
        try:
            self._key.verify(signature, signing_bytes(challenge, pin), ec.ECDSA(hashes.SHA256()))
        except InvalidSignature:
            return None
        return pin


@dataclass(frozen=True)
class IndependentEnrollment:
    """Current enrollment obtained independently of Registry and Checkpoint."""

    fingerprint: str
    pin: AnchorPin


class EnrolledTrustedPinSource:
    """Bind a challenge response to the exact current independent enrollment."""

    def __init__(
        self,
        public_key_pem: bytes,
        enrollment: Callable[[str], IndependentEnrollment | None],
        exchange: Callable[[PinChallenge], SignedPin],
    ):
        self._public_key_pem = public_key_pem
        self._enrollment = enrollment
        self._exchange = exchange

    def __call__(self, namespace: str) -> AnchorPin | None:
        try:
            before = self._enrollment(namespace)
            if not isinstance(before, IndependentEnrollment) or not isinstance(before.pin, AnchorPin):
                return None
            source = SignedTrustedPinSource(
                self._public_key_pem, before.fingerprint, self._exchange,
                lambda _: before.pin.revision,
            )
            verified = source(namespace)
            if verified != before.pin or self._enrollment(namespace) != before:
                return None
            return verified
        except Exception:
            return None

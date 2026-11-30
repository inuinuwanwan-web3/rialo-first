"""Offline admission check for paired Registry and Checkpoint fixture snapshots."""

import hashlib
import hmac

from b2_external_anchor import AnchorPin, ReadError, TrustedPinSource
from ish_anchor_store import NAMESPACE, canonical

PRODUCTION_USE_ALLOWED = False
MAX_SNAPSHOT_BYTES = 64 * 1024


def checkpoint_bytes(pin: AnchorPin) -> bytes:
    return canonical({
        "scope": "offline-registry-checkpoint-fixture-v1",
        "namespace": NAMESPACE,
        "key": pin.key,
        "version_id": pin.version_id,
        "revision": pin.revision,
        "registry_sha256": pin.digest,
    })


def verify_fixture_pair(
    registry: bytes, checkpoint: bytes, pin_source: TrustedPinSource,
) -> AnchorPin:
    """Verify the supplied immutable snapshots against the independent current pin."""
    if any(type(data) is not bytes or not 1 <= len(data) <= MAX_SNAPSHOT_BYTES
           for data in (registry, checkpoint)):
        raise ReadError("invalid_fixture_snapshot")
    try:
        pin = pin_source(NAMESPACE)
    except Exception:
        raise ReadError("trusted_anchor_pin_unavailable") from None
    if type(pin) is not AnchorPin:
        raise ReadError("trusted_anchor_pin_unavailable")

    # Compare against the independent pin even when both local copies agree.
    registry_matches = hashlib.sha256(registry).hexdigest() == pin.digest
    checkpoint_matches = hmac.compare_digest(checkpoint, checkpoint_bytes(pin))
    if not registry_matches or not checkpoint_matches:
        reason = (
            "registry_and_checkpoint_mismatch" if not registry_matches and not checkpoint_matches
            else "registry_mismatch" if not registry_matches else "checkpoint_mismatch"
        )
        raise ReadError(reason)
    return pin

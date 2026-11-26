"""Offline read-only integration between a B2 inventory and a pinned anchor.

The version evidence interface has no live implementation. The caller must
supply the pin from independent trusted state and inject the evidence reader.
"""

from __future__ import annotations

import hashlib
import hmac
import re
from dataclasses import dataclass, field
from datetime import datetime
from typing import Protocol

from b2_readonly_reader import B2Reader, ListingPage, MAX_BODY, ObjectEntry, ReadError

PRODUCTION_USE_ALLOWED = False


@dataclass(frozen=True)
class AnchorPin:
    key: str = field(repr=False)
    version_id: str = field(repr=False)
    revision: int
    digest: str = field(repr=False)


@dataclass(frozen=True)
class VersionEvidence:
    key: str = field(repr=False)
    version_id: str = field(repr=False)
    revision: int
    payload: bytes = field(repr=False)
    retain_until: datetime
    retention_mode: str
    delete_marker: bool


class VersionEvidenceReader(Protocol):
    def __call__(self, key: str, version_id: str) -> VersionEvidence: ...


def read_version_evidence(reader: B2Reader, key: str, version_id: str) -> VersionEvidence:
    payload, headers = reader.read_version_fixture(key, version_id)
    version = headers["x-amz-version-id"]
    marker = headers["x-amz-delete-marker"]
    mode = headers["x-amz-object-lock-mode"]
    expires = headers["x-amz-object-lock-retain-until-date"]
    revision = headers["x-amz-meta-anchor-revision"]
    if (
        version != version_id
        or marker not in (None, "false")
        or mode not in ("COMPLIANCE", "GOVERNANCE")
        or not isinstance(expires, str)
        or not re.fullmatch(
            r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]{1,6})?(?:Z|\+00:00)",
            expires,
        )
        or not isinstance(revision, str)
        or not re.fullmatch(r"[0-9]{1,20}", revision)
        or int(revision) > 2**64 - 1
    ):
        raise ReadError("invalid_version_metadata")
    try:
        retain_until = datetime.fromisoformat(expires)
    except ValueError:
        raise ReadError("invalid_version_metadata") from None
    return VersionEvidence(key, version, int(revision), payload, retain_until, mode, False)


class TrustedPinSource(Protocol):
    """Supply the current pin from an authority independent of the B2 reads."""

    def __call__(self, namespace: str) -> AnchorPin | None: ...


@dataclass(frozen=True)
class VerifiedAnchor:
    revision: int
    expected_digest: str = field(repr=False)


def read_anchor_for_consumer(
    namespace: str, pin_source: TrustedPinSource | None, inventory: VersionInventoryReader,
    read_version: VersionEvidenceReader, *, now: datetime,
) -> VerifiedAnchor:
    if pin_source is None:
        raise ReadError("trusted_anchor_pin_unavailable")
    try:
        pin = pin_source(namespace)
    except Exception:
        raise ReadError("trusted_anchor_pin_unavailable") from None
    if not isinstance(pin, AnchorPin):
        raise ReadError("trusted_anchor_pin_unavailable")
    revision = read_pinned_anchor(inventory, pin, read_version, now=now)
    return VerifiedAnchor(revision, pin.digest)


class VersionInventoryReader(Protocol):
    def list_object_versions(self) -> ListingPage: ...


def read_pinned_anchor(
    inventory: VersionInventoryReader, pin: AnchorPin, read_version: VersionEvidenceReader,
    *, now: datetime,
) -> int:
    """Read one inventory and verify one pinned version through separate readers."""
    try:
        page = inventory.list_object_versions()
    except Exception:
        raise ReadError("anchor_inventory_read_failed") from None
    return verify_pinned_anchor(page, pin, read_version, now=now)


def verify_pinned_anchor(
    page: ListingPage, pin: AnchorPin, read_version: VersionEvidenceReader, *, now: datetime
) -> int:
    """Return the verified revision or reject with a fixed diagnostic code."""
    if (
        not isinstance(pin, AnchorPin)
        or any(not isinstance(value, str) or not value for value in (pin.key, pin.version_id))
        or type(pin.revision) is not int
        or not 0 <= pin.revision <= 2**64 - 1
        or not isinstance(pin.digest, str)
        or re.fullmatch("[a-f0-9]{64}", pin.digest) is None
        or not isinstance(now, datetime)
        or now.utcoffset() is None
    ):
        raise ReadError("invalid_anchor_pin")
    if (
        not isinstance(page, ListingPage)
        or page.is_truncated is not False
        or any(value is not None for value in (
            page.continuation_token, page.next_key_marker, page.next_version_id_marker
        ))
    ):
        raise ReadError("incomplete_version_inventory")
    if not isinstance(page.entries, tuple) or any(
        not isinstance(entry, ObjectEntry)
        or not isinstance(entry.version_id, str)
        or not entry.version_id
        or type(entry.is_latest) is not bool
        or type(entry.delete_marker) is not bool
        for entry in page.entries
    ):
        raise ReadError("invalid_version_inventory")
    latest = [entry for entry in page.entries if entry.key == pin.key and entry.is_latest]
    if len(latest) != 1 or latest[0].delete_marker or latest[0].version_id != pin.version_id:
        raise ReadError("latest_version_not_verified")
    entry = latest[0]
    if type(entry.size) is not int or not 1 <= entry.size <= MAX_BODY:
        raise ReadError("invalid_anchor_size")
    try:
        evidence = read_version(pin.key, pin.version_id)
    except Exception:
        raise ReadError("anchor_read_failed") from None
    if (
        not isinstance(evidence, VersionEvidence)
        or (evidence.key, evidence.version_id) != (pin.key, pin.version_id)
        or evidence.delete_marker is not False
        or type(evidence.revision) is not int
        or type(evidence.payload) is not bytes
        or len(evidence.payload) != entry.size
    ):
        raise ReadError("invalid_anchor_evidence")
    if evidence.revision != pin.revision:
        raise ReadError("anchor_revision_mismatch")
    if (
        evidence.retention_mode != "COMPLIANCE"
        or not isinstance(evidence.retain_until, datetime)
        or evidence.retain_until.utcoffset() is None
        or evidence.retain_until <= now
    ):
        raise ReadError("anchor_retention_not_verified")
    if not hmac.compare_digest(hashlib.sha256(evidence.payload).hexdigest(), pin.digest):
        raise ReadError("anchor_digest_mismatch")
    return pin.revision

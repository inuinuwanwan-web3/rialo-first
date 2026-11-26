import hashlib
import unittest
from dataclasses import replace
from datetime import datetime, timedelta, timezone
from unittest.mock import MagicMock, Mock, patch

from b2_external_anchor import (
    AnchorPin, VersionEvidence, read_anchor_for_consumer, read_pinned_anchor,
    read_version_evidence, verify_pinned_anchor,
)
from b2_readonly_reader import B2Reader, BUCKET, VERSIONS_QUERY, ReadError, _parse_listing


class AnchorIntegrationTests(unittest.TestCase):
    def setUp(self):
        self.now = datetime(2026, 11, 24, tzinfo=timezone.utc)
        self.pin = AnchorPin("anchor", "v2", 2, hashlib.sha256(b"data").hexdigest())
        self.evidence = VersionEvidence(
            "anchor", "v2", 2, b"data", self.now + timedelta(days=1), "COMPLIANCE", False,
        )
        self.read = Mock(return_value=self.evidence)
        self.page = self.inventory(self.version("v2", True) + self.version("v1", False))

    def version(self, version, latest, tag="Version"):
        size = "<Size>4</Size>" if tag == "Version" else ""
        return (
            f"<{tag}><Key>anchor</Key><VersionId>{version}</VersionId>"
            f"<IsLatest>{str(latest).lower()}</IsLatest>"
            f"<LastModified>2026-11-23T23:00:00Z</LastModified>{size}</{tag}>"
        )

    def inventory(self, entries):
        return _parse_listing(
            (f"<ListVersionsResult><Name>{BUCKET}</Name><IsTruncated>false</IsTruncated>"
             f"{entries}</ListVersionsResult>").encode(),
            versioned=True,
        )

    def verify(self, page=None):
        return verify_pinned_anchor(self.page if page is None else page, self.pin, self.read, now=self.now)

    def test_valid_inventory_and_pinned_evidence(self):
        self.assertEqual(self.verify(), 2)
        self.read.assert_called_once_with("anchor", "v2")

    def test_empty_old_and_deleted_inventory_rejected_without_object_read(self):
        for entries in ("", self.version("v1", True), self.version("v2", True, "DeleteMarker")):
            with self.subTest(entries=entries), self.assertRaisesRegex(ReadError, "latest_version_not_verified"):
                self.verify(self.inventory(entries))
        self.read.assert_not_called()

    def test_incomplete_inventory_rejected_without_object_read(self):
        with self.assertRaisesRegex(ReadError, "incomplete_version_inventory"):
            self.verify(replace(self.page, is_truncated=True, next_key_marker="anchor"))
        self.read.assert_not_called()

    def test_tampered_payload_rejected(self):
        self.read.return_value = replace(self.evidence, payload=b"evil")
        with self.assertRaisesRegex(ReadError, "anchor_digest_mismatch"):
            self.verify()

    def test_rollback_rejected_even_with_correct_payload_and_version(self):
        self.read.return_value = replace(self.evidence, revision=1)
        with self.assertRaisesRegex(ReadError, "anchor_revision_mismatch"):
            self.verify()

    def test_malformed_or_mismatched_response_rejected(self):
        for response in (None, replace(self.evidence, version_id="v1"),
                         replace(self.evidence, payload=b"shortened"),
                         replace(self.evidence, delete_marker=True)):
            self.read.return_value = response
            with self.assertRaisesRegex(ReadError, "invalid_anchor_evidence"):
                self.verify()
        with self.assertRaisesRegex(ReadError, "invalid_listing_xml"):
            _parse_listing(b"<invalid", versioned=True)

    def test_expired_or_governance_retention_rejected(self):
        for response in (replace(self.evidence, retain_until=self.now),
                         replace(self.evidence, retention_mode="GOVERNANCE")):
            self.read.return_value = response
            with self.assertRaisesRegex(ReadError, "anchor_retention_not_verified"):
                self.verify()

    def test_transport_failure_sanitized_and_not_retried(self):
        self.read.side_effect = TimeoutError("Authorization: synthetic-value")
        with self.assertRaisesRegex(ReadError, "^anchor_read_failed$"):
            self.verify()
        self.read.assert_called_once()


    def inventory_reader(self, xml, *, status=200, error=None):
        connection = MagicMock()
        response = connection.getresponse.return_value.__enter__.return_value
        response.status = status
        response.getheader.return_value = None
        response.read.return_value = xml
        response.read.side_effect = error
        return B2Reader(connection_factory=Mock(return_value=connection)), connection

    def test_reader_to_anchor_with_mock_http_and_version_evidence(self):
        xml = (
            f"<ListVersionsResult><Name>{BUCKET}</Name><IsTruncated>false</IsTruncated>"
            + self.version("v2", True) + "</ListVersionsResult>"
        ).encode()
        reader, connection = self.inventory_reader(xml)
        with patch("b2_readonly_reader.load_credentials", return_value=("fixture-id", "fixture-key")):
            self.assertEqual(read_pinned_anchor(reader, self.pin, self.read, now=self.now), 2)
        connection.request.assert_called_once()
        self.assertEqual(connection.request.call_args.args, ("GET", f"/{BUCKET}?{VERSIONS_QUERY}"))
        self.read.assert_called_once_with("anchor", "v2")

    def test_reader_to_anchor_stops_on_empty_malformed_or_failed_inventory(self):
        empty = (
            f"<ListVersionsResult><Name>{BUCKET}</Name><IsTruncated>false</IsTruncated>"
            "</ListVersionsResult>"
        ).encode()
        for xml, status, error, expected in (
            (empty, 200, None, "latest_version_not_verified"),
            (b"<bad", 200, None, "anchor_inventory_read_failed"),
            (b"", 403, None, "anchor_inventory_read_failed"),
            (b"", 200, TimeoutError("fixture-private-value"), "anchor_inventory_read_failed"),
        ):
            with self.subTest(status=status, expected=expected):
                reader, connection = self.inventory_reader(xml, status=status, error=error)
                with patch("b2_readonly_reader.load_credentials", return_value=("fixture-id", "fixture-key")):
                    with self.assertRaisesRegex(ReadError, f"^{expected}$"):
                        read_pinned_anchor(reader, self.pin, self.read, now=self.now)
                connection.request.assert_called_once()
        self.read.assert_not_called()


    def version_reader(self, *, payload=b"data", status=200, error=None, **overrides):
        reader, connection = self.inventory_reader(payload, status=status, error=error)
        headers = {
            "Content-Length": str(len(payload)),
            "x-amz-version-id": "v2",
            "x-amz-object-lock-mode": "COMPLIANCE",
            "x-amz-object-lock-retain-until-date": "2026-11-25T00:00:00Z",
            "x-amz-meta-anchor-revision": "2",
        }
        headers.update(overrides)
        response = connection.getresponse.return_value.__enter__.return_value
        response.getheader.side_effect = headers.get
        return reader, connection

    def test_consumer_verified_through_both_mock_http_reads(self):
        xml = (
            f"<ListVersionsResult><Name>{BUCKET}</Name><IsTruncated>false</IsTruncated>"
            + self.version("v2", True) + "</ListVersionsResult>"
        ).encode()
        inventory, list_connection = self.inventory_reader(xml)
        reader, object_connection = self.version_reader()
        source = Mock(return_value=self.pin)
        with patch("b2_readonly_reader.load_credentials", return_value=("fixture-id", "fixture-key")) as load:
            result = read_anchor_for_consumer(
                "fixture-anchor", source, inventory,
                lambda key, version: read_version_evidence(reader, key, version), now=self.now,
            )
        load.assert_called_once()
        source.assert_called_once_with("fixture-anchor")
        list_connection.request.assert_called_once()
        object_connection.request.assert_called_once()
        self.assertEqual(object_connection.request.call_args.args, ("GET", f"/{BUCKET}/anchor?versionId=v2"))
        self.assertEqual((result.revision, result.expected_digest), (2, self.pin.digest))

    def test_missing_pin_blocks_before_any_reader(self):
        inventory = Mock()
        for source in (None, Mock(return_value=None), Mock(side_effect=OSError)):
            with self.assertRaisesRegex(ReadError, "trusted_anchor_pin_unavailable"):
                read_anchor_for_consumer("fixture-anchor", source, inventory, self.read, now=self.now)
        inventory.list_object_versions.assert_not_called()
        self.read.assert_not_called()

    def test_version_target_escaping_and_fixture_gate(self):
        with self.assertRaisesRegex(ReadError, "version_transport_not_enabled"):
            B2Reader().read_version_fixture("anchor", "v2")
        reader, connection = self.version_reader(**{"x-amz-version-id": "v+/="})
        with self.assertRaisesRegex(ReadError, "invalid_version_target"):
            reader.read_version_fixture("folder/../anchor", "v2")
        read_version_evidence(reader, "folder/a ?#%", "v+/=")
        self.assertEqual(connection.request.call_args.args,
                         ("GET", f"/{BUCKET}/folder/a%20%3F%23%25?versionId=v%2B%2F%3D"))
        connection.request.assert_called_once()

    def test_object_evidence_rejects_bad_responses(self):
        for overrides in (
            {"x-amz-version-id": "v1"},
            {"x-amz-version-id": "v2, v2"},
            {"x-amz-delete-marker": "true"},
            {"x-amz-object-lock-mode": None},
            {"x-amz-object-lock-retain-until-date": "2026-02-30T00:00:00Z"},
            {"x-amz-meta-anchor-revision": None},
        ):
            reader, connection = self.version_reader(**overrides)
            with self.assertRaisesRegex(ReadError, "invalid_version_metadata"):
                read_version_evidence(reader, "anchor", "v2")
            connection.request.assert_called_once()

    def test_consumer_rejects_tampering_rollback_expiry_and_transport_failure(self):
        inventory = Mock()
        inventory.list_object_versions.return_value = self.page
        for options, expected in (
            ({"payload": b"evil"}, "anchor_digest_mismatch"),
            ({"x-amz-meta-anchor-revision": "1"}, "anchor_revision_mismatch"),
            ({"x-amz-object-lock-retain-until-date": "2026-11-24T00:00:00Z"}, "anchor_retention_not_verified"),
            ({"error": TimeoutError("fixture-private-value")}, "anchor_read_failed"),
            ({"status": 403}, "anchor_read_failed"),
        ):
            with self.subTest(expected=expected):
                reader, connection = self.version_reader(**options)
                with self.assertRaisesRegex(ReadError, f"^{expected}$"):
                    read_anchor_for_consumer(
                        "fixture-anchor", lambda _: self.pin, inventory,
                        lambda key, version: read_version_evidence(reader, key, version), now=self.now,
                    )
                connection.request.assert_called_once()

import contextlib
import io
import tempfile
import unittest
from pathlib import Path
from unittest.mock import MagicMock, patch

import b2_readonly_reader as b2


class B2ReaderTests(unittest.TestCase):
    def setUp(self):
        directory = self.enterContext(tempfile.TemporaryDirectory())
        self.path = Path(directory) / "credentials"
        self.path.write_text("fixture-key-id\nfixture-secret\n")
        self.factory = MagicMock()
        self.connection = self.factory.return_value
        self.response = self.connection.getresponse.return_value.__enter__.return_value
        self.response.status = 200
        self.response.getheader.return_value = None
        self.reader = self.new_reader()

    def new_reader(self):
        return b2.B2Reader(self.path, connection_factory=self.factory)

    def test_head_bucket(self):
        self.reader.head_bucket()
        self.factory.assert_called_once()
        args, kwargs = self.factory.call_args
        self.assertEqual(args, (b2.HOST,))
        self.assertEqual(kwargs["port"], 443)
        self.assertEqual(kwargs["timeout"], b2.TIMEOUT)
        self.assertTrue(kwargs["context"].check_hostname)
        self.assertIsNone(kwargs["context"].keylog_filename)
        self.connection.set_debuglevel.assert_called_once_with(0)
        args, kwargs = self.connection.request.call_args
        self.assertEqual(args, ("HEAD", f"/{b2.BUCKET}"))
        self.assertIn(f"/{b2.REGION}/s3/aws4_request", kwargs["headers"]["Authorization"])
        self.response.read.assert_not_called()
        self.connection.close.assert_called_once()

    def test_http_status_and_redirect_are_terminal(self):
        for status, code in ((401, "unauthorized"), (403, "forbidden"),
                             (404, "bucket_not_found"), (307, "redirect_denied")):
            with self.subTest(status=status):
                self.connection.reset_mock()
                self.response.status = status
                reader = self.new_reader()
                with self.assertRaisesRegex(b2.ReadError, f"^{code}$"):
                    reader.head_bucket()
                with self.assertRaisesRegex(b2.ReadError, "request_budget_exhausted"):
                    reader.head_bucket()
                self.connection.request.assert_called_once()

    def test_endpoint_region_and_bucket_mismatch(self):
        for target in ({"host": "other.invalid"}, {"region": "us-west-001"}, {"bucket": "other"}):
            with self.subTest(target=target):
                with self.assertRaisesRegex(b2.ReadError, "target_mismatch"):
                    self.reader._request("HEAD", "", **target)
        self.factory.assert_not_called()

    def test_methods_and_unknown_queries_are_denied(self):
        for operation in (("PUT", ""), ("POST", ""), ("DELETE", ""), ("GET", "uploads")):
            with self.subTest(operation=operation):
                with self.assertRaisesRegex(b2.ReadError, "operation_denied"):
                    self.reader._request(*operation)
        self.factory.assert_not_called()

    def test_timeout_has_no_retry(self):
        self.connection.getresponse.side_effect = TimeoutError
        with self.assertRaisesRegex(b2.ReadError, "^timeout$"):
            self.reader.head_bucket()
        with self.assertRaisesRegex(b2.ReadError, "request_budget_exhausted"):
            self.reader.head_bucket()
        self.connection.request.assert_called_once()

    def test_oversized_response(self):
        self.response.read.return_value = b"x" * (b2.MAX_BODY + 1)
        with self.assertRaisesRegex(b2.ReadError, "response_too_large"):
            self.reader.get_object_lock_configuration()
        self.response.read.assert_called_once_with(b2.MAX_BODY + 1)

    def test_oversized_content_length(self):
        self.response.getheader.return_value = str(b2.MAX_BODY + 1)
        with self.assertRaisesRegex(b2.ReadError, "response_too_large"):
            self.reader.get_object_lock_configuration()
        self.response.read.assert_not_called()

    def test_wire_headers_are_bounded_even_for_head(self):
        socket = MagicMock()
        socket.makefile.return_value = io.BytesIO(
            b"HTTP/1.1 200 OK\r\n" + b"X-Test: " + b"x" * b2.MAX_HEADERS + b"\r\n\r\n"
        )
        with b2._BoundedResponse(socket, method="HEAD") as response:
            with self.assertRaisesRegex(b2.ReadError, "response_headers_too_large"):
                response.begin()

    def test_retention_uses_one_get(self):
        self.response.read.return_value = (
            b'<ObjectLockConfiguration xmlns="http://s3.amazonaws.com/doc/2006-03-01/">'
            b"<ObjectLockEnabled>Enabled</ObjectLockEnabled><Rule><DefaultRetention>"
            b"<Mode>COMPLIANCE</Mode><Days>1</Days></DefaultRetention></Rule>"
            b"</ObjectLockConfiguration>"
        )
        self.reader.verify_bucket_retention(expected_mode="COMPLIANCE")
        self.connection.request.assert_called_once()
        self.assertEqual(self.connection.request.call_args.args, ("GET", f"/{b2.BUCKET}?object-lock="))
        with self.assertRaisesRegex(b2.ReadError, "retention_mismatch"):
            self.new_reader().verify_bucket_retention(expected_mode="GOVERNANCE")

    def test_lock_http_failures_do_not_retry_or_read_body(self):
        for status, reason in ((403, "forbidden"), (404, "bucket_not_found"),
                               (307, "redirect_denied")):
            with self.subTest(status=status):
                self.connection.reset_mock()
                self.response.status = status
                reader = self.new_reader()
                with self.assertRaisesRegex(b2.ReadError, reason):
                    reader.inspect_bucket_retention()
                with self.assertRaisesRegex(b2.ReadError, "request_budget_exhausted"):
                    reader.inspect_bucket_retention()
                self.connection.request.assert_called_once()
                self.response.read.assert_not_called()

    def test_lock_body_timeout(self):
        self.response.read.side_effect = TimeoutError
        with self.assertRaisesRegex(b2.ReadError, "^timeout$"):
            self.reader.inspect_bucket_retention()
        self.connection.request.assert_called_once()

    def test_lock_rejects_invalid_xml(self):
        for body in (b"<ObjectLockConfiguration>", b"<!DOCTYPE x><ObjectLockConfiguration/>"):
            with self.subTest(body=body):
                self.response.read.return_value = body
                with self.assertRaisesRegex(b2.ReadError, "invalid_lock_configuration"):
                    self.new_reader().inspect_bucket_retention()

    def test_lock_cli_reports_only_validated_fields(self):
        self.response.read.return_value = (
            b"<ObjectLockConfiguration><ObjectLockEnabled>Enabled</ObjectLockEnabled>"
            b"<Rule><DefaultRetention><Mode>GOVERNANCE</Mode><Days>1</Days>"
            b"</DefaultRetention></Rule></ObjectLockConfiguration>"
        )
        with patch.object(b2, "B2Reader", return_value=self.reader):
            with contextlib.redirect_stdout(io.StringIO()) as stdout:
                self.assertEqual(b2.main(["--approved-get-object-lock-configuration"]), 0)
        self.assertEqual(stdout.getvalue(),
                         "object_lock=enabled default_retention_days=1 retention_mode=GOVERNANCE\n")
        self.connection.request.assert_called_once()

    def test_lock_rejects_inconsistent_retention(self):
        for setting in (
            b"<Mode>GOVERNANCE</Mode><Days>2</Days>",
            b"<Mode>UNKNOWN</Mode><Days>1</Days>",
            b"<Mode>COMPLIANCE</Mode><Days>1</Days><Days>1</Days>",
            b"<Mode>COMPLIANCE</Mode><Years>1</Years>",
        ):
            with self.subTest(setting=setting):
                self.response.read.return_value = (
                    b"<ObjectLockConfiguration><ObjectLockEnabled>Enabled</ObjectLockEnabled>"
                    b"<Rule><DefaultRetention>" + setting
                    + b"</DefaultRetention></Rule></ObjectLockConfiguration>"
                )
                with self.assertRaisesRegex(b2.ReadError, "retention_mismatch"):
                    self.new_reader().inspect_bucket_retention()

    def listing(self, root, fields="", *, truncated=False):
        return (
            f'<{root} xmlns="http://s3.amazonaws.com/doc/2006-03-01/">'
            f"<Name>{b2.BUCKET}</Name><IsTruncated>{str(truncated).lower()}</IsTruncated>"
            f"{fields}</{root}>"
        ).encode()

    def listing_entry(self, tag, extra=""):
        return (
            f"<{tag}><Key>folder/a &amp; b</Key>"
            f"<LastModified>2026-11-24T01:02:03.123Z</LastModified>{extra}</{tag}>"
        )

    def test_empty_listing_both_operations(self):
        for root, operation, query in (
            ("ListBucketResult", "list_objects_v2", b2.OBJECTS_QUERY),
            ("ListVersionsResult", "list_object_versions", b2.VERSIONS_QUERY),
        ):
            with self.subTest(operation=operation):
                self.response.read.return_value = self.listing(root)
                page = getattr(self.new_reader(), operation)()
                self.assertEqual(page.entries, ())
                self.assertFalse(page.is_truncated)
                self.assertEqual(self.connection.request.call_args.args,
                                 ("GET", f"/{b2.BUCKET}?{query}"))

    def test_objects_and_opaque_continuation_without_followup(self):
        self.response.read.return_value = self.listing(
            "ListBucketResult", self.listing_entry("Contents", "<Size>5</Size>")
            + "<NextContinuationToken>a+/=&amp;b</NextContinuationToken>", truncated=True,
        )
        page = self.reader.list_objects_v2()
        self.assertTrue(page.is_truncated)
        self.assertEqual(page.continuation_token, "a+/=&b")
        self.assertEqual(page.entries[0].key, "folder/a & b")
        self.assertEqual(page.entries[0].size, 5)
        self.assertEqual(page.entries[0].last_modified.isoformat(), "2026-11-24T01:02:03.123000+00:00")
        self.assertIsNone(page.entries[0].version_id)
        with self.assertRaisesRegex(b2.ReadError, "request_budget_exhausted"):
            self.reader.list_object_versions()
        self.connection.request.assert_called_once()
        self.assertNotIn(page.continuation_token, repr(page))

    def test_multiple_versions_delete_marker_and_continuation(self):
        marker = self.listing_entry("DeleteMarker", "<VersionId>v3</VersionId><IsLatest>true</IsLatest>")
        versions = "".join(self.listing_entry(
            "Version", f"<VersionId>{version}</VersionId><IsLatest>false</IsLatest><Size>5</Size>",
        ) for version in ("v2", "v1"))
        self.response.read.return_value = self.listing(
            "ListVersionsResult", marker + versions
            + "<NextKeyMarker>folder/a &amp; b</NextKeyMarker><NextVersionIdMarker>v1</NextVersionIdMarker>",
            truncated=True,
        )
        page = self.reader.list_object_versions()
        self.assertEqual([entry.version_id for entry in page.entries], ["v3", "v2", "v1"])
        self.assertTrue(page.entries[0].delete_marker)
        self.assertTrue(page.entries[0].is_latest)
        self.assertIsNone(page.entries[0].size)
        self.assertEqual(page.next_key_marker, "folder/a & b")
        self.assertEqual(page.next_version_id_marker, "v1")
        self.connection.request.assert_called_once()

    def test_invalid_listing_xml_or_fields(self):
        entry = self.listing_entry("Contents", "<Size>5</Size>")
        for body in (
            b"<ListBucketResult>",
            b"<!DOCTYPE x><ListBucketResult/>",
            self.listing("ListBucketResult", entry * 2),
            self.listing("ListBucketResult", entry.replace("<Size>5", "<Size>-1")),
            self.listing("ListBucketResult", entry.replace("2026-11-24", "2026-02-30")),
            self.listing("ListBucketResult", entry, truncated=True),
            self.listing("ListBucketResult", "<NextContinuationToken>x</NextContinuationToken>"),
            self.listing("ListBucketResult").replace(b2.BUCKET.encode(), b"wrong-bucket"),
        ):
            with self.subTest(body=body):
                self.response.read.return_value = body
                with self.assertRaisesRegex(b2.ReadError, "invalid_listing"):
                    self.new_reader().list_objects_v2()

    def test_listing_transport_failures(self):
        for operation in ("list_objects_v2", "list_object_versions"):
            for status, failure in ((403, "forbidden"), (404, "bucket_not_found"),
                                    (307, "redirect_denied"), (200, "timeout"),
                                    (200, "response_too_large")):
                with self.subTest(operation=operation, failure=failure):
                    self.connection.reset_mock()
                    self.response.status = status
                    self.response.read.side_effect = TimeoutError if failure == "timeout" else None
                    self.response.read.return_value = b"x" * (b2.MAX_BODY + 1)
                    reader = self.new_reader()
                    with self.assertRaisesRegex(b2.ReadError, failure):
                        getattr(reader, operation)()
                    self.connection.request.assert_called_once()

    def test_pagination_query_cannot_be_injected(self):
        for query in (b2.OBJECTS_QUERY + "&continuation-token=x", b2.VERSIONS_QUERY + "&key-marker=x"):
            with self.assertRaisesRegex(b2.ReadError, "operation_denied"):
                self.reader._request("GET", query)
        self.factory.assert_not_called()

    def test_listing_cli_only_reports_counts(self):
        self.response.read.return_value = self.listing(
            "ListBucketResult", self.listing_entry("Contents", "<Size>5</Size>")
            + "<NextContinuationToken>fixture-private-token</NextContinuationToken>", truncated=True,
        )
        with patch.object(b2, "B2Reader", return_value=self.reader):
            with contextlib.redirect_stdout(io.StringIO()) as stdout:
                self.assertEqual(b2.main(["--approved-list-objects-v2"]), 0)
        self.assertEqual(stdout.getvalue(), "entries=1 delete_markers=0 is_truncated=true\n")
        self.connection.request.assert_called_once()

    def test_missing_credential_fails_before_connection(self):
        self.path.unlink()
        with self.assertRaisesRegex(b2.ReadError, "credential_missing"):
            self.reader.head_bucket()
        self.factory.assert_not_called()

    def test_credentials_and_authorization_are_absent_from_cli_output(self):
        self.connection.request.side_effect = ValueError(
            "Authorization: Credential=fixture-key-id, fixture-secret"
        )
        with patch.object(b2, "B2Reader", return_value=self.reader):
            with contextlib.redirect_stdout(io.StringIO()) as stdout:
                with contextlib.redirect_stderr(io.StringIO()) as stderr:
                    self.assertEqual(b2.main(["--approved-head-bucket"]), 1)
        self.assertEqual(stdout.getvalue(), "")
        self.assertEqual(stderr.getvalue(), "transport_failed\n")

    def test_cli_rejects_without_head_approval_switch(self):
        with patch.object(b2, "B2Reader") as reader:
            with contextlib.redirect_stderr(io.StringIO()) as stderr:
                self.assertEqual(b2.main([]), 2)
        self.assertEqual(stderr.getvalue(), "head_bucket_approval_required\n")
        reader.assert_not_called()


if __name__ == "__main__":
    unittest.main()

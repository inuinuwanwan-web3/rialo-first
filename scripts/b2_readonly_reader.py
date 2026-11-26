"""Single-request Backblaze B2 reader. The CLI exposes explicitly selected bucket reads."""

import hashlib
import hmac
import http.client
import re
import signal
import ssl
import sys
import threading
import xml.etree.ElementTree as ET
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Protocol
from urllib.parse import quote

HOST = "s3.us-east-005.backblazeb2.com"
REGION = "us-east-005"
BUCKET = "rialo-readonly-anchor-2026"
CREDENTIAL_FILE = Path("/mnt/c/Users/PC/b2-rialo.txt")
TIMEOUT = 8
MAX_HEADERS = 16 * 1024
MAX_BODY = 16 * 1024
PRODUCTION_USE_ALLOWED = False
LIST_LIMIT = 10
OBJECTS_QUERY = f"list-type=2&max-keys={LIST_LIMIT}"
VERSIONS_QUERY = f"max-keys={LIST_LIMIT}&versions="
OPERATIONS = frozenset({
    ("HEAD", ""), ("GET", "object-lock="), ("GET", OBJECTS_QUERY), ("GET", VERSIONS_QUERY)
})
EMPTY_HASH = hashlib.sha256(b"").hexdigest()


class VersionMetadataReader(Protocol):
    """Reserved interface for a separately approved object metadata reader."""

    def head_version(self, key: str, version_id: str) -> dict[str, str]: ...


class ReadError(Exception):
    """Contains only a fixed diagnostic code."""


@dataclass(frozen=True)
class ObjectEntry:
    key: str = field(repr=False)
    last_modified: datetime
    size: int | None
    version_id: str | None = field(default=None, repr=False)
    is_latest: bool | None = None
    delete_marker: bool = False


@dataclass(frozen=True)
class ListingPage:
    entries: tuple[ObjectEntry, ...]
    is_truncated: bool
    continuation_token: str | None = field(default=None, repr=False)
    next_key_marker: str | None = field(default=None, repr=False)
    next_version_id_marker: str | None = field(default=None, repr=False)


def _parse_xml(body, root_name, error_code):
    namespace = "{http://s3.amazonaws.com/doc/2006-03-01/}"
    try:
        xml = body.decode("utf-8-sig")
        if "<!" in xml or "\x00" in xml:
            raise ValueError
        root = ET.fromstring(xml)
        if root.tag == namespace + root_name:
            for node in root.iter():
                if not node.tag.startswith(namespace):
                    raise ValueError
                node.tag = node.tag.removeprefix(namespace)
        elif root.tag != root_name or any(node.tag.startswith("{") for node in root.iter()):
            raise ValueError
        return root
    except (ValueError, ET.ParseError):
        raise ReadError(error_code) from None


def _listing_value(node, name, *, optional=False, max_bytes=1024):
    children = node.findall(name)
    if optional and not children:
        return None
    if len(children) != 1 or len(children[0]) or children[0].attrib:
        raise ReadError("invalid_listing")
    value = children[0].text
    if not value or len(value.encode()) > max_bytes or any(ord(c) < 32 or ord(c) == 127 for c in value):
        raise ReadError("invalid_listing")
    return value


def _listing_bool(node, name):
    value = _listing_value(node, name)
    if value not in {"true", "false"}:
        raise ReadError("invalid_listing")
    return value == "true"


def _listing_entry(node, versioned):
    marker = node.tag == "DeleteMarker"
    key = _listing_value(node, "Key")
    timestamp = _listing_value(node, "LastModified")
    if not re.fullmatch(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]{1,6})?(?:Z|\+00:00)", timestamp):
        raise ReadError("invalid_listing")
    try:
        modified = datetime.fromisoformat(timestamp)
    except ValueError:
        raise ReadError("invalid_listing") from None
    size = None
    if marker:
        if node.findall("Size"):
            raise ReadError("invalid_listing")
    else:
        text = _listing_value(node, "Size")
        if not re.fullmatch(r"[0-9]{1,19}", text) or int(text) > 2**63 - 1:
            raise ReadError("invalid_listing")
        size = int(text)
    version = _listing_value(node, "VersionId") if versioned else None
    latest = _listing_bool(node, "IsLatest") if versioned else None
    return ObjectEntry(key, modified, size, version, latest, marker)


def _parse_listing(body, *, versioned):
    root = _parse_xml(body, "ListVersionsResult" if versioned else "ListBucketResult", "invalid_listing_xml")
    if _listing_value(root, "Name") != BUCKET or root.findall("CommonPrefixes"):
        raise ReadError("invalid_listing")
    truncated = _listing_bool(root, "IsTruncated")
    tags = {"Version", "DeleteMarker"} if versioned else {"Contents"}
    other_tags = {"Contents"} if versioned else {"Version", "DeleteMarker"}
    if any(node.tag in other_tags for node in root):
        raise ReadError("invalid_listing")
    entries = tuple(_listing_entry(node, versioned) for node in root if node.tag in tags)
    identities = {(entry.key, entry.version_id) for entry in entries}
    latest = [entry.key for entry in entries if entry.is_latest]
    if len(entries) > LIST_LIMIT or len(identities) != len(entries) or len(set(latest)) != len(latest):
        raise ReadError("invalid_listing")
    token = _listing_value(root, "NextContinuationToken", optional=True, max_bytes=4096)
    next_key = _listing_value(root, "NextKeyMarker", optional=True)
    next_version = _listing_value(root, "NextVersionIdMarker", optional=True)
    if versioned:
        if token is not None or bool(next_key) != truncated or (next_version is not None and not truncated):
            raise ReadError("invalid_listing")
    elif bool(token) != truncated or next_key is not None or next_version is not None:
        raise ReadError("invalid_listing")
    return ListingPage(entries, truncated, token, next_key, next_version)


class _HeaderReader:
    def __init__(self, source):
        self._source = source
        self._remaining = MAX_HEADERS

    def readline(self, limit):
        line = self._source.readline(min(limit, self._remaining + 1))
        self._remaining -= len(line)
        if self._remaining < 0:
            raise ReadError("response_headers_too_large")
        return line


class _BoundedResponse(http.client.HTTPResponse):
    def begin(self):
        source = self.fp
        self.fp = _HeaderReader(source)
        try:
            super().begin()
        finally:
            self.fp = source


class _B2Connection(http.client.HTTPSConnection):
    response_class = _BoundedResponse


def load_credentials(path):
    try:
        with path.open("rb") as source:
            raw = source.read(4097)
        if len(raw) > 4096:
            raise ReadError("credential_format")
        lines = raw.decode("utf-8-sig").strip().splitlines()
    except FileNotFoundError:
        raise ReadError("credential_missing") from None
    except (OSError, UnicodeError):
        raise ReadError("credential_unreadable") from None
    if not lines:
        raise ReadError("credential_missing")
    if len(lines) != 2:
        raise ReadError("credential_format")
    key_id, secret = (line.strip() for line in lines)
    for prefix in ("B2_APPLICATION_KEY_ID=", "AWS_ACCESS_KEY_ID=", "Key ID:"):
        if key_id.startswith(prefix):
            key_id = key_id[len(prefix):].strip()
            break
    for prefix in ("B2_APPLICATION_KEY=", "AWS_SECRET_ACCESS_KEY=", "Secret:"):
        if secret.startswith(prefix):
            secret = secret[len(prefix):].strip()
            break
    if not key_id or not secret:
        raise ReadError("credential_missing")
    if not re.fullmatch(r"[A-Za-z0-9_-]{1,256}", key_id) or not re.fullmatch(
        r"[A-Za-z0-9_+/-]{1,256}={0,2}", secret
    ):
        raise ReadError("credential_format")
    return key_id, secret


def signed_headers(method, query, credentials, now, *, object_path=None):
    key_id, secret = credentials
    timestamp = now.strftime("%Y%m%dT%H%M%SZ")
    day = timestamp[:8]
    scope = f"{day}/{REGION}/s3/aws4_request"
    headers = {
        "host": HOST,
        "x-amz-content-sha256": EMPTY_HASH,
        "x-amz-date": timestamp,
    }
    signed = ";".join(headers)
    canonical = "\n".join(
        (method, object_path or f"/{BUCKET}", query, "".join(f"{k}:{v}\n" for k, v in headers.items()),
         signed, EMPTY_HASH)
    )
    to_sign = "\n".join(
        ("AWS4-HMAC-SHA256", timestamp, scope, hashlib.sha256(canonical.encode()).hexdigest())
    )
    signing_key = ("AWS4" + secret).encode()
    for part in (day, REGION, "s3", "aws4_request"):
        signing_key = hmac.digest(signing_key, part.encode(), "sha256")
    signature = hmac.digest(signing_key, to_sign.encode(), "sha256").hex()
    headers["Authorization"] = (
        f"AWS4-HMAC-SHA256 Credential={key_id}/{scope}, SignedHeaders={signed}, Signature={signature}"
    )
    headers["Connection"] = "close"
    return headers


class B2Reader:
    def __init__(self, credential_file=CREDENTIAL_FILE, *, connection_factory=None):
        self._credential_file = credential_file
        self._injected_transport = connection_factory is not None
        self._connection_factory = connection_factory or _B2Connection
        self._budget = threading.Lock()

    def head_bucket(self):
        self._request("HEAD", "")

    def get_object_lock_configuration(self):
        return _parse_xml(
            self._request("GET", "object-lock="), "ObjectLockConfiguration",
            "invalid_lock_configuration",
        )

    def list_objects_v2(self):
        """Read the first page of current objects."""
        return _parse_listing(self._request("GET", OBJECTS_QUERY), versioned=False)

    def list_object_versions(self):
        """Read the first page of versions and delete markers."""
        return _parse_listing(self._request("GET", VERSIONS_QUERY), versioned=True)

    def inspect_bucket_retention(self, *, expected_days=1):
        """Verify enabled Object Lock and default retention, then return the mode."""
        root = self.get_object_lock_configuration()
        for parent, tags in (
            (root, ["ObjectLockEnabled", "Rule"]),
            (root.find("Rule"), ["DefaultRetention"]),
            (root.find("Rule/DefaultRetention"), ["Days", "Mode"]),
        ):
            if parent is None or sorted(node.tag for node in parent) != tags:
                raise ReadError("retention_mismatch")
        enabled = root.find("ObjectLockEnabled")
        mode = root.find("Rule/DefaultRetention/Mode")
        days = root.find("Rule/DefaultRetention/Days")
        if (
            any(len(node) for node in (enabled, mode, days))
            or enabled.text != "Enabled"
            or mode.text not in {"COMPLIANCE", "GOVERNANCE"}
            or type(expected_days) is not int
            or expected_days < 1
            or days.text != str(expected_days)
        ):
            raise ReadError("retention_mismatch")
        return mode.text

    def verify_bucket_retention(self, *, expected_mode, expected_days=1):
        if self.inspect_bucket_retention(expected_days=expected_days) != expected_mode:
            raise ReadError("retention_mismatch")

    def read_version_fixture(self, key, version_id):
        """Request a version through the injected fixture transport only."""
        if not self._injected_transport:
            raise ReadError("version_transport_not_enabled")
        if (
            not isinstance(key, str)
            or not key
            or any(part in {"", ".", ".."} for part in key.split("/"))
            or any(not c.isprintable() for c in key)
            or len(key.encode()) > 1024
            or not isinstance(version_id, str)
            or not re.fullmatch(r"[!-~]{1,1024}", version_id)
        ):
            raise ReadError("invalid_version_target")
        path = f"/{BUCKET}/{quote(key, safe='/')}"
        query = f"versionId={quote(version_id, safe='')}"
        return self._send("GET", query, object_path=path)

    def _request(self, method, query, *, host=HOST, region=REGION, bucket=BUCKET):
        if (host, region, bucket) != (HOST, REGION, BUCKET):
            raise ReadError("target_mismatch")
        if (method, query) not in OPERATIONS:
            raise ReadError("operation_denied")
        return self._send(method, query)

    def _send(self, method, query, *, object_path=None):
        # Keep the lock acquired for the lifetime of this one-shot reader.
        if not self._budget.acquire(blocking=False):
            raise ReadError("request_budget_exhausted")

        credentials = (
            load_credentials(self._credential_file)
            if object_path is None else ("fixture-key-id", "fixture-secret")
        )
        headers = signed_headers(
            method, query, credentials, datetime.now(timezone.utc), object_path=object_path
        )
        path = object_path or f"/{BUCKET}"
        if query:
            path += f"?{query}"
        try:
            context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
            context.load_default_certs(ssl.Purpose.SERVER_AUTH)
            connection = self._connection_factory(HOST, port=443, timeout=TIMEOUT, context=context)
            try:
                connection.set_debuglevel(0)
                connection.request(method, path, headers=headers)
                with connection.getresponse() as response:
                    body = self._read_response(method, response)
                    if object_path is None:
                        return body
                    fields = (
                        "x-amz-version-id", "x-amz-delete-marker",
                        "x-amz-object-lock-mode", "x-amz-object-lock-retain-until-date",
                        "x-amz-meta-anchor-revision",
                    )
                    return body, {name: response.getheader(name) for name in fields}
            finally:
                connection.close()
        except TimeoutError:
            raise ReadError("timeout") from None
        except (OSError, http.client.HTTPException, ValueError):
            raise ReadError("transport_failed") from None

    @staticmethod
    def _read_response(method, response):
        status = response.status
        if 300 <= status < 400:
            raise ReadError("redirect_denied")
        if status != 200:
            raise ReadError({401: "unauthorized", 403: "forbidden", 404: "bucket_not_found"}.get(
                status, "http_failure"
            ))
        if method == "HEAD":
            return b""
        length = response.getheader("Content-Length")
        if length is not None:
            if not re.fullmatch(r"[0-9]{1,16}", length):
                raise ReadError("invalid_response_length")
            if int(length) > MAX_BODY:
                raise ReadError("response_too_large")
        body = response.read(MAX_BODY + 1)
        if len(body) > MAX_BODY:
            raise ReadError("response_too_large")
        if length is not None and len(body) != int(length):
            raise ReadError("invalid_response_length")
        return body


def deadline(_signum, _frame):
    raise TimeoutError


def main(args):
    head = args == ["--approved-head-bucket"]
    lock = args == ["--approved-get-object-lock-configuration"]
    objects = args == ["--approved-list-objects-v2"]
    versions = args == ["--approved-list-object-versions"]
    if not (head or lock or objects or versions):
        print("head_bucket_approval_required", file=sys.stderr)
        return 2
    try:
        signal.signal(signal.SIGALRM, deadline)
        signal.setitimer(signal.ITIMER_REAL, TIMEOUT)
        try:
            reader = B2Reader()
            if head:
                reader.head_bucket()
                summary = "head_bucket_ok"
            elif lock:
                mode = reader.inspect_bucket_retention()
                summary = f"object_lock=enabled default_retention_days=1 retention_mode={mode}"
            else:
                page = reader.list_objects_v2() if objects else reader.list_object_versions()
                summary = (
                    f"entries={len(page.entries)} delete_markers={sum(e.delete_marker for e in page.entries)} "
                    f"is_truncated={str(page.is_truncated).lower()}"
                )
        finally:
            signal.setitimer(signal.ITIMER_REAL, 0)
    except ReadError as error:
        print(str(error), file=sys.stderr)
        return 1
    except TimeoutError:
        print("timeout", file=sys.stderr)
        return 1
    except Exception:
        print("head_bucket_failed" if head else "object_lock_failed" if lock else "listing_failed", file=sys.stderr)
        return 1
    print(summary)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

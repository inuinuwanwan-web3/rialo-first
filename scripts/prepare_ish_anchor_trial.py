"""Print a one-paste iSH installer for the existing offline fixture program."""

import base64
import hashlib
import shlex
from pathlib import Path


def installer(source: bytes) -> str:
    encoded = base64.b64encode(source).decode("ascii")
    digest = hashlib.sha256(source).hexdigest()
    commands = [
        "set -eu",
        "umask 077",
        'for tool in python3 openssl base64 sha256sum mktemp cmp ln; do '
        'command -v "$tool" >/dev/null || { printf "Missing: %s\\n" "$tool" >&2; exit 1; }; done',
        "python3 --version",
        "cd /root/anchor-test",
        'tmp=$(mktemp .ish-anchor.XXXXXX)',
        'trap \'rm -f "$tmp"\' EXIT',
        f"printf '%s' {shlex.quote(encoded)} | base64 -d > \"$tmp\"",
        'actual=$(sha256sum "$tmp")',
        f'if [ "${{actual%% *}}" != {digest} ]; then echo "SHA-256 mismatch" >&2; exit 1; fi',
        'if [ -L ish_anchor_store.py ]; then echo "Existing program is a symlink" >&2; exit 1; '
        'elif [ -e ish_anchor_store.py ]; then '
        'cmp -s "$tmp" ish_anchor_store.py || { echo "Existing program differs" >&2; exit 1; }; '
        'else ln "$tmp" ish_anchor_store.py; fi',
        f"printf 'SHA-256: %s\\n' {digest}",
        "if [ -e independent-fixture ] || [ -L independent-fixture ]; then "
        'echo "Fixture already exists. Initialization skipped."; '
        "else python3 ./ish_anchor_store.py init-fixture; fi",
    ]
    return "sh -c " + shlex.quote("; ".join(commands))


if __name__ == "__main__":
    print(installer(Path(__file__).with_name("ish_anchor_store.py").read_bytes()))

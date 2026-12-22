#!/usr/bin/env bash
set -euo pipefail
if [[ $# -ne 1 && $# -ne 2 ]]; then
    echo 'usage: verify-release-artifacts.sh TAG [REPOSITORY]' >&2
    exit 2
fi
tag=$1
repo=${2:-ReyanshDixit/mcp-lens}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
gh release download "$tag" --repo "$repo" --dir "$work"
python3 - "$work" <<'PY'
import hashlib
import pathlib
import re
import sys

root = pathlib.Path(sys.argv[1])
expected = {
    "mcp-lens-x86_64-unknown-linux-gnu",
    "mcp-lens-aarch64-unknown-linux-gnu",
    "mcp-lens-x86_64-apple-darwin",
    "mcp-lens-aarch64-apple-darwin",
}
manifest = root / "SHA256SUMS"
entries = {}
for line in manifest.read_text(encoding="ascii").splitlines():
    match = re.fullmatch(r"([a-fA-F0-9]{64}) [ *]([A-Za-z0-9_-]+)", line)
    if not match or match[2] not in expected or match[2] in entries:
        sys.exit(f"Invalid, unexpected or duplicate checksum entry: {line}")
    entries[match[2]] = match[1].lower()
if entries.keys() != expected:
    sys.exit(f"Missing checksum entries: {expected - entries.keys()}")
for name in sorted(expected):
    path = root / name
    if not path.is_file() or path.is_symlink() or path.stat().st_size == 0:
        sys.exit(f"Missing or invalid binary: {name}")
    with path.open("rb") as stream:
        actual = hashlib.file_digest(stream, "sha256").hexdigest()
    if actual != entries[name]:
        sys.exit(f"Checksum mismatch: {name}")
    print(f"{name}: OK")
print("Verified all four native release binaries")
PY

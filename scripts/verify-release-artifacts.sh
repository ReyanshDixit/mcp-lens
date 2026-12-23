#!/usr/bin/env bash
set -euo pipefail

work=''
finish() {
    local status=$?
    trap - EXIT
    if [[ -n "$work" ]] && ! rm -rf -- "$work"; then
        echo "Could not remove temporary release directory" >&2
        if (( status == 0 )); then status=1; fi
    fi
    if (( status == 0 )); then
        echo 'PASS: all four release binaries verified'
    else
        echo "FAIL: release artifact verification (exit $status)" >&2
    fi
    exit "$status"
}
trap finish EXIT

if [[ $# -ne 1 && $# -ne 2 ]] || [[ -z "${1:-}" || "${1:-}" == -* ]]; then
    echo 'usage: verify-release-artifacts.sh TAG [REPOSITORY]' >&2
    exit 2
fi
tag=$1
repo=${2:-ReyanshDixit/mcp-lens}
work=$(mktemp -d)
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
expected_assets = expected | {"SHA256SUMS"}
actual_assets = {path.name for path in root.iterdir()}
if missing := expected_assets - actual_assets:
    sys.exit(f"Missing release assets: {', '.join(sorted(missing))}")
if unexpected := actual_assets - expected_assets:
    sys.exit(f"Unexpected release assets: {', '.join(sorted(unexpected))}")

manifest = root / "SHA256SUMS"
if not manifest.is_file() or manifest.is_symlink():
    sys.exit("Missing or invalid SHA256SUMS")
try:
    lines = manifest.read_text(encoding="ascii").splitlines()
except (OSError, UnicodeError) as exc:
    sys.exit(f"Cannot read SHA256SUMS: {exc}")
entries = {}
for line in lines:
    match = re.fullmatch(r"([a-fA-F0-9]{64}) [ *]([A-Za-z0-9_-]+)", line)
    if not match or match[2] not in expected or match[2] in entries:
        sys.exit(f"Invalid, unexpected or duplicate checksum entry: {line}")
    entries[match[2]] = match[1].lower()
if entries.keys() != expected:
    sys.exit(f"Missing checksum entries: {', '.join(sorted(expected - entries.keys()))}")
for name in sorted(expected):
    path = root / name
    if not path.is_file() or path.is_symlink() or path.stat().st_size == 0:
        sys.exit(f"Missing or invalid binary: {name}")
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    if digest.hexdigest() != entries[name]:
        sys.exit(f"Checksum mismatch: {name}")
    print(f"{name}: OK")
print("Verified all four native release binaries")
PY

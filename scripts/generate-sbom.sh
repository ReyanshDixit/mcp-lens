#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 1 ]]; then
    echo 'usage: generate-sbom.sh OUTPUT_JSON' >&2
    exit 2
fi
output=$(python3 -c 'import os,sys; print(os.path.abspath(sys.argv[1]))' "$1")
cd "$(dirname "$0")/.."
version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["workspace"]["package"]["version"])')
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export SYFT_CHECK_FOR_APP_UPDATE=false
syft scan dir:. --override-default-catalogers rust-cargo-lock-cataloger \
    --source-name mcp-lens --source-version "$version" \
    -o "cyclonedx-json@1.5=$work/sbom.json"
python3 - "$work/sbom.json" <<'PY'
import json
import pathlib
import sys
import tomllib
from collections import Counter

bom = json.loads(pathlib.Path(sys.argv[1]).read_text())
lock = tomllib.loads(pathlib.Path("Cargo.lock").read_text())["package"]
workspace = tomllib.loads(pathlib.Path("Cargo.toml").read_text())["workspace"]["package"]
assert bom["bomFormat"] == "CycloneDX"
assert bom["specVersion"] == "1.5"
assert bom["metadata"]["component"]["name"] == "mcp-lens"
assert bom["metadata"]["component"]["version"] == workspace["version"]
expected = Counter((p["name"], p["version"]) for p in lock)
packages = [
    p for p in bom["components"] if p["type"] in {"application", "library"}
]
actual = Counter((p["name"], p["version"]) for p in packages)
if expected != actual:
    sys.exit(f"SBOM differs from Cargo.lock; missing={expected-actual}; extra={actual-expected}")
external = {(p["name"], p["version"]) for p in lock if "source" in p}
reported_external = {
    (p["name"], p["version"])
    for p in packages if p.get("purl", "").startswith("pkg:cargo/")
}
if external != reported_external:
    sys.exit("Registry crate PURLs do not match Cargo.lock")
component_refs = [p["bom-ref"] for p in bom["components"]]
component_refs.append(bom["metadata"]["component"]["bom-ref"])
assert len(set(component_refs)) == len(component_refs), "duplicate component references"
refs = set(component_refs)
for entry in bom.get("dependencies", []):
    assert entry["ref"] in refs
    assert set(entry.get("dependsOn", [])) <= refs
print(f"PASS: CycloneDX {bom['specVersion']}, {len(packages)} locked packages ({len(external)} external, {len(packages)-len(external)} workspace)")
PY
install -m 0644 "$work/sbom.json" "$output"

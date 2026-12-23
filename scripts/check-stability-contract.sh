#!/usr/bin/env bash
set -euo pipefail
if [[ $# -ne 1 ]]; then
    echo "usage: $0 BASE_REF" >&2
    exit 2
fi
cd "$(git rev-parse --show-toplevel)"
base=$(git rev-parse --verify --end-of-options "$1^{commit}")
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
config=crates/mcp-lens-gateway/src/config.rs
git show "$base:$config" > "$tmp/base-config.rs"
git show "$base:Cargo.toml" > "$tmp/base-Cargo.toml"
git show "$base:README.md" > "$tmp/base-README.md"
scripts/check-doc-coverage.sh --list-field-types "$tmp/base-config.rs" > "$tmp/base-fields"
scripts/check-doc-coverage.sh --list-field-types "$config" > "$tmp/head-fields"

python3 - "$base" "$tmp" <<'PY'
import pathlib
import re
import subprocess
import sys
import tomllib

base = sys.argv[1]
tmp = pathlib.Path(sys.argv[2])
root = pathlib.Path(".")
errors = []

def version(path):
    with path.open("rb") as stream:
        value = tomllib.load(stream)["workspace"]["package"]["version"]
    if not re.fullmatch(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)", value):
        raise ValueError(f"Expected stable workspace SemVer, got {value}")
    return tuple(map(int, value.split(".")))

before = version(tmp / "base-Cargo.toml")
after = version(root / "Cargo.toml")
if after < before:
    errors.append(f"Workspace version regressed: {before} -> {after}")

def fields(path):
    values = set(path.read_text().splitlines())
    if not values or "" in values:
        raise ValueError(f"Invalid public config field inventory: {path}")
    return values

if after[0] == before[0]:
    before_fields = dict(value.split("\t", 1) for value in fields(tmp / "base-fields"))
    after_fields = dict(value.split("\t", 1) for value in fields(tmp / "head-fields"))
    for key, previous_type in sorted(before_fields.items()):
        if key not in after_fields:
            errors.append(f"Existing config key removed within major version: {key}")
        elif after_fields[key] != previous_type:
            errors.append(f"Existing config type changed within major version: {key}: {previous_type} -> {after_fields[key]}")

migration_dir = "crates/mcp-lens-storage-sqlite/migrations"
existing = subprocess.check_output(
    ["git", "ls-tree", "-r", "--name-only", "-z", base, "--", migration_dir]
).decode().split("\0")
existing = {name for name in existing if name.endswith(".sql")}
if not existing:
    errors.append("Base commit has no SQLite migrations")
current = {path.as_posix() for path in (root / migration_dir).glob("*.sql")}
for old in sorted(existing):
    path = pathlib.Path(old)
    if old not in current or not path.is_file() or path.is_symlink():
        errors.append(f"Applied migration removed or replaced: {old}")
    elif path.read_bytes() != subprocess.check_output(["git", "show", f"{base}:{old}"]):
        errors.append(f"Applied migration edited: {old}")

def number(name):
    match = re.fullmatch(r"([0-9]+)_[A-Za-z0-9_]+\.sql", pathlib.Path(name).name)
    if not match:
        raise ValueError(f"Invalid migration filename: {name}")
    return int(match[1])

old_max = max((number(name) for name in existing), default=0)
seen = set()
for name in sorted(current):
    value = number(name)
    if value in seen:
        errors.append(f"Duplicate migration version: {name}")
    seen.add(value)
    if name not in existing and value <= old_max:
        errors.append(f"New migration must append after version {old_max}: {name}")

def limitations(text):
    match = re.search(
        r"^<h2[^>]*>Known limitations</h2>\s*(.*?)(?=^<h2|\Z)",
        text, re.MULTILINE | re.DOTALL,
    )
    if not match:
        return set()
    return set(re.findall(r"^- \*\*([^*]+):\*\* .+", match.group(1), re.MULTILINE))

readme = (root / "README.md").read_text()
base_limitations = limitations((tmp / "base-README.md").read_text())
if not base_limitations:
    errors.append("Base Known limitations section could not be parsed")
for removed in sorted(base_limitations - limitations(readme)):
    errors.append(f"Known limitation disappeared from README: {removed}")

if after[0] == before[0]:
    unit = "1 USD = 100 cents = 100,000,000 (10^8) micro-cents."
    if unit not in readme:
        errors.append("Documented USD micro-cent unit changed")
    formatting = (root / "crates/mcp-lens-ui/src/format.rs").read_text()
    if not re.search(
        r'assert_eq!\s*\(\s*format_micro_cents_to_usd\(100_000_000\),\s*"\$1\.00"\s*\)',
        formatting,
    ):
        errors.append("Existing one-dollar conversion test removed or altered")

if errors:
    print("FAIL: stability contract", file=sys.stderr)
    for error in errors:
        print(f"- {error}", file=sys.stderr)
    sys.exit(1)
print("PASS: stability contract (config keys/types, migrations, limitations, USD unit)")
PY

#!/usr/bin/env bash
set -euo pipefail
source_root=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cd "$tmp"
git init -q
git config user.name "Contract Fixture"
git config user.email "fixture@example.invalid"
mkdir -p scripts crates/mcp-lens-gateway/src crates/mcp-lens-ui/src crates/mcp-lens-storage-sqlite/migrations
cp "$source_root/scripts/check-stability-contract.sh" scripts/
cat > scripts/check-doc-coverage.sh <<'SH'
#!/usr/bin/env bash
set -euo pipefail
[[ "$1" == --list-field-types ]]
cat "$2"
SH
chmod +x scripts/*.sh
cat > Cargo.toml <<'TOML'
[workspace.package]
version = "1.0.0"
TOML
printf 'listener.host\tString\nlistener.port\tu16\n' > crates/mcp-lens-gateway/src/config.rs
cat > README.md <<'MARKDOWN'
1 USD = 100 cents = 100,000,000 (10^8) micro-cents.
<h2 align="center">Known limitations</h2>

- **Example limitation:** this fixture is intentionally minimal.

<h2 align="center">Other</h2>
MARKDOWN
printf 'assert_eq!(format_micro_cents_to_usd(100_000_000), "$1.00");\n' > crates/mcp-lens-ui/src/format.rs
migration=crates/mcp-lens-storage-sqlite/migrations
printf 'CREATE TABLE example(id INTEGER);\n' > "$migration/0001_initial.sql"
git add .
git commit -qm "Fixture baseline"
base=$(git rev-parse HEAD)

expect() {
    local expected=$1 label=$2 actual
    if output=$(scripts/check-stability-contract.sh "$base" 2>&1); then actual=0; else actual=$?; fi
    if [[ "$actual" != "$expected" ]]; then
        printf 'FAIL: %s expected %s, got %s\n%s\n' "$label" "$expected" "$actual" "$output" >&2
        exit 1
    fi
    printf 'PASS: %s (exit %s)\n' "$label" "$actual"
}
reset_fixture() {
    git reset --hard -q "$base"
    git clean -fdq
}

expect 0 unchanged
printf 'listener.allowed_hosts\tVec<String>\n' >> crates/mcp-lens-gateway/src/config.rs
printf 'CREATE TABLE appended(id INTEGER);\n' > "$migration/0002_append.sql"
expect 0 additive
reset_fixture
printf 'listener.host\tString\n' > crates/mcp-lens-gateway/src/config.rs
expect 1 removed-key
reset_fixture
printf 'listener.host\tString\nlistener.port\tString\n' > crates/mcp-lens-gateway/src/config.rs
expect 1 changed-field-type
reset_fixture
printf 'CREATE TABLE changed(id INTEGER);\n' > "$migration/0001_initial.sql"
expect 1 modified-migration
reset_fixture
rm "$migration/0001_initial.sql"
expect 1 deleted-migration
reset_fixture
printf 'SELECT 1;\n' > "$migration/0000_early.sql"
expect 1 non-appended-migration
reset_fixture
printf 'SELECT 1;\n' > "$migration/0001_duplicate.sql"
expect 1 duplicate-migration
reset_fixture
sed 's/100,000,000/1,000,000/' README.md > changed.md
mv changed.md README.md
expect 1 changed-unit
reset_fixture
printf 'assert_eq!(format_micro_cents_to_usd(100_000_000), "$100.00");\n' > crates/mcp-lens-ui/src/format.rs
expect 1 altered-conversion-test
reset_fixture
sed '/Example limitation/d' README.md > changed.md
mv changed.md README.md
expect 1 missing-limitation
reset_fixture
printf '[workspace.package]\nversion = "0.9.0"\n' > Cargo.toml
expect 1 version-regression
reset_fixture
printf '[workspace.package]\nversion = "2.0.0"\n' > Cargo.toml
printf 'listener.host\tString\n' > crates/mcp-lens-gateway/src/config.rs
expect 0 intentional-major-version-change
printf 'PASS: all stability contract fixture cases\n'

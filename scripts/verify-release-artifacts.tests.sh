#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir "$tmp/release" "$tmp/bin"
export MOCK_RELEASE_DIR="$tmp/release"
export PATH="$tmp/bin:$PATH"

names=(
    mcp-lens-x86_64-unknown-linux-gnu
    mcp-lens-aarch64-unknown-linux-gnu
    mcp-lens-x86_64-apple-darwin
    mcp-lens-aarch64-apple-darwin
)
make_release() {
    rm -rf -- "$MOCK_RELEASE_DIR"
    mkdir "$MOCK_RELEASE_DIR"
    (
        cd "$MOCK_RELEASE_DIR"
        for name in "${names[@]}"; do
            printf 'fixture: %s\n' "$name" > "$name"
        done
        shasum -a 256 "${names[@]}" > SHA256SUMS
    )
}
cat > "$tmp/bin/gh" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
[[ $# -eq 7 ]]
[[ "$1 $2 $3 $4 $5 $6" == "release download v1.0.0-rc1 --repo ${MOCK_REPO:-ReyanshDixit/mcp-lens} --dir" ]]
if [[ ${MOCK_GH_FAILURE:-0} != 0 ]]; then
    echo 'Mock release download failed' >&2
    exit 47
fi
cp -a "$MOCK_RELEASE_DIR/." "$7/"
MOCK
chmod +x "$tmp/bin/gh"

run_case() {
    local name=$1 expected_status=$2 expected_message=$3
    shift 3
    local output status
    if output=$(scripts/verify-release-artifacts.sh "$@" 2>&1); then
        status=0
    else
        status=$?
    fi
    if [[ "$status" != "$expected_status" ]] || ! grep -Fq -- "$expected_message" <<< "$output"; then
        printf 'FAIL: %s (expected exit %s, actual %s)\n%s\n' "$name" "$expected_status" "$status" "$output" >&2
        exit 1
    fi
    if [[ "$status" == 0 ]]; then
        grep -Fq 'PASS: all four release binaries verified' <<< "$output"
        if grep -Fq 'FAIL:' <<< "$output"; then exit 1; fi
    else
        grep -Fq "FAIL: release artifact verification (exit $status)" <<< "$output"
        if grep -Fq 'PASS:' <<< "$output"; then exit 1; fi
    fi
    printf '%s: PASS (exit %s)\n' "$name" "$status"
}
tag=v1.0.0-rc1
make_release
run_case success 0 'Verified all four native release binaries' "$tag"
export MOCK_REPO=example/alternate
run_case alternate-repository 0 'Verified all four native release binaries' "$tag" "$MOCK_REPO"
unset MOCK_REPO

make_release
printf 'corrupt\n' >> "$MOCK_RELEASE_DIR/${names[0]}"
run_case corrupt 1 'Checksum mismatch' "$tag"
make_release
rm "$MOCK_RELEASE_DIR/${names[1]}"
run_case missing-binary 1 'Missing release assets' "$tag"
make_release
printf 'extra\n' > "$MOCK_RELEASE_DIR/unexpected.txt"
run_case extra-asset 1 'Unexpected release assets' "$tag"
make_release
rm "$MOCK_RELEASE_DIR/SHA256SUMS"
run_case missing-manifest 1 'Missing release assets' "$tag"
make_release
sed -n '2,$p' "$MOCK_RELEASE_DIR/SHA256SUMS" > "$tmp/manifest"
mv "$tmp/manifest" "$MOCK_RELEASE_DIR/SHA256SUMS"
run_case missing-entry 1 'Missing checksum entries' "$tag"
make_release
head -n 1 "$MOCK_RELEASE_DIR/SHA256SUMS" >> "$MOCK_RELEASE_DIR/SHA256SUMS"
run_case duplicate-entry 1 'duplicate checksum entry' "$tag"
make_release
printf '%064d  ../evil\n' 0 >> "$MOCK_RELEASE_DIR/SHA256SUMS"
run_case path-traversal 1 'Invalid, unexpected or duplicate checksum entry' "$tag"
make_release
printf '%064d  unexpected\n' 0 >> "$MOCK_RELEASE_DIR/SHA256SUMS"
run_case extra-entry 1 'Invalid, unexpected or duplicate checksum entry' "$tag"
make_release
printf 'malformed\n' >> "$MOCK_RELEASE_DIR/SHA256SUMS"
run_case malformed-entry 1 'Invalid, unexpected or duplicate checksum entry' "$tag"
make_release
printf '\377\n' >> "$MOCK_RELEASE_DIR/SHA256SUMS"
run_case non-ascii-manifest 1 'Cannot read SHA256SUMS' "$tag"
make_release
mv "$MOCK_RELEASE_DIR/SHA256SUMS" "$tmp/manifest"
ln -s "$tmp/manifest" "$MOCK_RELEASE_DIR/SHA256SUMS"
run_case symlink-manifest 1 'invalid SHA256SUMS' "$tag"
make_release
mv "$MOCK_RELEASE_DIR/${names[0]}" "$tmp/binary"
ln -s "$tmp/binary" "$MOCK_RELEASE_DIR/${names[0]}"
run_case symlink-binary 1 'invalid binary' "$tag"
make_release
: > "$MOCK_RELEASE_DIR/${names[0]}"
run_case empty-binary 1 'invalid binary' "$tag"
make_release
export MOCK_GH_FAILURE=1
run_case download-failure 47 'Mock release download failed' "$tag"
unset MOCK_GH_FAILURE
run_case missing-argument 2 'usage:'
run_case invalid-tag 2 'usage:' --repo
echo 'PASS: release artifact mock tests'

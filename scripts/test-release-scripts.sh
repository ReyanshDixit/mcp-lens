#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
for pair in 'v1.0.0 stable' 'v1.0.0-rc1 prerelease' 'v1.0.0-rc99 prerelease'; do
    read -r tag mode <<< "$pair"
    [[ "$(scripts/verify-release-tag.sh "$tag" 1.0.0)" == "$mode" ]]
    echo "$tag: $mode (PASS)"
done
for tag in v1.0.0-foo v1.0.0-rc v1.1.0 v0.9.0; do
    if scripts/verify-release-tag.sh "$tag" 1.0.0; then
        echo "Unexpected accepted tag: $tag" >&2
        exit 1
    fi
    echo "$tag: rejected (PASS)"
done

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cat > "$tmp/gh" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
[[ "$1 $2 $3" == 'release download v1.0.0-rc1' ]]
while [[ "$1" != "--dir" ]]; do shift; done
cd "$2"
for name in mcp-lens-x86_64-unknown-linux-gnu mcp-lens-aarch64-unknown-linux-gnu mcp-lens-x86_64-apple-darwin mcp-lens-aarch64-apple-darwin; do
    printf 'fixture: %s\n' "$name" > "$name"
done
shasum -a 256 mcp-lens-* > SHA256SUMS
case "${TEST_MODE:-valid}" in
    corrupt) printf 'corrupt\n' >> mcp-lens-x86_64-unknown-linux-gnu ;;
    missing) rm mcp-lens-aarch64-apple-darwin ;;
    duplicate) head -n 1 SHA256SUMS >> SHA256SUMS ;;
    path) printf '%064d  ../evil\n' 0 >> SHA256SUMS ;;
esac
MOCK
chmod +x "$tmp/gh"
export PATH="$tmp:$PATH"
scripts/verify-release-artifacts.sh v1.0.0-rc1
for mode in corrupt missing duplicate path; do
    if TEST_MODE="$mode" scripts/verify-release-artifacts.sh v1.0.0-rc1; then
        echo "Invalid manifest accepted: $mode" >&2
        exit 1
    fi
    echo "$mode: rejected (PASS)"
done

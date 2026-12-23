#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 2 ]]; then
    echo 'usage: install-security-tool.sh syft|trivy OUTPUT_DIRECTORY' >&2
    exit 2
fi
arch=$(uname -m)
case "$arch" in
    x86_64) syft_arch=amd64; trivy_arch=64bit ;;
    aarch64|arm64) syft_arch=arm64; trivy_arch=ARM64 ;;
    *) echo "Unsupported architecture: $arch" >&2; exit 1 ;;
esac
case "$1" in
    syft)
        version=1.58.0
        base="https://github.com/anchore/syft/releases/download/v$version"
        asset="syft_${version}_linux_$syft_arch.tar.gz"
        checksums="syft_${version}_checksums.txt"
        ;;
    trivy)
        version=0.76.2
        base="https://github.com/aquasecurity/trivy/releases/download/v$version"
        asset="trivy_${version}_Linux-$trivy_arch.tar.gz"
        checksums="trivy_${version}_checksums.txt"
        ;;
    *) echo "Unknown tool: $1" >&2; exit 2 ;;
esac
tool=$1
mkdir -p "$2"
output=$(cd "$2" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
curl --fail --silent --show-error --location --retry 3 --proto '=https' "$base/$asset" -o "$asset"
curl --fail --silent --show-error --location --retry 3 --proto '=https' "$base/$checksums" -o checksums.txt
awk -v file="$asset" '$2 == file || $2 == "*" file { print }' checksums.txt > selected.sha256
test "$(wc -l < selected.sha256)" -eq 1
sha256sum --check --strict selected.sha256
tar -xzf "$asset" "$tool"
install -m 0755 "$tool" "$output/$tool"
"$output/$tool" version 2>/dev/null || "$output/$tool" --version

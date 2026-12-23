#!/usr/bin/env bash
set -euo pipefail
if [[ $# -lt 1 || $# -gt 2 ]]; then
    echo 'usage: scan-container.sh LOCAL_IMAGE [PLATFORM]' >&2
    exit 2
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
platform=()
if [[ $# == 2 ]]; then
    platform=(--platform "$2")
fi
# Export the tested local image, not a remote image with the same tag.
docker image save "${platform[@]}" --output "$work/image.tar" "$1"
trivy --cache-dir "$work/cache" image --no-progress --download-db-only
trivy --cache-dir "$work/cache" image --input "$work/image.tar" \
    --scanners vuln --pkg-types os,library --severity HIGH,CRITICAL \
    --exit-code 1 --no-progress --ignore-unfixed=false --ignorefile /dev/null \
    --skip-db-update

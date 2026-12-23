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


scripts/verify-release-artifacts.tests.sh

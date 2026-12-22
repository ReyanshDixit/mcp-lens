#!/usr/bin/env bash
set -euo pipefail
if [[ $# -ne 2 ]]; then
    echo 'usage: verify-release-tag.sh TAG WORKSPACE_VERSION' >&2
    exit 2
fi
tag=$1
version=$2
if [[ ! "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]; then
    echo "Invalid stable workspace version: $version" >&2
    exit 1
fi
if [[ "$tag" == "v$version" ]]; then
    echo stable
elif [[ "$tag" =~ ^v([0-9]+\.[0-9]+\.[0-9]+)-rc[0-9]+$ && "${BASH_REMATCH[1]}" == "$version" ]]; then
    echo prerelease
else
    echo "Tag $tag does not match workspace version $version or its release candidates" >&2
    exit 1
fi

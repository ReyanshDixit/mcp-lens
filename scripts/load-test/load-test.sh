#!/usr/bin/env bash
set -euo pipefail
script_dir=$(cd "$(dirname "$0")" && pwd)
if [[ ${1:-} == --help || ${1:-} == -h ]]; then
    exec python3 "$script_dir/load.py" "$@"
fi
output=''
args=()
while (( $# )); do
    case "$1" in
        --output)
            [[ $# -ge 2 ]] || { echo '--output requires a path' >&2; exit 2; }
            output=$2
            shift 2
            ;;
        --output=*)
            output=${1#*=}
            shift
            ;;
        *)
            args+=("$1")
            shift
            ;;
    esac
done
if [[ -z "$output" ]]; then
    output="$(mktemp -d)/results.json"
fi
status=0
python3 "$script_dir/load.py" "${args[@]}" --output "$output" || status=$?
if [[ -f "$output" ]]; then
    python3 "$script_dir/analyze.py" "$output"
fi
exit "$status"

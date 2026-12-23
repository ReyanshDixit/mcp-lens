#!/usr/bin/env bash
set -euo pipefail

# Keep a small buffer below the current 100 passing tests, allowing intentional
# test consolidation without silently permitting a substantial coverage loss.
minimum=90

count_tests() {
    awk -v minimum="$minimum" '
        /^test result:/ {
            if ($0 !~ /^test result: (ok|FAILED)[.] [0-9]+ passed; [0-9]+ failed; [0-9]+ ignored; [0-9]+ measured; [0-9]+ filtered out;/) {
                invalid = 1
                next
            }
            if ($3 != "ok.") invalid = 1
            summaries++
            passed += $4
            failed += $6
            ignored += $8
        }
        END {
            printf "Rust test count: %d passed, %d failed, %d ignored (%d summaries; minimum %d passed)\n", passed, failed, ignored, summaries, minimum
            if (invalid || !summaries || failed || passed < minimum) exit 1
        }
    ' "$1"
}

self_test() {
    local dir
    dir=$(mktemp -d)
    trap 'rm -rf -- "$dir"' RETURN
    printf '%s\n' 'test result: ok. 50 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 1.00s' 'test result: ok. 50 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.00s' > "$dir/pass"
    count_tests "$dir/pass"
    printf '%s\n' 'test result: ok. 89 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.00s' > "$dir/low"
    if count_tests "$dir/low"; then return 1; fi
    cp "$dir/pass" "$dir/fail"
    printf '%s\n' 'test result: FAILED. 100 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.00s' >> "$dir/fail"
    if count_tests "$dir/fail"; then return 1; fi
    cp "$dir/pass" "$dir/nonzero"
    printf '%s\n' 'test result: ok. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.00s' >> "$dir/nonzero"
    if count_tests "$dir/nonzero"; then return 1; fi
    : > "$dir/empty"
    if count_tests "$dir/empty"; then return 1; fi
    cp "$dir/pass" "$dir/malformed"
    printf '%s\n' 'test result: ok. unknown' >> "$dir/malformed"
    if count_tests "$dir/malformed"; then return 1; fi
    printf 'Test-count parser self-test: 6/6 passed\n'
}

case $# in
    0) self_test ;;
    1) count_tests "$1" ;;
    *) echo "Usage: $0 [cargo-test-output.log]" >&2; exit 2 ;;
esac

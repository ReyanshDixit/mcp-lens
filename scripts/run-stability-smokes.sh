#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
binary="${2:-${CARGO_TARGET_DIR:-target}/release/mcp-lens-gateway}"
run_native_test() {
    local log
    log=$(mktemp)
    if ! cargo test --release --locked --frozen -p mcp-lens-gateway --test multi_server "$1" -- --exact --nocapture | tee "$log" ||
       ! grep -Fq "test result: ok. 1 passed; 0 failed; 0 ignored;" "$log"; then
        rm -f "$log"
        return 1
    fi
    rm -f "$log"
}
smoke1() {
    python3 scripts/smoke-env-only.py "$binary"
}
smoke2() {
    run_native_test actual_binary_routes_isolated_servers_and_partial_failure
    run_native_test actual_binary_json_completion_logs_and_metrics_are_server_attributed
}
smoke3() {
    for run in 1 2 3; do
        echo "Forced shutdown repetition $run/3"
        run_native_test simultaneous_hanging_stdio_and_http_calls_share_one_shutdown_grace
    done
}
case "${1:-all}" in
    1) smoke1 ;;
    2) smoke2 ;;
    3) smoke3 ;;
    all) smoke1; smoke2; smoke3 ;;
    *) echo "Usage: $0 [1|2|3|all] [release-binary]" >&2; exit 2 ;;
esac

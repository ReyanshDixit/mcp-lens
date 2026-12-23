#!/usr/bin/env bash
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

binary="${MCP_LENS_SECURITY_BINARY:-${CARGO_TARGET_DIR:-target}/release/mcp-lens-gateway}"
image="${MCP_LENS_SECURITY_IMAGE:-mcp-lens:local}"
report_dir="${MCP_LENS_SECURITY_REPORT_DIR:-target/security-checks}"
failed=0

run_check() {
    local label="$1"
    shift
    if "$@"; then
        printf 'PASS: %s\n' "$label"
    else
        local result=$?
        printf 'FAIL: %s (exit %s)\n' "$label" "$result" >&2
        failed=1
    fi
}

run_xss_test() {
    local name="$1" output
    output=$(mktemp) || return 1
    if cargo test --release --locked --frozen -p mcp-lens-ui "$name" -- --exact 2>&1 | tee "$output" &&
        grep -Fq "test $name ... ok" "$output" &&
        grep -Fq "test result: ok. 1 passed; 0 failed; 0 ignored;" "$output"; then
        rm -f "$output"
        return 0
    fi
    rm -f "$output"
    return 1
}

run_check "RustSec audit (warnings denied)" cargo audit --deny warnings
run_check "cargo locked dependency fetch" cargo fetch --locked
run_check "cargo-deny advisory/index fetch" cargo deny --locked fetch db index
run_check "cargo-deny locked/frozen policy" cargo deny --locked --frozen check
run_check "calls, summary and detail XSS escaping" run_xss_test route_tests::xss_is_escaped_in_calls_summary_and_detail
run_check "server configuration HTML escaping" run_xss_test route_tests::maud_escapes_html_characters_in_server_configuration

docker_available=false
if command -v docker >/dev/null && docker info >/dev/null 2>&1; then
    docker_available=true
    if image_id=$(docker image inspect --format '{{.Id}}' "$image" 2>/dev/null); then
        if command -v trivy >/dev/null; then
            printf 'Scanning exact local image: %s (%s)\n' "$image" "$image_id"
            run_check "Trivy HIGH/CRITICAL vulnerabilities" bash scripts/scan-container.sh "$image_id"
        else
            printf 'SKIP: Trivy executable unavailable; local image %s was not scanned\n' "$image" >&2
        fi
    else
        printf 'SKIP: no inspectable local image %s; no remote image was substituted\n' "$image" >&2
    fi
else
    printf 'SKIP: Docker CLI or daemon unavailable; local container scan not run\n' >&2
fi

if [[ ! -x "$binary" ]]; then
    printf 'FAIL: release gateway binary is missing or not executable: %s\n' "$binary" >&2
    printf 'Build first: cargo fetch --locked && cargo build --release --workspace --locked --frozen\n' >&2
    failed=1
else
    run_check "owned local HTTP fixture checks" python3 scripts/security-http-checks.py "$binary" "$report_dir" "$docker_available"
fi

if (( failed )); then
    printf 'FAIL: at least one required or executed security check failed\n' >&2
    exit 1
fi
printf 'Security check execution completed; review individual PASS/WARN/SKIP lines before claiming coverage.\n'

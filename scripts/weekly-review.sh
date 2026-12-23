#!/usr/bin/env bash
# Print the weekly security checks without changing repository or GitHub state.
set -uo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." || exit 1
repo=ReyanshDixit/mcp-lens
export GH_HOST=github.com GH_PROMPT_DISABLED=1 GH_PAGER=cat
failures=0
printf 'Weekly security review for %s (%s)\n' "$repo" "$(date -u '+%Y-%m-%d %H:%M UTC')"
printf 'Manual checklist: review new human-authored PRs at https://github.com/%s/pulls; review the issues, Dependabot PRs, and advisories reported below.\n' "$repo"

check() {
    local label=$1 status
    shift
    printf '\n== %s ==\n' "$label"
    "$@"
    status=$?
    if (( status != 0 )); then
        printf 'FAILED: %s (exit %s)\n' "$label" "$status" >&2
        failures=$((failures + 1))
    fi
}

public_github() {
    python3 scripts/weekly-review-github.py "$1" "$repo"
}

github_check() {
    local view=$1
    shift
    if "$@"; then
        return 0
    fi
    printf '%s\n' 'GitHub CLI query failed; trying public REST.' >&2
    public_github "$view"
}

check "RustSec audit" cargo audit --file Cargo.lock --deny warnings
check "Dependency policy" cargo deny --locked check

if command -v gh >/dev/null && gh auth status --hostname github.com >/dev/null 2>&1; then
    check "Open Dependabot pull requests" github_check pulls gh pr list --repo "$repo" --search 'author:app/dependabot' --state open --limit 100
    check "Open issues (up to 50)" github_check issues gh issue list --repo "$repo" --state open --limit 50
else
    printf '\nGitHub CLI authentication unavailable; using read-only public GitHub REST endpoints.\n'
    check "Open Dependabot pull requests" public_github pulls
    check "Open issues (up to 50)" public_github issues
fi

check "Recent public Rust advisories for Cargo.lock packages" public_github advisories
printf '\nWeekly review: %d failed check(s).\n' "$failures"
(( failures == 0 ))

#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export WEEKLY_CALLS="$tmp/calls"
export PATH="$tmp:$PATH"

cat > "$tmp/cargo" <<'MOCK'
#!/bin/bash
printf 'cargo %s\n' "$*" >> "$WEEKLY_CALLS"
[[ $1 != audit || ${FAIL_AUDIT:-0} == 0 ]]
MOCK
cat > "$tmp/gh" <<'MOCK'
#!/bin/bash
printf 'gh %s\n' "$*" >> "$WEEKLY_CALLS"
if [[ $1 == auth ]]; then
    [[ ${NO_GH_AUTH:-0} == 0 ]]
else
    [[ ${FAIL_GH_QUERY:-0} == 0 ]]
fi
MOCK
cat > "$tmp/python3" <<'MOCK'
#!/bin/bash
printf 'python3 %s\n' "$*" >> "$WEEKLY_CALLS"
[[ $2 != advisories || ${FAIL_ADVISORIES:-0} == 0 ]]
MOCK
chmod +x "$tmp/cargo" "$tmp/gh" "$tmp/python3"

scripts/weekly-review.sh > "$tmp/auth-output" 2>&1
grep -Fq "gh pr list --repo ReyanshDixit/mcp-lens --search author:app/dependabot --state open" "$WEEKLY_CALLS"
grep -Fq "gh issue list --repo ReyanshDixit/mcp-lens --state open --limit 50" "$WEEKLY_CALLS"
grep -Fq "0 failed check(s)" "$tmp/auth-output"

: > "$WEEKLY_CALLS"
FAIL_GH_QUERY=1 scripts/weekly-review.sh > "$tmp/query-output" 2>&1
grep -Fq 'GitHub CLI query failed; trying public REST.' "$tmp/query-output"
grep -Fq 'weekly-review-github.py pulls' "$WEEKLY_CALLS"
grep -Fq 'weekly-review-github.py issues' "$WEEKLY_CALLS"

: > "$WEEKLY_CALLS"
if NO_GH_AUTH=1 FAIL_AUDIT=1 FAIL_ADVISORIES=1 scripts/weekly-review.sh > "$tmp/fallback-output" 2>&1; then
    printf '%s\n' 'Expected dependency and advisory failures to exit nonzero.' >&2
    exit 1
fi
grep -Fq "cargo deny --locked check" "$WEEKLY_CALLS"
grep -Fq "weekly-review-github.py pulls ReyanshDixit/mcp-lens" "$WEEKLY_CALLS"
grep -Fq "weekly-review-github.py issues ReyanshDixit/mcp-lens" "$WEEKLY_CALLS"
grep -Fq "weekly-review-github.py advisories ReyanshDixit/mcp-lens" "$WEEKLY_CALLS"
grep -Fq "2 failed check(s)" "$tmp/fallback-output"
printf '%s\n' 'Weekly review tests passed (authenticated commands, public fallback, continuation, aggregate failure).'

# Load the real helper without importing or exposing any GitHub credentials.
real_python=$(PATH="${PATH#*:}" command -v python3)
"$real_python" - <<'PY'
import contextlib
import io
import runpy

review = runpy.run_path("scripts/weekly-review-github.py")
show = review["show_advisories"]

def rows(path, **query):
    assert path == "/advisories" and query["ecosystem"] == "rust"
    yield {
        "ghsa_id": "GHSA-test",
        "html_url": "https://github.com/advisories/GHSA-test",
        "vulnerabilities": [
            {"package": {"ecosystem": "rust", "name": "tokio"}, "vulnerable_version_range": "<1"},
            {"package": {"ecosystem": "npm", "name": "tokio"}, "vulnerable_version_range": "<2"},
            {"package": {"ecosystem": "rust", "name": "not-in-this-workspace-test"}, "vulnerable_version_range": "<3"},
        ],
    }

show.__globals__["rows"] = rows
output = io.StringIO()
with contextlib.redirect_stdout(output):
    show()
text = output.getvalue()
assert "GHSA-test tokio (locked:" in text and "affected: <1)" in text
assert "affected: <2)" not in text and "affected: <3)" not in text
print("Advisory package filtering test passed.")
assert callable(review["fetch_page"])
from urllib.error import URLError
from unittest.mock import patch, MagicMock
fetch = review["fetch_page"]
response = MagicMock()
response.__enter__.return_value.read.return_value = b"[]"
response.__enter__.return_value.headers = {}
with patch.dict(fetch.__globals__, {"urlopen": MagicMock(side_effect=[URLError(TimeoutError()), response])}):
    assert fetch(None) == ([], "")
with patch.dict(fetch.__globals__, {"urlopen": MagicMock(side_effect=URLError(TimeoutError()))}):
    try:
        fetch(None)
    except URLError:
        assert fetch.__globals__["urlopen"].call_count == 2
    else:
        raise AssertionError("exhausted advisory retries were hidden")
print("Bounded transient retry test passed.")
PY

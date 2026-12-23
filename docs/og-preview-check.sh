#!/usr/bin/env bash
set -euo pipefail

if [[ $# -gt 1 ]]; then
    echo "Usage: $0 [public https URL]" >&2
    exit 2
fi
url=${1:-https://github.com/ReyanshDixit/mcp-lens}
case "$url" in
    https://*|http://*) ;;
    *) echo "FAIL: expected an HTTP(S) URL" >&2; exit 2 ;;
esac
html=$(mktemp)
trap 'rm -f "$html"' EXIT
echo "Checking public HTML metadata, not LinkedIn's cached preview: $url"
curl --fail --silent --show-error --location --max-redirs 5 --max-time 30 \
    --proto '=https,http' --proto-redir '=https,http' \
    --user-agent 'LinkedInBot/1.0' --output "$html" \
    --write-out 'HTTP %{http_code}\nFinal URL: %{url_effective}\n' -- "$url"
python3 - "$html" <<'PY'
from html.parser import HTMLParser
from pathlib import Path
import sys


class OpenGraph(HTMLParser):
    def __init__(self):
        super().__init__()
        self.metadata = {}

    def handle_starttag(self, tag, attrs):
        fields = dict(attrs)
        key = fields.get("property") or fields.get("name") or ""
        if tag.lower() == "meta" and key.startswith("og:"):
            value = fields.get("content") or ""
            if value.strip():
                self.metadata.setdefault(key, value.strip())


parser = OpenGraph()
parser.feed(Path(sys.argv[1]).read_text(encoding="utf-8", errors="replace"))
required = ("og:title", "og:description", "og:image")
for name in (*required, "og:url", "og:image:alt", "og:image:width", "og:image:height"):
    print(f"{name}: {parser.metadata.get(name, '(missing)')}")
missing = [name for name in required if name not in parser.metadata]
if missing:
    print("FAIL: missing " + ", ".join(missing), file=sys.stderr)
    sys.exit(1)
print("PASS: required Open Graph metadata present; inspect the actual preview manually.")
PY

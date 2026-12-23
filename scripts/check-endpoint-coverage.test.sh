#!/usr/bin/env bash
set -euo pipefail
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
checker="$script_dir/check-endpoint-coverage.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
gateway="$tmp/crates/mcp-lens-gateway/src"
ui="$tmp/crates/mcp-lens-ui/src"
mkdir -p "$gateway" "$ui"
cat > "$gateway/config.rs" <<'RUST'
impl Default for Listener {
    fn default() -> Self {
        Self { mcp_path: "/mcp".into() }
    }
}
RUST
cat > "$gateway/main.rs" <<'RUST'
fn main_router() -> Router {
    // Router::new().route("/comment", get(handler))
    Router::new()
        .route(
            "/health",
            get(handler),
        )
}
RUST
cat > "$gateway/routing.rs" <<'RUST'
pub fn router(&self, base: &str) -> Router {
    Router::new()
        .route(base, any(bare))
        .route(&format!("{base}/{{server}}"), any(per_server))
}
RUST
cat > "$gateway/operational.rs" <<'RUST'
Router::new().route("/healthz", get(health)).route("/metrics", get(metrics))
RUST
cat > "$ui/lib.rs" <<'RUST'
Router::new().route("/", get(summary)).route("/calls/{tool_call_id}", get(detail))
RUST
cat > "$tmp/README.md" <<'MARKDOWN'
| Request | Behavior |
| --- | --- |
| `/mcp` | Alias. |
| `/mcp/{server}` | Route. |
| `/mcp/example` | An example. |

| Page | Use |
| --- | --- |
| [Summary](http://127.0.0.1/) (`/`) | Summary. |
| `/calls/{tool_call_id}` | Call. |

| Endpoint | Semantics |
| --- | --- |
| `GET /health` | Legacy health. |
| `GET /healthz` | Health. |
| `GET /metrics` | Metrics. |

Other prose mentions `/new`.
MARKDOWN
cp "$tmp/README.md" "$tmp/README.original"
cp "$gateway/main.rs" "$tmp/main.original"
cp "$gateway/config.rs" "$tmp/config.original"
expect_failure() {
    local expected="$1"
    if "$checker" --root "$tmp" > "$tmp/result" 2>&1; then
        printf 'Unexpected endpoint coverage success: %s\n' "$expected" >&2
        exit 1
    fi
    grep -F "$expected" "$tmp/result"
}
"$checker" --root "$tmp"
[[ "$("$checker" --root "$tmp" --list-endpoints)" == $'/\n/calls/{tool_call_id}\n/health\n/healthz\n/mcp\n/mcp/{server}\n/metrics' ]]
printf 'Literal, multiline, parameterized, UI, and configured MCP routes: PASS\n'

printf '\nRouter::new().route("/new", get(new))\n' >> "$gateway/main.rs"
expect_failure 'Undocumented endpoint paths: /new'
sed '/GET \/metrics/a\| `GET /new` | New endpoint. |' "$tmp/README.original" > "$tmp/README.md"
"$checker" --root "$tmp"
printf 'Added route and exact endpoint row: PASS\n'

cp "$tmp/main.original" "$gateway/main.rs"
sed '/GET \/health`/d' "$tmp/README.original" > "$tmp/README.md"
expect_failure 'Undocumented endpoint paths: /health'

sed '/\/mcp\/{server}/d' "$tmp/README.original" > "$tmp/README.md"
expect_failure 'Undocumented endpoint paths: /mcp/{server}'

cp "$tmp/README.original" "$tmp/README.md"
sed 's#"/mcp"#"/other"#' "$tmp/config.original" > "$gateway/config.rs"
expect_failure 'Undocumented endpoint paths: /other, /other/{server}'

cp "$tmp/config.original" "$gateway/config.rs"
printf '\nRouter::new().route(dynamic_path(), get(handler))\n' >> "$gateway/main.rs"
expect_failure 'Unknown route path expression'
cp "$tmp/main.original" "$gateway/main.rs"
printf '\nRouter::new().nest("/nested", other_router())\n' >> "$gateway/main.rs"
expect_failure 'Unsupported route registration .nest'
printf 'Endpoint documentation coverage fixtures: PASS\n'

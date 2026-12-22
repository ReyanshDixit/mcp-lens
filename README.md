# mcp-lens

Self-hosted MCP observability and cost attribution in a single Rust binary.

## Phase 1

The workspace establishes a local Streamable HTTP MCP endpoint, SQLite-backed HTTP request telemetry, integer micro-USD attribution, and a server-rendered dashboard. It is a bootstrap, not yet an upstream MCP proxy or a tool-level billing engine.

| Crate | Responsibility |
| --- | --- |
| mcp-lens-core | MCP protocol and transport, request spans, cost arithmetic, storage contract |
| mcp-lens-gateway | Axum HTTP routing, service wiring and process lifecycle |
| mcp-lens-storage-sqlite | SQLite persistence and aggregation |
| mcp-lens-ui | Maud dashboard rendering |

## Run locally

```sh
cargo run --locked -p mcp-lens-gateway
```

- Dashboard: http://127.0.0.1:8080/
- MCP endpoint: http://127.0.0.1:8080/mcp
- Liveness: http://127.0.0.1:8080/health

The gateway binds exclusively to loopback. Do not expose it through a reverse proxy without authentication and appropriate origin controls.

Set `MCP_LENS_DATABASE` to override the default `mcp-lens.sqlite` database. Set `MCP_LENS_HTTP_RATE_MICROUSD` to a nonnegative integer to attribute a fixed amount to each completed MCP HTTP request. Without it, cost is unknown. Request headers, bodies and tool arguments are not persisted. HTTP timing measures response creation, not completion of an SSE stream.

## Verify

```sh
cargo fmt --all --check
cargo build --release --workspace --locked
cargo test --all --locked
cargo clippy --all-targets --workspace --locked -- -D warnings
```

Licensed under Apache-2.0; see [LICENSE](LICENSE).

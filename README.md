# mcp-lens

Self-hosted MCP observability and cost attribution in a single Rust binary.

## Phase 1

The workspace establishes a local Streamable HTTP MCP endpoint, SQLite-backed HTTP request telemetry, integer micro-USD attribution, and a server-rendered dashboard. Phase 2 adds the upstream MCP broker and per-tool OpenTelemetry spans. Phase 3 adds the independent tool-call cost event pipeline.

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

Set `MCP_LENS_DATABASE` to override the default `mcp-lens.sqlite` database. Set `MCP_LENS_HTTP_RATE_MICROUSD` to a nonnegative integer to attribute a fixed amount to each completed MCP HTTP request. Without it, cost is unknown. The Phase 1 HTTP request telemetry does not persist request headers, bodies or tool arguments. HTTP timing measures response creation, not completion of an SSE stream.

## Cost attribution

Each completed `tools/call` produces a `CostEvent`, including successful calls,
JSON-RPC errors, and gateway timeouts. It carries a UUID v4 unique to the
invocation, configured downstream server name, tool name, caller identity,
pricing model and cost source, non-negative cost, completion timestamp
(UTC Unix epoch milliseconds), span latency in milliseconds, status, and
`tenant_id`. In Phase 3 the tenant is always the literal `default`; it is
not an authentication or multi-tenant isolation mechanism. The current SQLite
schema has no tenants table; the event field is present now for future storage
work without adding that schema in Phase 3.

### Units and pricing models

All tool-call costs are signed 64-bit integers in micro-cents, constrained to
non-negative values: 1 USD = 100 cents = 100,000,000 (10^8) micro-cents.
This is distinct from Phase 1's legacy HTTP-request micro-USD counters and
is not included in the existing SQLite HTTP dashboard. Phase 3 supports USD
only.

| Model | Example configuration | Calculation |
| --- | --- | --- |
| Token | $3/M prompt and $15/M completion: 300,000,000 and 1,500,000,000 micro-cents per million tokens | 1,000 prompt and 500 completion tokens cost 300,000 + 750,000 = 1,050,000 micro-cents ($0.0105). |
| Fixed | $0.001 per call: 100,000 micro-cents | Each call costs 100,000 micro-cents, regardless of elapsed time. |
| Duration | $0.05 per second: 5,000,000 micro-cents per second | A 1,500 ms span costs 7,500,000 micro-cents ($0.075). |

Rates are integers per million tokens, not per token, so fractional per-token
prices remain representable. Token buckets are rounded separately using
round-half-up and added with checked arithmetic. Duration uses the same start
and end timestamps as the Phase 2 span, truncated to whole milliseconds, then
rounds `duration_ms * rate / 1000` half-up. Arithmetic uses checked i128
intermediates and rejects results that cannot fit in i64. For example,
5,001 ms at 27,778 micro-cents/sec yields 138,918 micro-cents after rounding;
1 ms at 500 micro-cents/sec is an exact half and rounds to 1.

### Downstream response annotations

A downstream server may attach cost metadata to the MCP tool result:

```json
{
  "_meta": {
    "cost": {
      "total_micro_cents": 1050000,
      "prompt_tokens": 1000,
      "completion_tokens": 500,
      "currency": "USD"
    }
  }
}
```

All four fields are optional; amounts and token counts must be i64 integers.
Currency, if supplied, must be USD (case-insensitive). Malformed annotations
and unsupported currencies log a warning and are treated as absent. A valid,
non-negative explicit total always wins over the configured model:
`cost_source=Annotation` and `pricing_model=None`. Without an explicit total,
the configured model is applied and retained in the event. Token pricing
requires both token counts. JSON-RPC error responses and timeouts have no
tool-result annotation and use configured pricing.

Negative totals or rates, missing or negative token counts, clock/arithmetic
errors, or overflow create a warning and a zero-cost event identifying the
configured pricing model. Cost computation and sink errors never change the
tool response. Pricing lookup and sink work run asynchronously after the
span finishes, with bounded waits, so a slow observability operation cannot
extend the broker's downstream request deadline. A sink that rejects or times
out is logged; delivery cannot be guaranteed by a failing sink and is not
retried automatically. The gateway drains pending attribution work at graceful
shutdown.

### Caller identity and startup

The inbound request can supply `_meta.identity` with optional `subject`,
`email`, and `role` strings. If the identity object is absent on an HTTP
request, the gateway reads the `X-Caller-Subject`, `X-Caller-Email`, and
`X-Caller-Role` headers. When an identity object exists it takes precedence
over headers, and an absent or empty subject becomes `anonymous`. A stdio
request without HTTP headers can only carry metadata; the current gateway
accepts inbound HTTP even when the downstream server uses stdio. Caller
identity is self-asserted attribution metadata, not authentication.

Set `MCP_LENS_SERVER_NAME` to the configured downstream server name (default
`downstream`). Phase 3 provides `PricingConfigSource` and an immutable
HashMap-backed implementation for injecting named pricing models, including
the examples in tests. The executable uses a zero fixed-rate model with this
source by default; real operator pricing configuration parsing is reserved
for later phases. Valid explicit annotations still take precedence.

`CostSink::record` accepts the complete cost event. Phase 3 supplies an
in-memory sink for testing and a non-database tracing sink for the executable.
Events may contain caller email and role; protect the resulting local logs
accordingly. Phase 4 will implement durable cost-event persistence, not
change the MCP protocol. The existing HTTP telemetry schema is unchanged.

## Cost attribution limitations

The gateway observes the MCP request and response at the protocol boundary.
It cannot see calls an MCP tool makes internally to an LLM (including
embedding search, extraction, completion, or summarization APIs). It does not
intercept those HTTP requests, cannot observe token usage inside the tool,
and cannot count prompt or completion tokens consumed internally.

For an LLM-backed tool, accurate cost attribution requires the downstream
server to participate by annotating its own computed `_meta.cost.total_micro_cents`
or by supplying both `prompt_tokens` and `completion_tokens`. The server is
responsible for the accuracy of its annotations. Alternatively, the
operator may configure a Fixed or Duration model as an approximation based
on invocation count or elapsed time, not actual LLM token usage. A Token
model without both token annotations produces a `MissingTokens` warning
and a zero-cost event. This is a structural limitation of observing at the
MCP layer, not a bug that a later phase will fix.

## Verify

```sh
cargo fmt --all -- --check
cargo build --workspace --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Licensed under Apache-2.0; see [LICENSE](LICENSE).

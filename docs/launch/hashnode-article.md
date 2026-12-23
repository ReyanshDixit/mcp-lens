---
title: "How we instrumented MCP tool calls with OpenTelemetry and exact cost attribution"
tags: [rust, mcp, observability, opentelemetry, ai]
# Operator metadata: set Hashnode's original article / canonical URL to the exact published DEV permalink. Do not paste this header into the public article.
---

# How we instrumented MCP tool calls with OpenTelemetry and exact cost attribution

> Disclosure: I maintain mcp-lens. This is a cross-post of my original DEV article. It was drafted with an AI writing tool using the project's source code and synthetic test evidence.

Imagine an agent session whose downstream tools are attributed $41 overnight. Which tool accounted for most of that amount? Was the cost an observed value or an operator's estimate? Did failures or timeouts contribute? This is a hypothetical example, not a real incident or invoice, but it exposes a problem: HTTP logs often cannot connect an agent's tool invocation to its downstream execution and cost.

[mcp-lens](https://github.com/ReyanshDixit/mcp-lens) is an Apache-2.0, self-hosted Rust gateway built around the Model Context Protocol (MCP). Its approach is to observe calls at the protocol boundary, produce correlated OpenTelemetry spans and cost events, and retain observations in SQLite. Exact attribution here means exact integer arithmetic on available pricing and usage data, not independent verification of a provider's invoice.

## Architecture: preserve sessions, observe invocations

The repository's [architecture diagram](https://github.com/ReyanshDixit/mcp-lens#architecture) describes the actual request path:

```text
Agent / MCP client
  |
  | Streamable HTTP
  v
Authenticated TLS reverse proxy (operator-managed in production)
  |
  v
Axum listener + Host validation
  |                         +--> /healthz, /readyz, /metrics
  |                         +--> /, /calls, /calls/{id}, /servers, /cost
  v
MCP path routing (/mcp/{server_name})
  |-- unknown / disabled -> 404
  |-- unavailable        -> 503
  |-- bare /mcp         -> sole enabled server, or 404
  v
rmcp StreamableHttpService (independent session manager per server)
  |-- initialize: negotiate capabilities; own downstream connection
  |-- tools/call: extract identity + W3C context
  |                start span; assign correlated invocation UUID
  |                   |
  |----> stdio child OR Streamable HTTP downstream
  |<---- result / JSON-RPC error / timeout
  |
  |-- finish span -------> OTLP collector (sampled)
  |                    +-> SQLite spans (sampled)
  |-- schedule async pricing + CostEvent
  |                    +-> SQLite cost_events + Prometheus metrics
  |
  v
Original result / error returned to client
```

The gateway needs a negotiated MCP session before it can forward calls to a downstream server. The per-server session manager prevents a session for one server from being accidentally routed to another. A client should discover a real downstream's tools with `tools/list` and preserve the session ID negotiated during initialization.

Four workspace crates keep transport/pricing, gateway process wiring, durable storage and the server-rendered UI separate.

## Correlate the trace and cost event

When an admitted tool call arrives with an incoming W3C traceparent in request metadata, the broker validates it and uses its parent context. Invalid traceparent produces a warning and a root span instead of terminating the request. The outgoing context travels in JSON-RPC metadata for stdio and in manually injected W3C HTTP headers for Streamable HTTP. Extraction occurs on each tool call; initialize's traceparent is not inherited.

This is the span-construction expression from [trace_context.rs](https://github.com/ReyanshDixit/mcp-lens/blob/main/crates/mcp-lens-core/src/trace_context.rs):

```rust
let span = tracer
    .span_builder(format!("tools/call {tool}"))
    .with_kind(SpanKind::Server)
    .with_start_time(start)
    .with_attributes([
        KeyValue::new("mcp.method.name", "tools/call"),
        KeyValue::new("mcp.session.id", session.to_owned()),
        KeyValue::new("mcp.protocol.version", protocol.to_owned()),
        KeyValue::new("mcp.tool.name", tool.to_owned()),
        KeyValue::new("server.name", server_name.to_owned()),
    ])
    .start_with_context(tracer, &parent);
```

The same source adds an invocation UUID to the span's `mcp.tool.call.id` attribute and retrieves the trace and span IDs. The corresponding CostEvent carries these identifiers, outcome, caller metadata, completion timestamp, duration and attribution source.

A span finishes with duration and success or error status. A sampled-out span might not be retained, while cost events can still be recorded. Rejected routes and calls rejected before admission do not generate tool spans or cost events. JSON-RPC errors and timeouts that occur after admission are attributed as their outcomes. Asynchronous persistence prevents a storage error from replacing the tool's normal response.

## Exact arithmetic without floating-point money

Pricing uses signed 64-bit micro-cents for events: 100,000,000 micro-cents per USD, or 1,000,000 per cent. Intermediate multiplication, addition and rounding are checked with 128-bit integers.

The actual rounding function from [pricing.rs](https://github.com/ReyanshDixit/mcp-lens/blob/main/crates/mcp-lens-core/src/pricing.rs):

```rust
pub fn round_half_up(a: i128, b: i128) -> Result<i64, PricingError> {
    if a < 0 || b <= 0 {
        return Err(PricingError::Overflow);
    }
    let rounded = a.checked_add(b / 2).ok_or(PricingError::Overflow)? / b;
    i64::try_from(rounded).map_err(|_| PricingError::Overflow)
}
```

For token pricing, the code uses checked multiplication, rounds the prompt and completion buckets separately, then checks their sum. Rates are specified per million tokens rather than per token, so fractional micro-cents per token can be represented without binary floating point.

Consider a hypothetical call with 1,000 prompt tokens and 500 completion tokens:

| Model | Calculation | Cost in micro-cents | USD |
| --- | --- | ---: | ---: |
| Token prompt at $3/M | 1000 × 300000000 / 1000000 | 300,000 | $0.003 |
| Token completion at $15/M | 500 × 1500000000 / 1000000 | 750,000 | $0.0075 |
| Token total | 300000 + 750000 | 1,050,000 | $0.0105 |
| Fixed at $0.001/call | Flat amount | 100,000 | $0.001 |
| Duration at $0.05/sec | 1500 ms × 5000000 / 1000 | 7,500,000 | $0.075 |

The models are alternatives, not additive charges. An explicit valid `_meta.cost.total_micro_cents` on the downstream result overrides configured pricing; otherwise the exact tool model takes precedence over the server default. A malformed or unsupported-currency annotation is discarded with a warning. Missing tokens, negative values and computation overflows result in zero-cost events rather than failed tool calls. USD is the only supported currency.

## Persist the evidence

The [migration](https://github.com/ReyanshDixit/mcp-lens/blob/main/crates/mcp-lens-storage-sqlite/migrations/0002_tenants_cost_events.sql) creates a unique `tool_call_id`, trace/span identifiers, server/tool/caller metadata, constrained status and nonnegative integer micro-cent amount. The separate sampled span table uses a composite primary key of trace ID and span ID. Both reference the seeded default tenant, and the cost table indexes tenant/time and trace/span lookups.

For example, [costs.rs](https://github.com/ReyanshDixit/mcp-lens/blob/main/crates/mcp-lens-storage-sqlite/src/costs.rs) streams this actual parameterized query for a per-server cost summary:

```sql
SELECT server_name, cost_micro_cents
FROM cost_events
WHERE tenant_id = ? AND timestamp BETWEEN ? AND ?
```

The three placeholders are tenant ID, inclusive start and end timestamps in Unix milliseconds. This deliberately avoids SQLite's 64-bit integer `SUM`, which can overflow when individual costs are valid but the aggregate exceeds the integer range. Instead, the implementation uses a checked i128 accumulator per server:

```rust
pub(crate) fn accumulate_cost(total: &mut i128, cost: i64) -> Result<(), StorageError> {
    *total = total
        .checked_add(i128::from(cost))
        .ok_or_else(|| invalid("cost total exceeds i128"))?;
    Ok(())
}
```

This preserves the integer total without rounding individual values into floating-point dollars.

## A local synthetic experiment

The project can be tried without credentials or provider charges. Install the pinned Rust toolchain through rustup and Python 3 for the test fixture.

```sh
git clone https://github.com/ReyanshDixit/mcp-lens.git
cd mcp-lens
cp mcp-lens.example.toml mcp-lens.toml
cargo run --locked -p mcp-lens-gateway -- --config mcp-lens.toml
```

The [quick start](https://github.com/ReyanshDixit/mcp-lens#quick-start) includes complete curl initialization, notification and tool-call commands. Check `/readyz` for the server registry and browse `/calls` after attribution completes.

The stock fixture returned the direct `echo` call and stored 100,000 micro-cents ($0.001). It did not return a normal `tools/list` array, so this stock example is a direct-call demonstration rather than proof of discovery-first GUI compatibility.

To test the larger hypothetical example, the repo also contains a [reproducible launch demo](https://github.com/ReyanshDixit/mcp-lens/blob/main/docs/launch/demo-evidence.md). Build and run from the checkout root:

```sh
cargo build --locked -p mcp-lens-gateway
python3 docs/launch/run-demo.py --binary target/debug/mcp-lens-gateway
```

On 2026-12-23, the actual gateway built from commit `24b0c80357bb688517c5c858637eaf6ca035b522` ran the fixture against a fresh local DB. The measured result (selected fields from the real synthetic output) was:

```json
{
  "correlated_cost_events": 14,
  "gateway_exit_code": 0,
  "protocol_sessions": 3,
  "stored_tool_spans": 14,
  "synthetic": true,
  "total_calls": 14,
  "total_micro_cents": 4100000000
}
```

All 14 calls succeeded across three separately initialized MCP routes, each with discoverable fixture tools. The configured rates were five lookups at $0.20, eight extractions at $1.25, and one summary at $30.00, totaling exactly $41.00. The five dashboard routes returned HTTP 200; cost events matched the 14 locally persisted spans, and a loopback OTLP receiver got a real export. These are **synthetic fixed-rate observations**, not an actual provider bill, and not a single wire session. No cloud account or real paid model request was needed.

![Synthetic dashboard showing calls and costs](https://raw.githubusercontent.com/ReyanshDixit/mcp-lens/main/docs/screenshots/after-summary.png)

The screenshot above was captured from an actual gateway displaying a separate, deterministic seeded dataset, rather than the 14-call workload just described.

## Know what the gateway cannot observe

A downstream tool might call an LLM provider internally. MCP does not automatically disclose those hidden requests, their tokens or the invoice. Accurate attribution requires trusted downstream annotations; fixed and duration models are estimates. The precise integer result is only as reliable as its inputs.

Caller identity metadata is asserted, not authenticated. Deploy behind an authenticated TLS reverse proxy, protect operational endpoints, and treat annotation-producing servers as trusted components. SQLite is local single-instance storage, and asynchronous observations may be lost during a crash. Readiness is gateway health plus server diagnostics, not a promise that every server is reachable. Session-based routing is supported; a universal stateless MCP proxy is not claimed.

The [repository](https://github.com/ReyanshDixit/mcp-lens), [operations guide](https://github.com/ReyanshDixit/mcp-lens/blob/main/docs/operations.md) and [pricing documentation](https://github.com/ReyanshDixit/mcp-lens#cost-attribution) explain these trade-offs. For operators already running MCP tools, the next useful experiment is to compare a trusted annotation with the corresponding provider bill and investigate any difference. That is a measurable way to validate cost attribution without mistaking observability for billing.

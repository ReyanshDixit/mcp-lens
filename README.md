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

## Architecture

```text
Agent
  |
  | Streamable HTTP request
  v
Axum listener and router -----> /healthz, /readyz, /metrics
  |
  v
rmcp StreamableHttpService
  |
  +-- initialize: negotiate capabilities and create downstream session
  |
  +-- tools/call: extract caller identity and per-call trace context
        |
        +-- start OpenTelemetry span; inject downstream W3C context
        |
        +-----> stdio child / Streamable HTTP downstream
        |                   |
        |<------------------+ result / JSON-RPC error / timeout
        |
        +-- finish span ---------------------> OTLP collector
        |         | trace_id, span_id, mcp.tool.call.id
        |         v
        |   checked pricing -> CostEvent -> CostSink
        |                         |          +-- in-memory test sink
        |                         |          +-- transient tracing sink
        |                         +-----------> Prometheus counters
        v
Agent receives the original result or error
```

Tool invocation UUID remains the `CostEvent.tool_call_id` and is also the
span's `mcp.tool.call.id` attribute. The event includes the exact `trace_id`
and `span_id` from the existing span, preserving trace correlation without
changing pricing or downstream wire behavior. HTTP caller headers come
from the inbound request even when the downstream transport is stdio.
Cost attribution remains asynchronous, so charging does not delay response
delivery or extend the downstream timeout.

## Production deployment

The executable uses a single listener and a single configured downstream.
Set one of the downstream variables and supply its arguments or URL as
described below. Other operational variables have the indicated defaults;
set them explicitly if you need different deployment values.

| Environment variable | Default / purpose |
| --- | --- |
| `MCP_LENS_PATH` | `/mcp`; static MCP route, not an operational endpoint |
| `MCP_LENS_PORT` | `8080`; TCP listener port |
| `MCP_LENS_BIND_ADDR` | `127.0.0.1`; explicitly set `0.0.0.0` for container networking only behind an authenticated ingress |
| `MCP_LENS_TIMEOUT_MS` | `30000`; downstream request deadline |
| `MCP_LENS_LOG_FORMAT` | `text`; set `json` for timestamp, level, target, message and current-span trace_id/span_id when active |
| `MCP_LENS_SHUTDOWN_GRACE_MS` | `30000`; zero is immediate cancellation |
| `MCP_LENS_DOWNSTREAM_HTTP` | Required for HTTP downstream, e.g. `http://mcp-server:9000/mcp` |
| `MCP_LENS_DOWNSTREAM_COMMAND` | Required for stdio downstream instead of HTTP |
| `MCP_LENS_DOWNSTREAM_ARGS` | JSON array, defaults to `[]` |
| `MCP_LENS_SERVER_NAME` | `downstream`; name for cost and metric labels |
| `MCP_LENS_DATABASE` | `mcp-lens.sqlite`; legacy HTTP telemetry database |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | OTLP HTTP collector base URL, normally `http://127.0.0.1:4318` |
| `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` | Optional exact trace exporter URL, normally ending in `/v1/traces` |
| `OTEL_EXPORTER_OTLP_HEADERS` | Optional OTLP collector credentials; protect them like other secrets |

The executable currently configures the fallback zero fixed-rate pricing model
and logs one startup WARN that unattributed costs will be recorded as zero.
Valid explicit annotations still win. Full pricing registry configuration
and authentication belong to later phases.

### Health, readiness and metrics

All endpoints share the MCP listener and existing Host validation.

- `GET /healthz` returns HTTP 200 while the process serves requests; no storage
  or downstream calls are made.
- `GET /readyz` returns HTTP 200 and JSON status when the gateway is initialized,
  accepting work, its SQLite storage responds, and the downstream registry
  (currently the single validated configuration) is loaded. Otherwise it returns
  HTTP 503 with a `failed_checks` array. The storage query is bounded to 250 ms.
  Readiness is not a downstream connectivity probe: stdio has per-session
  lifecycle and must not be spawned merely to check readiness. The downstream
  can be unavailable even when its registry entry is loaded.
- `GET /metrics` emits Prometheus text:
  - `mcp_lens_tool_calls_total{server,tool,status}`: completed tool calls.
  - `mcp_lens_cost_micro_cents_total{server,tool}`: attributed tool cost.
  - `mcp_lens_request_duration_seconds{server,tool}`: cumulative histogram
    buckets, sum and count for tool-call spans.
  - `mcp_lens_inflight_requests`: currently admitted tool calls.
  Counters are in-process and reset on restart. Event-derived values may
  briefly lag a call response; this is not the billing ledger. Metric
  label pairs are capped and overflow is grouped under `_other`.

JSON logging includes trace_id, span_id and tool_call_id in the active
tracing span fields, including cost processing and forced cancellation logs.
Startup and unrelated logs do not have a tool-call trace context.

### Graceful shutdown

SIGTERM and SIGINT stop admission of new tool calls and stop the HTTP
listener. In-flight calls are allowed to complete for the configured grace
period. At expiry, outstanding calls are signaled to cancel, log a WARN
and receive a shutdown JSON-RPC error when the connection remains open.
Normal drain exits with code 0; forced cancellation exits non-zero. A short
post-deadline cleanup gives cancelled calls a chance to emit span and cost
events, then closes remaining streams. Pending cost work and the OTLP exporter
are drained on exit; durable delivery is not guaranteed until Phase 4.

### Container deployment

```sh
docker build -t mcp-lens .
docker run --rm -p 127.0.0.1:8080:8080 \
  -e MCP_LENS_DOWNSTREAM_HTTP=http://mcp-server:9000/mcp \
  -e OTEL_EXPORTER_OTLP_ENDPOINT=http://otel-collector:4318 \
  -v mcp-lens-data:/data mcp-lens
```

The distroless image runs as non-root, defaults to port 8080, and uses the
binary's `healthcheck` command to probe its configured port at `/healthz`.
The container can bind all interfaces for ingress; do not publish it on a
public interface. Attach the container to the network containing the MCP and
OTLP services. Stdio deployments need to bundle their downstream executable
separately; the distroless image has no shell or Python interpreter.

**Security:** this single-binary gateway has no built-in authentication or TLS.
Deploy behind a reverse proxy that terminates TLS and authenticates clients,
including the metrics and administrative endpoints. Only trusted proxies
should reach the gateway. The proxy must forward an allowed loopback Host
header matching the configured port. Inbound caller identity is asserted
metadata; the proxy must strip untrusted identity headers and supply verified
values where applicable. Do not expose raw logs containing caller details.

## Known limitations

- Internal LLM usage remains invisible at the MCP boundary; accurate costs
  require downstream annotations (see Cost attribution limitations).
- Trace context is manually extracted and injected for each tools/call. A
  parent on initialize is not inherited by later calls; the agent must send
  traceparent on each tool call. HTTP propagation is not universal outbound
  HTTP instrumentation and does not observe internal tool network calls.
- The Phase 1 schema still lacks the tenants table and seeded default row.
  Cost events carry `tenant_id=default`; creating that table, cost_events
  and a foreign key is deferred explicitly to Phase 4. Neither schema nor
  the UI has been changed here.
- The broker supports the initialize/session MCP lifecycle through 2025-11-25.
  Newer stateless discovery/subscription lifecycle and byte-for-byte unknown
  extension forwarding are not implemented.
- Phase 3 cost sinks are transient/test or tracing-based, not durable. Registry
  configuration, authentication, authorization and multi-tenancy belong to
  later phases. Readiness checks the loaded registry, not live downstream
  availability.

## Verify

```sh
cargo fmt --all -- --check
cargo build --workspace --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Licensed under Apache-2.0; see [LICENSE](LICENSE).

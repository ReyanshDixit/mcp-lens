# mcp-lens

Self-hosted MCP observability and cost attribution in a single Rust binary.

## Phase 1

mcp-lens is a self-hosted MCP gateway with SQLite-backed tool-call observability, integer micro-cent cost attribution, OpenTelemetry spans, and a server-rendered dashboard. Phase 5 displays the durable Phase 4 records on the same HTTP listener as the broker. Phase 6 adds TOML configuration for startup.

| Crate | Responsibility |
| --- | --- |
| mcp-lens-core | MCP protocol and transport, request spans, cost arithmetic, storage contract |
| mcp-lens-gateway | Axum HTTP routing, service wiring and process lifecycle |
| mcp-lens-storage-sqlite | SQLite persistence and aggregation |
| mcp-lens-ui | Maud dashboard rendering |

## Run locally

```sh
cp mcp-lens.example.toml mcp-lens.toml
cargo run --locked -p mcp-lens-gateway -- --config mcp-lens.toml
```

- Dashboard: http://127.0.0.1:8080/
- MCP endpoint: http://127.0.0.1:8080/mcp
- Liveness: http://127.0.0.1:8080/health

The gateway binds to loopback by default. Do not expose it through a reverse proxy without authentication and appropriate origin controls.

Set `MCP_LENS_DB_PATH` to override the default `./mcp-lens.db` database. The earlier `MCP_LENS_DATABASE` variable remains a compatibility fallback. To upgrade a legacy default-path installation, explicitly point at its existing `mcp-lens.sqlite` file. Set `MCP_LENS_HTTP_RATE_MICROUSD` to a nonnegative integer to attribute a fixed amount to each completed MCP HTTP request. Without it, cost is unknown. The Phase 1 HTTP request telemetry does not persist request headers, bodies or tool arguments. HTTP timing measures response creation, not completion of an SSE stream.

## Cost attribution

Each completed `tools/call` produces a `CostEvent`, including successful calls,
JSON-RPC errors, and gateway timeouts. It carries a UUID v4 unique to the
invocation, configured downstream server name, tool name, caller identity,
pricing model and cost source, non-negative cost, completion timestamp
(UTC Unix epoch milliseconds), span latency in milliseconds, status, and
`tenant_id`. In Phase 3 the tenant is always the literal `default`; it is
not an authentication or multi-tenant isolation mechanism. Phase 4 seeds the
`default` tenant and enforces its foreign key in durable cost rows.

### Units and pricing models

All tool-call costs are signed 64-bit integers in micro-cents, constrained to
non-negative values: 1 USD = 100 cents = 100,000,000 (10^8) micro-cents.
This is distinct from Phase 1's legacy HTTP-request micro-USD counters, which
are displayed separately as all-time HTTP telemetry, not tool-call costs.
Currency support remains USD only.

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
`downstream`). Phase 4 loads SQLite pricing rows at startup into a cache.
A tool-specific model takes precedence over the server-wide default; missing
models use zero fixed-rate pricing. Valid explicit annotations still take
precedence. See the seeding command below.

`CostSink::record` receives the complete cost event; the executable now uses
`SqliteCostSink` and an independent SQLite OpenTelemetry span exporter alongside
OTLP. Protect the database and logs: events may contain caller email and role,
and the stored downstream URL/arguments may contain secrets. The in-memory
implementations remain available for unchanged Phase 1-3 tests.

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
        +-- finish span ---------------------> OTLP collector / SQLite spans
        |         | trace_id, span_id, mcp.tool.call.id
        |         v
        |   checked pricing -> CostEvent -> CostSink
        |                         |          +-- in-memory test sink
        |                         |          +-- SQLite cost_events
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

### Configuration

Copy [mcp-lens.example.toml](mcp-lens.example.toml) to `mcp-lens.toml`, then
adjust the server command or URL and pricing. The example enables a runnable
stdio fixture from a source checkout; its HTTP example is disabled by default.
Paths are relative to the process working directory, not the config file.

File selection: `--config <path>` > `MCP_LENS_CONFIG` >
`./mcp-lens.toml` if present. A missing explicitly selected file is an error;
if the implicit file is absent, the gateway uses defaults and environment.
Value precedence is environment > TOML > compiled default, so production
deployment variables can override checked-in configuration without editing it.
Unknown sections and keys, wrong types, unsafe paths, invalid ranges and invalid
server/model combinations stop startup. TOML syntax itself must be valid even
when a field is overridden. Explicit database paths must have a writable parent.
Unknown pricing references are rejected before opening a new or in-memory database. References to an existing database server must be checked after opening that database and running migrations, but before registry writes or listener binding.

| TOML key | Environment override (highest priority first) | Default / purpose |
| --- | --- | --- |
| `listener.host` | `MCP_LENS_HOST`, `MCP_LENS_BIND_ADDR` | `127.0.0.1`; `0.0.0.0` also allowed behind authenticated ingress |
| `listener.port` | `MCP_LENS_PORT` | `8080`; 1-65535 |
| `listener.mcp_path` | `MCP_LENS_PATH` | `/mcp`; static route, not a dashboard or operational endpoint |
| `storage.db_path` | `MCP_LENS_DB_PATH`, `MCP_LENS_DATABASE` | `./mcp-lens.db`; `:memory:` is testing only |
| `storage.max_connections` | `MCP_LENS_SQLITE_MAX_CONNECTIONS` | `8`; positive |
| `storage.retention_days` | `MCP_LENS_RETENTION_DAYS` | `30`; 0 disables retention |
| `storage.retention_check_interval_secs` | `MCP_LENS_RETENTION_CHECK_INTERVAL_SECS` | `3600`; positive |
| `observability.otlp_endpoint` | `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT`, `OTEL_EXPORTER_OTLP_ENDPOINT` | Optional exact trace URL; SDK default `http://127.0.0.1:4318/v1/traces`; generic env URL gets `/v1/traces` appended |
| `observability.service_name` | `MCP_LENS_SERVICE_NAME`, `OTEL_SERVICE_NAME` | `mcp-lens` |
| `observability.sampling_ratio` | `MCP_LENS_SAMPLING_RATIO` | `1.0`; finite ratio 0-1 |
| `observability.log_format` | `MCP_LENS_LOG_FORMAT` | `pretty` (existing text formatter) or `json`; legacy env `text` accepted |
| `observability.http_rate_microusd` | `MCP_LENS_HTTP_RATE_MICROUSD` | Optional nonnegative legacy HTTP request cost (separate from tool pricing) |
| `shutdown.grace_ms` | `MCP_LENS_SHUTDOWN_GRACE_MS` | `30000`; must be positive in Phase 6 (zero formerly meant immediate cancellation) |
| `timeout.downstream_ms` | `MCP_LENS_TIMEOUT_MS` | `30000`; positive |

The standard OTLP exporter environment, including `OTEL_EXPORTER_OTLP_HEADERS`,
remains supported. Protect credentials and do not embed them in URL paths or
commands. Effective configuration is logged at INFO with URL credentials and
query strings removed, child argument values omitted, and exporter headers
never logged. Sampling below 1 intentionally reduces retained spans (including
SQLite trace metadata); cost events continue to be attributed independently.

Each `[[servers]]` entry has a unique nonempty name, transport `stdio` or
`http`, and optional `enabled` (default true). Stdio requires a command and
accepts an optional string array of arguments; HTTP requires an absolute HTTP(S)
URL. The original transparent broker routes to exactly one downstream per
gateway process: enable one TOML server, leaving other registry entries disabled.
Multiple enabled TOML servers without a legacy transport override are rejected;
there is no tool-name multiplexing or multi-server session routing. Historical
database registry rows are displayed but do not select the active downstream.

Environment-only deployments still work. Set exactly one of
`MCP_LENS_DOWNSTREAM_HTTP` or `MCP_LENS_DOWNSTREAM_COMMAND`; the latter
accepts `MCP_LENS_DOWNSTREAM_ARGS` as a JSON array (default `[]`).
`MCP_LENS_SERVER_NAME` defaults to `downstream`. These legacy variables
select one active downstream instead of the TOML selection; all TOML registry
rows are still upserted and a same-named legacy row takes precedence. Without a
legacy transport, a server name override applies to the selected TOML server,
so configure pricing for that effective name. No new array-valued environment
override is introduced. The legacy `MCP_LENS_HTTP_RATE_MICROUSD` is retained for
the separate Phase 1 HTTP request metric.

Each `[[pricing]]` entry identifies a server and optionally a tool (omitted
means the server-wide default). A fixed model uses `cost_micro_cents`, a
duration model uses `rate_per_second_micro_cents`, and a token model requires
both `prompt_rate_per_million_micro_cents` and
`completion_rate_per_million_micro_cents`. All are nonnegative integers.
Explicit response cost annotations still win. TOML upserts run before loading
the pricing cache; restart to apply changes. The actual existing schema has
a unique partial index on server name where tool name IS NULL, so the same
transactional upsert updates a server default in place without duplication.

TOML configuration is **additive, not subtractive**. Registry and pricing rows
absent from the file remain in SQLite. Existing pricing rows remain active in
the cache; removing an entry from TOML does not remove its pricing from the
database. To discontinue a row, manage it explicitly in SQLite while the
gateway is stopped. A startup warning identifies the active server when it has
no configured pricing model. Authentication is not built in.

### Durable SQLite storage and retention

The embedded ordered SQLx migrations preserve legacy `request_spans`, create
and seed `tenants` with `default`, add `cost_events` and correlated OTel `spans`,
and create `pricing_models` and `server_config`. Migration failure stops startup.
SQLite uses WAL for file databases, NORMAL synchronous mode, foreign keys on
every connection and a five-second busy timeout. The shared-cache in-memory
database uses SQLite's memory journal, is for testing only, and loses all data
on process restart. Keep file databases on a local writable filesystem; do not
share WAL files over a network filesystem.

Cost inserts use transactions and retry SQLITE_BUSY / SQLITE_LOCKED three times
after 10, 50 and 250 ms. The gateway's asynchronous SQLite sink has a 30-second
deadline instead of the transient sink's 100 ms. Responses do not wait for
cost persistence; graceful shutdown drains pending costs and flushes spans
before closing the pool. Committed rows survive normal restarts; abrupt process
failure, export queue saturation or permanent storage errors can lose pending
observations. There is no durable outbox or exactly-once delivery guarantee.

Retention runs hourly by default, deleting rows strictly older than the
configured cutoff in transactions of at most 10,000 rows per table, logging each
nonempty batch. It also prunes legacy HTTP request spans using their original
UTC timestamp. Set days to 0 for unlimited retention and manage disk usage
yourself. Deletion makes SQLite pages reusable but does not automatically
shrink the database file. Pricing and tenant rows are not pruned.

### Deprecated seed pricing CLI

```sh
MCP_LENS_DB_PATH=./mcp-lens.db cargo run --locked -p mcp-lens-gateway -- \
  seed-pricing --server downstream --tool '*' --model '{"Fixed":{"cost_micro_cents":100000}}'
MCP_LENS_DB_PATH=./mcp-lens.db cargo run --locked -p mcp-lens-gateway -- \
  seed-pricing --server downstream --tool search --model '{"Token":{"prompt_rate_per_million_micro_cents":300000000,"completion_rate_per_million_micro_cents":1500000000}}'
```

Prefer `[[pricing]]` in TOML. The compatibility command is deprecated but remains functional. Use `{"Duration":{"rate_per_second_micro_cents":5000000}}` for duration
pricing. Quote the wildcard; it represents the unique server default. Re-seeding
updates the same row. Seed before starting (or restart afterwards); the cache
has an explicit refresh API but no admin endpoint. Startup TOML entries supersede matching seeded rows; unrelated seeded rows are preserved.

The dashboard read APIs use `SqliteStore` for paginated cost events and count,
inclusive timestamp range summaries by server/tool/caller, recent spans and
trace hierarchy, tenants and servers. The core `SpanStore` trait also exposes
`metrics_summary` and `get_cost_event`; their SQLite implementation uses the
existing schema. All cost and OTel timestamps use Unix epoch milliseconds;
legacy HTTP records retain their original text timestamp.
Query metadata in `.sqlx/` is generated from the migrated schema for offline
compile-time SQL checks.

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

## Dashboard (Phase 5)

Open the gateway's own listener, normally `http://127.0.0.1:8080/`. The UI
uses Maud server-rendered HTML and one embedded CSS stylesheet, with ordinary
GET forms and links; no JavaScript or external resources. All views use
the default tenant and UTC timestamps. The listener retains its Host validation.
The UI has no built-in authentication: protect it behind the same authenticated
TLS reverse proxy as the MCP endpoint. The call detail and server configuration
pages may display caller contact details, downstream arguments, or URLs that
contain secrets, so expose these views only to authorized operators.

| Route | Content and parameters |
| --- | --- |
| `/` | Last 24 hours by default; override with inclusive `from` and `to` Unix epoch milliseconds. Shows total calls, USD cost, p95 latency, failures and timeouts, and the five highest-cost server/tool pairs. |
| `/calls` | All retained calls newest first; exact `server`, `tool`, `trace` (trace ID), `status` (ok/error/timeout), optional `from` and `to`, 1-indexed `page`, `per_page` (default 50, maximum 200). |
| `/calls/{tool_call_id}` | Complete cost observation and local trace hierarchy, including external-parent annotations and a link to other calls in the same trace. Unknown or retained-out IDs return HTTP 404. |
| `/servers` | Persisted server configuration and default pricing model references, not live connectivity. |
| `/cost` | Inclusive time-range cost breakdowns by server, tool and caller. `server` selects the tool breakdown, defaulting to the first server; server and caller totals cover all servers in the range. |

The default MCP endpoint is `/mcp`. `MCP_LENS_PATH` must not be `/`, `/calls`,
`/calls/...`, `/servers`, `/cost` or an existing operational endpoint;
startup rejects collisions. Dashboard responses are not cached and carry a
restrictive Content Security Policy. USD presentation uses integer rounding:
four decimals below one dollar, two decimals and thousands separators otherwise.
Latency uses milliseconds under 1000 and seconds with two decimals otherwise.
Failure counts and rates include timeouts, also reported separately. The p95
uses the requested zero-indexed `count * 95 / 100` ordered latency offset;
an empty range displays an explicit empty state rather than implying observed
zero-cost calls. Each query reads committed SQLite data; asynchronous exports
may arrive at slightly different times.

## Known limitations

- Internal LLM usage remains invisible at the MCP boundary; accurate costs
  require downstream annotations (see Cost attribution limitations).
- Trace context is manually extracted and injected for each tools/call. A
  parent on initialize is not inherited by later calls; the agent must send
  traceparent on each tool call. HTTP propagation is not universal outbound
  HTTP instrumentation and does not observe internal tool network calls.
- The tenants schema and default row now exist, but all gateway events still
  use `default`. Authorization, tenant-scoped trace access and multi-tenant
  isolation belong to later phases. External parent spans are not persisted
  unless observed by this gateway; trace hierarchy includes locally observed spans.
- The broker supports the initialize/session MCP lifecycle through 2025-11-25.
  Newer stateless discovery/subscription lifecycle and byte-for-byte unknown
  extension forwarding are not implemented.
- The dashboard displays persisted observations, which may lag an in-flight
  tool call or pending span export. Trace filtering uses persisted cost rows,
  independently of span export timing; detail trees contain locally stored
  spans only. Multi-server routing, authentication and multi-tenancy belong to later phases. Readiness checks
  the loaded registry, not live downstream availability.

## Verify

```sh
cargo fmt --all -- --check
cargo build --workspace --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Licensed under Apache-2.0; see [LICENSE](LICENSE).

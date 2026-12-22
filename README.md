<div align="center">

# mcp-lens

**Self-hosted observability and cost attribution gateway for the Model Context Protocol.**

A single Rust binary that sits between MCP agents and downstream MCP servers, records every tool call as a correlated OpenTelemetry span and integer micro-cent cost event in SQLite, and serves a server-rendered dashboard on the same HTTP listener.

[![CI](https://github.com/ReyanshDixit/mcp-lens/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/ReyanshDixit/mcp-lens/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/License-Apache%202.0-blue.svg?style=flat-square)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.100%2B-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![SQLite](https://img.shields.io/badge/SQLite-3-003B57?style=flat-square&logo=sqlite&logoColor=white)](https://www.sqlite.org/)
[![OpenTelemetry](https://img.shields.io/badge/OpenTelemetry-OTLP-425CC7?style=flat-square&logo=opentelemetry&logoColor=white)](https://opentelemetry.io/)
[![Docker](https://img.shields.io/badge/Docker-distroless%20nonroot-2496ED?style=flat-square&logo=docker&logoColor=white)](Dockerfile)
[![MCP](https://img.shields.io/badge/MCP-Streamable%20HTTP-6E56CF?style=flat-square)](https://modelcontextprotocol.io/)

</div>

---

<h2 align="center">What it does</h2>

- **Brokers MCP traffic transparently.** Inbound Streamable HTTP (`/mcp`) is forwarded to a downstream MCP server over stdio or Streamable HTTP. Initialization and capability negotiation are proxied, and downstream JSON-RPC errors are returned unchanged.
- **Traces every tool call.** One OpenTelemetry span per `tools/call` with `mcp.method.name`, `mcp.session.id`, `mcp.protocol.version`, `mcp.tool.name`, and `mcp.tool.call.id`, exported over OTLP and persisted to SQLite.
- **Prices every tool call.** `Token`, `Fixed`, and `Duration` pricing models in integer micro-cents, with downstream `_meta.cost` annotations taking precedence.
- **Shows the result.** A five-page server-rendered dashboard over the same listener as the broker.

| Crate | Responsibility |
| --- | --- |
| `mcp-lens-core` | MCP protocol and transport, request spans, cost arithmetic, storage contract |
| `mcp-lens-gateway` | Axum routing, configuration, service wiring and process lifecycle |
| `mcp-lens-storage-sqlite` | SQLite persistence and aggregation |
| `mcp-lens-ui` | Maud dashboard rendering |

<h2 align="center">Architecture</h2>

```text
Agent
  |  Streamable HTTP request
  v
Axum listener and router  ----> /healthz, /readyz, /metrics
  |
  v
rmcp StreamableHttpService
  |-- initialize: negotiate capabilities, create downstream session
  |-- tools/call: extract caller identity and per-call trace context
  |                start OpenTelemetry span, inject downstream W3C context
  |-----> stdio child / Streamable HTTP downstream
  |<---- result / JSON-RPC error / timeout
  |-- finish span ------------> OTLP collector / SQLite spans
  |        trace_id, span_id, mcp.tool.call.id
  v
  |-- checked pricing -> CostEvent -> CostSink
  |        +-- SQLite cost_events
  v
Agent receives the original result or error
```

The tool invocation UUID is both the `CostEvent.tool_call_id` and the span attribute `mcp.tool.call.id`. The cost event carries the exact `trace_id` and `span_id` from the span, so pricing and wire behaviour are unchanged while correlation is preserved. Cost attribution runs asynchronously after the span finishes, so it never delays the response or extends the downstream timeout.

<h2 align="center">Quick start</h2>

Requirements: Rust 1.100+ (pinned in `rust-toolchain.toml`). The example configuration spawns a Python fixture over stdio; Python 3 is needed only for that fixture.

```sh
cp mcp-lens.example.toml mcp-lens.toml
cargo run --locked -p mcp-lens-gateway -- --config mcp-lens.toml
```

| Endpoint | URL |
| --- | --- |
| Dashboard | `http://127.0.0.1:8080/` |
| MCP endpoint | `http://127.0.0.1:8080/mcp` |
| Liveness | `http://127.0.0.1:8080/healthz` |
| Readiness | `http://127.0.0.1:8080/readyz` |
| Metrics | `http://127.0.0.1:8080/metrics` |

The gateway binds to loopback by default. Do not expose it through a reverse proxy without authentication and appropriate origin controls.

<h2 align="center">Configuration</h2>

Copy [`mcp-lens.example.toml`](mcp-lens.example.toml) to `mcp-lens.toml` and adjust the server command or URL and pricing. Paths are relative to the process working directory, not the configuration file.

**File selection:** `--config <path>` > `MCP_LENS_CONFIG` > `./mcp-lens.toml` if present. A missing explicitly selected file is an error; if the implicit file is absent, defaults and environment variables are used.

**Value precedence:** environment > TOML > compiled default, so deployment variables can override checked-in configuration without editing it. Unknown sections and keys, wrong types, unsafe paths, invalid ranges, and invalid server/model combinations stop startup. TOML syntax must be valid even when a field is overridden.

| TOML key | Environment override | Default |
| --- | --- | --- |
| `listener.host` | `MCP_LENS_HOST`, `MCP_LENS_BIND_ADDR` | `127.0.0.1` (`0.0.0.0` behind authenticated ingress) |
| `listener.port` | `MCP_LENS_PORT` | `8080` (1-65535) |
| `listener.mcp_path` | `MCP_LENS_PATH` | `/mcp`; must not collide with dashboard or operational routes |
| `listener.allowed_hosts` | `MCP_LENS_ALLOWED_HOSTS` (comma-separated) | `[]`; additional explicitly allowed Host names or host:port authorities |
| `storage.db_path` | `MCP_LENS_DB_PATH`, `MCP_LENS_DATABASE` | `./mcp-lens.db` (`:memory:` for tests only) |
| `storage.max_connections` | `MCP_LENS_SQLITE_MAX_CONNECTIONS` | `8` |
| `storage.retention_days` | `MCP_LENS_RETENTION_DAYS` | `30`; `0` disables retention |
| `storage.retention_check_interval_secs` | `MCP_LENS_RETENTION_CHECK_INTERVAL_SECS` | `3600` |
| `observability.otlp_endpoint` | `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT`, `OTEL_EXPORTER_OTLP_ENDPOINT` | SDK default `http://127.0.0.1:4318/v1/traces` |
| `observability.service_name` | `MCP_LENS_SERVICE_NAME`, `OTEL_SERVICE_NAME` | `mcp-lens` |
| `observability.sampling_ratio` | `MCP_LENS_SAMPLING_RATIO` | `1.0` (0-1) |
| `observability.log_format` | `MCP_LENS_LOG_FORMAT` | `pretty` or `json` (legacy `text` alias) |
| `observability.http_rate_microusd` | `MCP_LENS_HTTP_RATE_MICROUSD` | unset; legacy HTTP request cost |
| `shutdown.grace_ms` | `MCP_LENS_SHUTDOWN_GRACE_MS` | `30000`; must be positive |
| `timeout.downstream_ms` | `MCP_LENS_TIMEOUT_MS` | `30000`; positive |

The standard OTLP exporter environment, including `OTEL_EXPORTER_OTLP_HEADERS`, remains supported. Effective configuration is logged at `INFO` with URL credentials and query strings removed, child argument values omitted, and exporter headers never logged.

**Servers.** Each `[[servers]]` entry has a unique nonempty `name`, `transport` (`stdio` or `http`), and optional `enabled` (default `true`). Stdio requires `command` and accepts an optional `args` array. HTTP requires an absolute HTTP(S) `url`. The transparent broker routes to exactly one downstream per process: enable one TOML server and leave other registry entries disabled. Multiple enabled TOML servers without a legacy transport override are rejected. Historical database registry rows are displayed but do not select the active downstream.

**Environment-only deployments.** Set exactly one of `MCP_LENS_DOWNSTREAM_HTTP` or `MCP_LENS_DOWNSTREAM_COMMAND`; the latter accepts `MCP_LENS_DOWNSTREAM_ARGS` as a JSON array. `MCP_LENS_SERVER_NAME` defaults to `downstream`. These legacy variables select one active downstream instead of the TOML selection; all TOML registry rows are still upserted.

**Pricing.** Each `[[pricing]]` entry identifies a `server` and optionally a `tool` (omitted means the server-wide default). A `fixed` model uses `cost_micro_cents`, a `duration` model uses `rate_per_second_micro_cents`, and a `token` model requires both `prompt_rate_per_million_micro_cents` and `completion_rate_per_million_micro_cents`. All are nonnegative integers. TOML upserts run before loading the pricing cache; restart to apply changes.

TOML configuration is **additive, not subtractive**: registry and pricing rows absent from the file remain in SQLite. Removing an entry from TOML does not remove its pricing; manage that explicitly in SQLite while the gateway is stopped.

<h2 align="center">Cost attribution</h2>

Every completed `tools/call` produces a `CostEvent` - including successful calls, JSON-RPC errors, and gateway timeouts - carrying the invocation UUID, server, tool, caller identity, pricing model and source, non-negative cost, completion timestamp (UTC epoch milliseconds), latency, status, and `tenant_id` (always `default`; not an isolation mechanism).

### Units and pricing models

All costs are signed 64-bit integers in micro-cents, non-negative: `1 USD = 100 cents = 100,000,000 (10^8) micro-cents`. Currency support is USD only.

| Model | Example configuration | Calculation |
| --- | --- | --- |
| Token | `$3/M` prompt and `$15/M` completion: `300,000,000` and `1,500,000,000` micro-cents per million tokens | 1,000 prompt + 500 completion tokens = `300,000 + 750,000 = 1,050,000` micro-cents (`$0.0105`) |
| Fixed | `$0.001` per call: `100,000` micro-cents | Each call costs `100,000` micro-cents regardless of elapsed time |
| Duration | `$0.05` per second: `5,000,000` micro-cents per second | A 1,500 ms span costs `7,500,000` micro-cents (`$0.075`) |

Rates are per million tokens so fractional per-token prices remain representable. Token buckets round separately (round-half-up) and are added with checked arithmetic. Duration uses the span start/end timestamps truncated to milliseconds and rounds `duration_ms * rate / 1000` half-up. Arithmetic uses checked `i128` intermediates and rejects results that cannot fit in `i64`.

### Downstream annotations

A downstream server may attach cost metadata to a tool result:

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

All fields are optional; amounts and token counts must be `i64` integers. Currency, if supplied, must be USD (case-insensitive). Malformed annotations and unsupported currencies log a warning and are treated as absent. A valid non-negative explicit total always wins over the configured model (`cost_source=Annotation`, `pricing_model=None`). Token pricing requires both token counts. JSON-RPC errors and timeouts have no annotation and use configured pricing.

Negative totals or rates, missing or negative token counts, clock or arithmetic errors, or overflow produce a warning and a zero-cost event identifying the configured model. Cost computation and sink errors never change the tool response. Pricing lookup and sink writes run asynchronously with bounded waits, so a slow observability operation cannot extend the downstream deadline. The gateway drains pending attribution work at graceful shutdown; delivery is not guaranteed by a failing sink and is not retried automatically.

### Caller identity

The inbound request can supply `_meta.identity` with optional `subject`, `email`, and `role`. If absent on an HTTP request, the gateway reads `X-Caller-Subject`, `X-Caller-Email`, and `X-Caller-Role`. An identity object takes precedence over headers; an absent or empty subject becomes `anonymous`. A stdio downstream has no HTTP headers, but the inbound HTTP request still carries them. Caller identity is self-asserted attribution metadata, not authentication.

### Limitations

The gateway observes MCP requests and responses at the protocol boundary. It cannot see calls an MCP tool makes internally to an LLM (embedding search, extraction, completion, summarization), does not intercept those HTTP requests, and cannot count tokens consumed inside the tool. For an LLM-backed tool, accurate cost attribution requires the downstream server to annotate its own `_meta.cost`, or a Fixed/Duration model used as an approximation. A Token model without both token annotations produces a `MissingTokens` warning and a zero-cost event. This is a structural limitation of observing at the MCP layer.

<h2 align="center">Dashboard</h2>

The UI uses Maud server-rendered HTML and one embedded CSS stylesheet - no JavaScript and no external resources. All views use the default tenant and UTC timestamps. The UI has no built-in authentication: protect it behind the same authenticated TLS reverse proxy as the MCP endpoint. Call detail and server pages may display caller contact details, downstream arguments, or URLs containing secrets.

| Route | Content |
| --- | --- |
| `/` | Last 24 hours by default (override with inclusive `from`/`to` epoch ms): total calls, USD cost, p95 latency, failures, timeouts, top five server/tool pairs |
| `/calls` | Retained calls newest first; filters `server`, `tool`, `trace`, `status`, `from`, `to`; `page`, `per_page` (default 50, max 200) |
| `/calls/{tool_call_id}` | Complete cost observation and local trace hierarchy, external-parent annotations, link to other calls in the same trace; unknown IDs return 404 |
| `/servers` | Persisted server configuration and default pricing references (not live connectivity) |
| `/cost` | Inclusive time-range breakdowns by server, tool, and caller |

Dashboard responses are not cached and carry a restrictive Content Security Policy. USD presentation uses integer rounding: four decimals below one dollar, two decimals with thousands separators otherwise. Latency uses milliseconds under 1000 and seconds with two decimals otherwise. Failure counts and rates include timeouts, also reported separately.

<h2 align="center">Operations</h2>

### Health, readiness, and metrics

All endpoints share the MCP listener and existing Host validation.

- `GET /healthz` returns 200 while the process serves requests. No storage or downstream calls are made.
- `GET /readyz` returns 200 with JSON when the gateway is initialized, accepting work, SQLite responds, and the downstream registry is loaded; otherwise 503 with a `failed_checks` array. Readiness is not a downstream connectivity probe.
- `GET /metrics` emits Prometheus text:
  - `mcp_lens_tool_calls_total{server,tool,status}`
  - `mcp_lens_cost_micro_cents_total{server,tool}`
  - `mcp_lens_request_duration_seconds{server,tool}`
  - `mcp_lens_inflight_requests`

Counters are in-process and reset on restart. Event-derived values may briefly lag a call response; this is not the billing ledger. Metric label pairs are capped and overflow is grouped under `_other`.

### Storage and retention

The embedded ordered SQLx migrations preserve legacy `request_spans`, create and seed `tenants` with `default`, add `cost_events` and correlated OTel `spans`, and create `pricing_models` and `server_config`. Migration failure stops startup. SQLite uses WAL, NORMAL synchronous mode, foreign keys on every connection, and a five-second busy timeout. The in-memory database uses a shared cache, is for testing only, and loses all data on restart. Keep file databases on a local writable filesystem; do not share WAL files over a network filesystem.

Cost inserts use transactions and retry `SQLITE_BUSY` / `SQLITE_LOCKED` three times after 10, 50, and 250 ms. The SQLite sink has a 30-second deadline instead of the transient sink's 100 ms. Responses do not wait for cost persistence; graceful shutdown drains pending costs and flushes spans before closing the pool. Abrupt failure, export queue saturation, or permanent storage errors can lose pending observations - there is no durable outbox or exactly-once delivery guarantee.

Retention runs hourly by default, deleting rows strictly older than the cutoff in transactions of at most 10,000 rows per table, logging each nonempty batch. It also prunes legacy HTTP request spans. Set days to `0` for unlimited retention. Deletion makes pages reusable but does not shrink the database file. Pricing and tenant rows are not pruned.

### Graceful shutdown

SIGTERM and SIGINT stop admission of new tool calls and stop the HTTP listener. In-flight calls may complete for the configured grace period; at expiry, outstanding calls are cancelled, log a WARN, and receive a shutdown JSON-RPC error. Normal drain exits with code 0; forced cancellation exits non-zero. Pending cost work and the OTLP exporter are drained on exit.

### JSON logging

`MCP_LENS_LOG_FORMAT=json` emits structured logs; trace_id, span_id, and tool_call_id are included in the active tracing span fields, including cost processing and forced cancellation. Startup and unrelated logs do not carry tool-call trace context.

<h2 align="center">Docker</h2>

```sh
docker build -t mcp-lens .
docker run --rm -p 127.0.0.1:8080:8080 \
  -e MCP_LENS_DOWNSTREAM_HTTP=http://mcp-server:9000/mcp \
  -e OTEL_EXPORTER_OTLP_ENDPOINT=http://otel-collector:4318 \
  -v mcp-lens-data:/data \
  mcp-lens
```

The distroless image runs as non-root, defaults to port 8080, and uses the binary's `healthcheck` command to probe its configured port at `/healthz`. Attach the container to the network containing the MCP and OTLP services. Stdio deployments must bundle their downstream executable separately - the distroless image has no shell or Python interpreter.

<h2 align="center">Security</h2>

This single-binary gateway has no built-in authentication or TLS. Deploy behind a reverse proxy that terminates TLS and authenticates clients, including the metrics and dashboard endpoints. Only trusted proxies should reach the gateway.

- The proxy must forward an allowed loopback `Host` header matching the configured port, or a name explicitly listed in `listener.allowed_hosts` (case-insensitive; a name without a port accepts any port, with-port entries match exactly). This is not authentication.
- Inbound caller identity is asserted metadata; strip untrusted identity headers at the proxy and supply verified values where applicable.
- Do not expose raw logs containing caller details.
- Protect the database and logs: events may contain caller email and role, and stored downstream URLs and arguments may contain secrets.

<h2 align="center">Known limitations</h2>

- Internal LLM usage remains invisible at the MCP boundary; accurate costs require downstream annotations.
- Trace context is extracted and injected per `tools/call`. A parent on `initialize` is not inherited by later calls; the agent must send `traceparent` on each tool call. Outbound HTTP propagation does not observe internal tool network calls.
- The `tenants` schema and default row exist, but all gateway events use `default`. Authorization, tenant-scoped trace access, and multi-tenant isolation are not implemented.
- External parent spans are not persisted unless observed by this gateway; trace hierarchy includes locally observed spans.
- The broker supports the initialize/session MCP lifecycle through 2025-11-25. Newer stateless discovery/subscription lifecycle and byte-for-byte unknown extension forwarding are not implemented.
- The dashboard displays persisted observations, which may lag an in-flight tool call or pending span export.
- Multi-server routing, authentication, and multi-tenancy are not implemented. Readiness checks the loaded registry, not live downstream availability.

<h2 align="center">Development</h2>

```sh
cargo fmt --all -- --check
cargo build --workspace --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo audit
```

See [`CONTRIBUTING.md`](CONTRIBUTING.md) for local setup and review conventions, [`VERSIONING.md`](VERSIONING.md) for the release policy, and [`CHANGELOG.md`](CHANGELOG.md) for history.

<h2 align="center">License</h2>

Licensed under Apache-2.0; see [LICENSE](LICENSE).

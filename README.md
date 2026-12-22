<div align="center">

# mcp-lens

**Self-hosted observability and cost attribution gateway for the Model Context Protocol.**

A single Rust binary that sits between MCP agents and downstream MCP servers, records completed tool calls as correlated OpenTelemetry spans (subject to sampling) and integer micro-cent cost events in SQLite, and serves a server-rendered dashboard on the same HTTP listener.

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

- **Brokers session-based MCP traffic.** Inbound Streamable HTTP (`/mcp/{server_name}`) is forwarded to the selected downstream MCP server over stdio or Streamable HTTP. The bare base path is a compatibility alias for a single enabled server. Initialization and capability negotiation are proxied, and downstream JSON-RPC errors are returned unchanged.
- **Traces tool calls.** One OpenTelemetry span per `tools/call` with `mcp.method.name`, `mcp.session.id`, `mcp.protocol.version`, `mcp.tool.name`, `mcp.tool.call.id`, and `server.name`, exported over OTLP and persisted to SQLite when sampled.
- **Attributes tool costs.** `Token`, `Fixed`, and `Duration` pricing models in integer micro-cents, with downstream `_meta.cost` annotations taking precedence.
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
Select configured server from /mcp/{server_name}
  |  independent session manager for each enabled server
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

### Run from source

Requirements: Rust 1.100.1 (pinned in `rust-toolchain.toml`) and Python 3 for the example stdio fixture. From a source checkout:

```sh
git clone https://github.com/ReyanshDixit/mcp-lens.git
cd mcp-lens
```

```sh
cp mcp-lens.example.toml mcp-lens.toml
cargo run --locked -p mcp-lens-gateway -- --config mcp-lens.toml
```

| Endpoint | URL |
| --- | --- |
| Dashboard | `http://127.0.0.1:8080/` |
| MCP compatibility endpoint | `http://127.0.0.1:8080/mcp` (one enabled server only) |
| Named MCP endpoint | `http://127.0.0.1:8080/mcp/local-tools` |
| Liveness | `http://127.0.0.1:8080/healthz` |
| Readiness | `http://127.0.0.1:8080/readyz` |
| Metrics | `http://127.0.0.1:8080/metrics` |

The gateway binds to loopback by default. The example enables the local stdio fixture, registers a disabled HTTP server, and does not require a live OTLP collector to serve the dashboard. Do not expose it through a reverse proxy without authentication and appropriate origin controls.

### Try a tool call

With the example gateway running, use an MCP client pointed at `http://127.0.0.1:8080/mcp/local-tools`. For a minimal shell smoke test, the following commands initialize a session and send a fixture tool call. The fixture is for evaluation only; replace it with an actual MCP server for deployment.

```sh
url=http://127.0.0.1:8080/mcp/local-tools
headers=$(mktemp)
curl -fsS -D "$headers" "$url" \
  -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' \
  -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"local-smoke","version":"1"}}}'
session=$(awk 'tolower($1)=="mcp-session-id:" {gsub(/\r/,"",$2); print $2}' "$headers")
rm -f "$headers"
test -n "$session" || exit 1
curl -fsS "$url" \
  -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' \
  -H "Mcp-Session-Id: $session" -H 'MCP-Protocol-Version: 2025-11-25' \
  -d '{"jsonrpc":"2.0","method":"notifications/initialized"}'
curl -fsS "$url" \
  -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' \
  -H "Mcp-Session-Id: $session" -H 'MCP-Protocol-Version: 2025-11-25' \
  -d '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"echo","arguments":{}}}'
```

The fixture returns text `echo`; the default fixed pricing model records $0.0010 for the completed call. Reload `/calls` after the asynchronous observation is persisted. Keep the same session ID and negotiated protocol version on subsequent requests to the same server path.

### Install a release binary

Once the verified release assets are published on [GitHub Releases](https://github.com/ReyanshDixit/mcp-lens/releases), download the binary for your platform and the accompanying `SHA256SUMS` from the same release. The asset names are:

| Platform | Asset |
| --- | --- |
| Linux x86-64 (GNU) | `mcp-lens-x86_64-unknown-linux-gnu` |
| Linux AArch64 (GNU) | `mcp-lens-aarch64-unknown-linux-gnu` |
| macOS Intel | `mcp-lens-x86_64-apple-darwin` |
| macOS Apple Silicon | `mcp-lens-aarch64-apple-darwin` |

Verify the chosen asset against its exact entry in SHA256SUMS before executing it, then make it executable (`chmod +x`). If all four files are downloaded, run `sha256sum --check SHA256SUMS` on Linux or `shasum -a 256 -c SHA256SUMS` on macOS. Keep the original filenames until verification succeeds. Rename the selected binary to `mcp-lens-gateway` if desired.

Create a configuration file referencing your real downstream MCP server rather than the source-tree Python fixture. Run `./mcp-lens-gateway --config mcp-lens.toml`. A Rust toolchain is not needed to run a compatible prebuilt binary. Until the release pipeline has been verified and the assets published, use the source build above.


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

The standard OTLP exporter environment, including `OTEL_EXPORTER_OTLP_HEADERS`, remains supported. When both are set, `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` wins over the generic `OTEL_EXPORTER_OTLP_ENDPOINT`; the generic base must not contain a query or fragment and receives the `/v1/traces` suffix. The primary MCP_LENS_HOST, MCP_LENS_DB_PATH and MCP_LENS_SERVICE_NAME variables take precedence over their legacy or OTEL aliases. Effective configuration is logged at `INFO` with URL origins only, child command presence and argument count (not values), and no exporter headers. Malformed TOML diagnostics report an input location rather than echoing source containing credentials. Runtime downstream error text and dashboard server configuration can still contain sensitive data; protect access.

**Servers.** Each `[[servers]]` entry has a unique `name` slug (1-64 ASCII letters, digits, hyphens or underscores; cannot start with a hyphen), `transport` (`stdio` or `http`), and optional `enabled` (default `true`). Stdio requires `command` and accepts an optional `args` array. HTTP requires an absolute HTTP(S) `url`. Enable one or more TOML servers; startup requires at least one. Historical database registry rows are displayed but do not select active downstreams.

**Environment-only deployments.** Set exactly one of `MCP_LENS_DOWNSTREAM_HTTP` or `MCP_LENS_DOWNSTREAM_COMMAND`; the latter accepts `MCP_LENS_DOWNSTREAM_ARGS` as a JSON array. `MCP_LENS_SERVER_NAME` defaults to `downstream` and follows the same slug constraint. These legacy variables select one active downstream instead of the TOML selection. Combining a legacy transport override with more than one TOML server entry is an error, even if other entries are disabled; multi-server deployments use TOML. When a legacy override selects a different name from the one TOML entry, that entry is registered as disabled and only the legacy server is routable. A name-only override (without either transport override) is also materialized and slug-validated when exactly one TOML server is enabled; it renames that routed server. With multiple or zero enabled TOML servers, a nonempty name-only override has no routing effect and is not slug-validated. An empty or whitespace-only override is rejected, and zero enabled servers still fails startup.

### Multi-server routing
The MCP listener base path is `listener.mcp_path` (default `/mcp`). For servers named `fs` and `db`, clients connect to `/mcp/fs` or `/mcp/db`. Server names are validated path-safe slugs; URL encoding is not a workaround for invalid names. One independent rmcp service and session manager per server isolates sessions and request IDs; a client token issued on one server is not valid on another. With exactly one enabled server, `/mcp` and its named endpoint share that service and session manager. When multiple servers are enabled, the bare base path returns 404 JSON (`multiple_servers`); if none are configured the router returns 404 (`not_configured`), although gateway startup rejects this configuration. Unknown names return 404 with `server_name` and the configured names; disabled servers return 404. Known unavailable servers return 503. These route rejections create no MCP sessions, request spans or cost events.

Path routing retains standard client URLs and protocol semantics without adding custom routing headers or rewriting tool names. `tools/list` returns only the selected server's tools. `tools/call` uses that server's pricing and metrics labels, and spans carry `server.name`. There is no aggregated tool discovery or tool-name namespace.

Enabled downstreams are checked concurrently on startup by a bounded MCP initialize handshake (at most the configured downstream timeout or two seconds). Whether the handshake succeeds, fails, or times out, the gateway explicitly attempts to close the owned probe transport with a separate cleanup bound of 100 ms. Requests to a server last known down use the same bound plus cleanup. Failed probes log WARN and only mark the affected server unavailable. Real client connections remain lazy and isolated per session, with their own capability negotiation. If a recheck of a server last known down still fails, the gateway returns 503. Readiness is the last probe state, not a continuous connectivity monitor. Failure of an already-established session retains its normal MCP JSON-RPC error and cost attribution rather than rewriting the response.

**Pricing.** Each `[[pricing]]` entry identifies a `server` and optionally a `tool` (omitted means the server-wide default). A `fixed` model uses `cost_micro_cents`, a `duration` model uses `rate_per_second_micro_cents`, and a `token` model requires both `prompt_rate_per_million_micro_cents` and `completion_rate_per_million_micro_cents`. All are nonnegative integers. TOML upserts run before loading the pricing cache; restart to apply changes.

When no pricing model is configured for an enabled downstream, startup logs a warning that unattributed costs will be recorded as zero. The legacy `seed-pricing` command remains available but is deprecated; use TOML for startup pricing configuration.

TOML configuration is **additive, not subtractive**: registry and pricing rows absent from the file remain in SQLite. Removing an entry from TOML does not remove its pricing; manage that explicitly in SQLite while the gateway is stopped.

<h2 align="center">Upgrading to v1.0.0</h2>

The release tightens downstream name validation for safe path-based routing. The corresponding CHANGELOG migration entry is:

> Breaking configuration validation: downstream server names must be 1-64 ASCII letters, digits, hyphens or underscores, without a leading hyphen. Rename invalid `[[servers]].name` values (or `MCP_LENS_SERVER_NAME`), update corresponding `[[pricing]].server` entries and client endpoint paths. Historical database rows are preserved; no automatic data rename is performed.

Before starting the upgraded gateway:

1. Rename each invalid `[[servers]].name` (including names containing `/`, spaces, `.`, or any other disallowed character) to a unique slug of 1-64 ASCII letters, digits, hyphens or underscores, without a leading hyphen.
2. Update every `[[pricing]].server` reference to the old name.
3. Update `MCP_LENS_SERVER_NAME` if set.
4. Update client endpoint paths from `/mcp/{old_name}` to `/mcp/{new_name}` (or use the configured MCP base path).

Historical SQLite rows with non-slug names remain readable and displayed on the `/servers` dashboard page. No automatic data rename is performed. Startup fails fast if an invalid slug remains in the active configuration, with an error such as `servers.name = "bad/name": expected a slug of 1 to 64 ASCII alphanumeric, hyphen or underscore characters, not beginning with a hyphen`. Registry and pricing configuration is additive; historical rows are not automatically deleted.

<h2 align="center">Cost attribution</h2>

Every completed `tools/call` produces a `CostEvent` - including successful calls, JSON-RPC errors, and gateway timeouts - carrying the invocation UUID, server, tool, caller identity, pricing model and source, non-negative cost, completion timestamp (UTC epoch milliseconds), latency, status, and `tenant_id` (always `default`; not an isolation mechanism).

### Units and pricing models

All costs are signed 64-bit integers in micro-cents, non-negative: `1 USD = 100 cents = 100,000,000 (10^8) micro-cents`. Currency support is USD only.

| Model | Example configuration | Calculation |
| --- | --- | --- |
| Token | `$3/M` prompt and `$15/M` completion: `300,000,000` and `1,500,000,000` micro-cents per million tokens | 1,000 prompt + 500 completion tokens = `300,000 + 750,000 = 1,050,000` micro-cents (`$0.0105`) |
| Fixed | `$0.001` per call: `100,000` micro-cents | Each call costs `100,000` micro-cents regardless of elapsed time |
| Duration | `$0.05` per second: `5,000,000` micro-cents per second | A 1,500 ms span costs `7,500,000` micro-cents (`$0.075`) |

Rates are per million tokens so fractional per-token prices remain representable. Token buckets round separately (round-half-up) and are added with checked arithmetic. Duration uses the elapsed span time truncated to whole milliseconds and rounds `duration_ms * rate / 1000` half-up. Arithmetic uses checked `i128` intermediates and rejects results that cannot fit in `i64`.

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
- `GET /readyz` returns 200 with JSON when the gateway is initialized, accepting work, SQLite returns the seeded default tenant in a bounded 250 ms storage-only query, and at least one downstream is enabled; otherwise 503. The `servers` array lists each configured server with its name, enabled flag and last-probe status (`up`, `down`, `disabled`). Unavailable enabled servers appear in `failed_checks` as `downstream:<name>` without forcing the whole gateway unready under the enabled-server rule.
- `GET /metrics` emits Prometheus text with `Cache-Control: no-store`:
  - `mcp_lens_tool_calls_total{server,tool,status}`
  - `mcp_lens_cost_micro_cents_total{server,tool}`
  - `mcp_lens_request_duration_seconds{server,tool}`
  - `mcp_lens_inflight_requests` (aggregate across all servers, no new labels)

Counters are in-process and reset on restart. Event-derived values may briefly lag a call response; this is not the billing ledger. Metric label pairs are capped and overflow is grouped under `_other`.

### Storage and retention

The embedded ordered SQLx migrations preserve legacy `request_spans`, create and seed `tenants` with `default`, add `cost_events` and correlated OTel `spans`, and create `pricing_models` and `server_config`. Migration failure stops startup. Gateway startup database open/migration and registry/cache initialization each have a 30-second application-level deadline. SQLite uses WAL, NORMAL synchronous mode, foreign keys on every connection, and a five-second busy timeout. The in-memory database uses a shared cache, is for testing only, and loses all data on restart. Keep file databases on a local writable filesystem; do not share WAL files over a network filesystem.

Back up the database with SQLite's online backup facility or stop the gateway cleanly before copying a database file. Do not copy only the main database file while a WAL writer is active. Test restoration and restrict file permissions to the gateway operator.

Dashboard response preparation is bounded by 10 seconds (HTTP 503 on timeout), legacy HTTP request span writes by 5 seconds, and the SQLite span exporter by 10 seconds per batch. Cost inserts use transactions and retry `SQLITE_BUSY` / `SQLITE_LOCKED` three times after 10, 50, and 250 ms. The SQLite sink has a 30-second deadline instead of the transient sink's 100 ms. Responses do not wait for cost persistence; graceful shutdown drains pending costs and flushes spans before closing the pool. Abrupt failure, export queue saturation, or permanent storage errors can lose pending observations - there is no durable outbox or exactly-once delivery guarantee.

Retention runs hourly by default with a 30-second pass deadline, deleting rows strictly older than the cutoff in transactions of at most 10,000 rows per table, logging each nonempty batch. A timed-out pass can resume at the next interval; previously committed batches remain deleted. It also prunes legacy HTTP request spans. Set days to `0` for unlimited retention. Deletion makes pages reusable but does not shrink the database file. Pricing and tenant rows are not pruned.

### Graceful shutdown

SIGTERM and SIGINT stop admission of new tool calls and stop the HTTP listener. In-flight tool calls across all servers share one grace period; at expiry, outstanding calls are cancelled, log a WARN, and receive a shutdown JSON-RPC error. All session managers are cancelled and downstream transports are closed concurrently, not with a separate grace period per server. Normal drain exits with code 0; forced cancellation or transport cleanup exceeding the shared bound exits non-zero. The existing fixed, bounded cancellation-response cleanup and final pending cost/OTLP flush remain (final persistence is not a per-server grace period). Retention shutdown waits at most 5 seconds, cost drain 35 seconds, SDK shutdown defaults to 5 seconds per span processor, and SQLite pool close 10 seconds. Failed drain or cleanup produces a nonzero exit. These are application-level async bounds, not a guarantee that a kernel-blocked disk syscall or runtime thread can be forcibly interrupted.

### JSON logging

`MCP_LENS_LOG_FORMAT=json` emits structured logs; server_name, trace_id, span_id, and tool_call_id are included in the active tracing span fields, including cost processing and forced cancellation. The HTTP request-completion INFO event for every accepted routed MCP request carries the routed server_name in its mcp_route span; rejected paths do not emit that event. Startup logs enumerate enabled servers and whether the bare MCP endpoint is enabled. Unrelated logs do not carry tool-call trace context.

<h2 align="center">Docker</h2>

```sh
docker build -t mcp-lens .
docker run --rm -p 127.0.0.1:8080:8080 \
  -e MCP_LENS_DOWNSTREAM_HTTP=http://mcp-server:9000/mcp \
  -e OTEL_EXPORTER_OTLP_ENDPOINT=http://otel-collector:4318 \
  -v mcp-lens-data:/data \
  mcp-lens
```

The Dockerfile builds the locked gateway release binary and copies it into a distroless Debian 12 image running as non-root (UID/GID 65532), with `/data` as its working directory and persistent database location. The image defaults to port 8080 and listens on all interfaces; `MCP_LENS_PORT` is also a build argument for the exposed port. Its healthcheck runs the binary's `healthcheck` command against the running listener at `/healthz`. Use `docker exec <running-container> /usr/local/bin/mcp-lens-gateway healthcheck` to check a running container. Attach the container to the network containing the MCP and OTLP services (add `--network <network-name>` to the example). The current release workflow publishes native binary artifacts, not registry images; build this image locally. Stdio deployments must bundle their downstream executable separately - the distroless image has no shell or Python interpreter.

<h2 align="center">Security</h2>

This single-binary gateway has no built-in authentication or TLS. Deploy behind a reverse proxy that terminates TLS and authenticates clients, including the metrics and dashboard endpoints. Only trusted proxies should reach the gateway.

- The proxy must forward an allowed loopback `Host` header matching the configured port, or a name explicitly listed in `listener.allowed_hosts` (case-insensitive; a name without a port accepts any port, with-port entries match exactly). This is not authentication.
- Inbound caller identity is asserted metadata. If trusted caller attribution is required, authenticate at the proxy and validate or replace both the JSON-RPC `params._meta.identity` object and the `X-Caller-*` headers. Removing only untrusted headers is insufficient because the identity object takes precedence. Do not use this metadata for authorization.
- Do not expose raw logs containing caller details.
- Protect the database and logs: events may contain caller email and role, and stored downstream URLs and arguments may contain secrets. Allow only operator-trusted downstream executables and URLs; a local stdio command executes with the gateway user's privileges. Set request-size, concurrency and rate limits at the authenticated ingress.

<h2 align="center">Known limitations</h2>

- Internal LLM usage remains invisible at the MCP boundary; accurate costs require downstream annotations. Token pricing without token counts yields zero-cost events with a warning; Fixed and Duration prices are approximations. USD is the only supported currency.
- Trace context is extracted and injected per `tools/call`. A parent on `initialize` is not inherited by later calls; the agent must send `traceparent` on each tool call. HTTP W3C headers are manually injected on downstream requests, not propagated into arbitrary internal tool network calls. Sampling below 1.0 can omit local spans even when cost events are retained.
- The `tenants` schema and default row exist, but all gateway events use `default`. Authorization, tenant-scoped trace access, and multi-tenant isolation are not implemented.
- External parent spans are not persisted unless observed by this gateway; trace hierarchy includes locally observed spans.
- The broker supports the initialize/session MCP lifecycle through 2025-11-25. Newer stateless discovery/subscription lifecycle and byte-for-byte unknown extension forwarding are not implemented.
- The dashboard displays persisted observations, which may lag an in-flight tool call or pending span export.
- Multi-server routing is single-process, not multi-tenant routing. There is no built-in authentication or TLS, global tool discovery, or continuous downstream health monitoring. Deploy behind an authenticated TLS reverse proxy.
- The ready endpoint reports last initialization probe status; an established session can subsequently fail independently. Cleanup is bounded, but arbitrary external task cancellation can bypass an explicit probe close. The shutdown grace covers the shared drain, not a strict whole-process deadline including response cleanup and final telemetry flush.
- Server names must be path-safe slugs; historical non-slug database records are readable but are not automatically renamed. See the upgrade instructions above.
- Cost/trace persistence is asynchronous and best-effort on permanent sink/export errors or abrupt process termination; there is no durable outbox or exactly-once guarantee. Pricing and registry updates are additive, not subtractive. Caller identity and downstream pricing annotations are not independently verified. An independently cancelled request may end its span without submitting a cost event.
- Cost events store non-negative signed 64-bit amounts. Very large individual prices can sum beyond SQLite's signed 64-bit aggregate range, causing summary queries to fail instead of returning a total; the legacy HTTP-cost aggregate can also fail. Readiness uses a storage-only probe and is independent of aggregate sums. Use realistic rates and trusted annotations. Exact aggregate totals beyond the signed 64-bit storage/API representation require a wider accounting design before release.

<h2 align="center">Development</h2>

```sh
cargo fmt --all -- --check
cargo build --workspace --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo audit
```

CI runs formatting, locked builds/tests, strict Clippy and dependency audits; Dependabot checks Cargo updates weekly. Native release builds target Linux and macOS on x86-64 and AArch64, with SHA256SUMS published alongside the binaries. See the security entries in the changelog for the SQLite and chrono dependency advisory resolutions. The final tag is created manually only after release-candidate workflow verification. Candidate tag support and Docker publication still need to be added and verified and are release blockers; see VERSIONING.md. See [`CONTRIBUTING.md`](CONTRIBUTING.md) for local setup and review conventions, [`VERSIONING.md`](VERSIONING.md) for the release policy, and [`CHANGELOG.md`](CHANGELOG.md) for history.

<h2 align="center">License</h2>

Licensed under Apache-2.0; see [LICENSE](LICENSE).

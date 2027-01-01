<div align="center">

<img src="docs/banner.svg" alt="mcp-lens animated banner: MCP requests flow through the gateway to downstream servers, with correlated traces, cost events, and SQLite storage" width="100%" />

# mcp-lens

**Self-hosted observability and cost attribution for the Model Context Protocol.**

Route MCP traffic through a single-binary Rust gateway. See which tools ran, what failed, how long each call took, and what it cost — with correlated OpenTelemetry traces and local SQLite storage.

[![CI](https://github.com/ReyanshDixit/mcp-lens/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/ReyanshDixit/mcp-lens/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/License-Apache%202.0-blue.svg?style=flat-square&logo=apache&logoColor=white)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.100.1-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![MCP](https://img.shields.io/badge/MCP-Streamable%20HTTP-6E56CF?style=flat-square)](https://modelcontextprotocol.io/)
[![OpenTelemetry](https://img.shields.io/badge/OpenTelemetry-OTLP-425CC7?style=flat-square&logo=opentelemetry&logoColor=white)](https://opentelemetry.io/)
[![Prometheus](https://img.shields.io/badge/Prometheus-metrics-E6522C?style=flat-square&logo=prometheus&logoColor=white)](https://prometheus.io/)
[![SQLite](https://img.shields.io/badge/SQLite-3-003B57?style=flat-square&logo=sqlite&logoColor=white)](https://www.sqlite.org/)
[![Docker](https://img.shields.io/badge/Docker-minimal%20nonroot-2496ED?style=flat-square&logo=docker&logoColor=white)](Dockerfile)

<p>
  <a href="#overview">Overview</a> ·
  <a href="#dashboard">Dashboard</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="#quick-start">Quick Start</a> ·
  <a href="#configuration">Configuration</a> ·
  <a href="#observability">Observability</a> ·
  <a href="#security">Security</a> ·
  <a href="#docs">Docs</a>
</p>

</div>

---

<h2 align="center">Overview</h2>

An AI agent can call dozens of tools through the Model Context Protocol (MCP). When a request is slow, fails, or consumes more resources than expected, application logs alone may not reveal which tool caused the problem, which downstream server handled it, or how much the call cost.

mcp-lens sits between an MCP client and its tool servers. It forwards Streamable HTTP sessions to configured stdio or HTTP downstreams, creates per-call OpenTelemetry spans and schedules cost attribution. Invocation IDs link a call’s cost and trace; an optional task ID can group calls across servers and sessions. The dashboard reads retained observations from a local SQLite database; Prometheus metrics share the same listener. No hosted control plane is required.

**Built for**

- AI engineers debugging tool calls, timeouts and agent-to-server interactions.
- MCP platform teams operating several tool servers and tracking their usage.
- SRE and FinOps teams investigating latency, errors and observed costs by server, tool, caller or task.

Use mcp-lens to observe the MCP boundary alongside your existing application and LLM-provider instrumentation. It does not inspect hidden LLM requests inside a tool, authenticate callers, or provide a billing-grade ledger. See [Security](#security) and [Known limitations](#known-limitations) before connecting production traffic.

> **Release status:** v1.0.0 is being prepared. The source build is available; published native binaries, checksums and multi-platform image verification remain release gates. Start with the [local Quick start](#quick-start).

<h2 align="center">Why mcp-lens?</h2>

| Problem | What mcp-lens provides |
| --- | --- |
| Which tool ran, and why did it fail? | A per-call OpenTelemetry span with MCP method, session, protocol version, tool, server and invocation UUID. W3C trace context connects sampled spans to upstream traces. |
| How much did a tool call cost? | Explicit downstream USD cost or token annotations; configurable Fixed, Duration and Token pricing. Hidden internal LLM calls are not automatically measured. |
| Which caller or task generated the usage? | Correlated cost events with asserted caller metadata and optional task IDs. Explore usage by server, tool, caller or task; identity must be verified at ingress. |
| How do multiple MCP servers stay separate? | Named routes, isolated sessions, bounded initialization probes and per-server metrics. Invalid or unavailable routes fail before session creation. |
| What is happening under load? | Tool-call admission limits, latency histograms, failure and timeout counts, readiness, retention and graceful shutdown. HTTP connection/session limits belong at ingress. |

<h2 align="center">Dashboard</h2>

<p align="center">
  <a href="docs/demo/mcp-lens-demo.mp4?raw=true">
    <img src="docs/demo/mcp-lens-demo-poster.jpg" alt="Watch the mcp-lens product walkthrough" width="88%" />
  </a>
</p>

[Watch the product walkthrough (MP4, 29 seconds)](docs/demo/mcp-lens-demo.mp4?raw=true). The video uses the redesigned dashboard with deterministic synthetic fixture data.

Inspect traffic without leaving the gateway: the summary surfaces usage and latency, the calls table leads into individual trace details, and the cost page breaks down observed spending, and the servers page lists stored downstream configuration. These are real screenshots of the running gateway with deterministic synthetic data, not mockups. See [capture and reproduction notes](docs/screenshots/README.md).

<p align="center">
  <img src="docs/screenshots/after-summary.png" alt="Summary dashboard showing total calls, cost, p95 latency, failures, timeouts, and usage charts from the synthetic fixture" width="48%" />
  <img src="docs/screenshots/after-calls.png" alt="Calls dashboard listing retained tool observations with server, tool, status, latency and cost filters" width="48%" />
</p>
<p align="center">
  <img src="docs/screenshots/after-call-detail.png" alt="Call detail page showing identity, pricing, latency, trace ID and span ID for one observed tool call" width="48%" />
  <img src="docs/screenshots/after-cost.png" alt="Cost breakdown dashboard grouping observed USD cost by server for the selected time range" width="48%" />
</p>
<p align="center">
  <img src="docs/screenshots/after-servers.png" alt="Servers dashboard listing stored downstream configuration, transport, enabled state and default pricing references" width="72%" />
</p>

The dashboard is server-rendered HTML with no JavaScript or external runtime assets. Pages use UTC timestamps. They are operator views, not public JSON APIs.

<h2 align="center">Architecture</h2>

```mermaid
flowchart TB
  Client["MCP client / agent"]
  Proxy["Authenticated TLS reverse proxy<br/>operator-managed in production"]
  Listener["Axum listener + Host validation"]
  Ops["/healthz /readyz /metrics"]
  UI["Dashboard: / /calls /servers /cost"]
  Route{"MCP path routing by server slug"}
  Broker["rmcp StreamableHttpService<br/>independent session manager per server"]
  Stdio["stdio child process"]
  HttpDown["Streamable HTTP downstream"]
  Span["OpenTelemetry tool span"]
  Cost["Async pricing + CostEvent"]
  OTLP["OTLP collector<br/>sampled HTTP/protobuf"]
  DB[("SQLite<br/>spans, cost_events, registry, pricing")]

  Client -->|Streamable HTTP| Proxy --> Listener
  Listener --> Ops
  Listener --> UI
  Listener --> Route
  Route -->|unknown / disabled| Reject404["HTTP 404"]
  Route -->|unavailable| Reject503["HTTP 503"]
  Route --> Broker
  Broker --> Stdio
  Broker --> HttpDown
  Broker --> Span
  Broker --> Cost
  Span --> OTLP
  Span --> DB
  Cost --> DB
  Cost --> Metrics["Prometheus counters"]
  UI --> DB
```

The [technical reference](docs/reference.md#request-lifecycle) includes a text request-lifecycle diagram.

Tool spans include `mcp.method.name`, `mcp.session.id`, `mcp.protocol.version`, `mcp.tool.name`, `server.name` and `mcp.tool.call.id`. A valid optional task ID is stored as `mcp.task.id`. The invocation UUID is stored as `CostEvent.tool_call_id` and `mcp.tool.call.id`. The cost event carries the trace and span IDs from the same invocation. Pricing lookup and cost persistence are asynchronous; best-effort legacy HTTP request-span persistence is separate and has a bounded wait.

| Crate | Responsibility |
| --- | --- |
| `mcp-lens-core` | MCP protocol and transports, trace propagation, pricing arithmetic, cost events, operational state and storage traits |
| `mcp-lens-gateway` | Axum listener, config validation, per-server routing, probes, service wiring and process lifecycle |
| `mcp-lens-storage-sqlite` | Embedded migrations, transactions, pricing cache, retention and aggregation |
| `mcp-lens-ui` | Server-rendered Maud dashboard, filtering, formatting and trace hierarchy |

Workspace dependencies verified from `Cargo.toml` include Axum 0.8, rmcp 3.16, SQLx 0.9.1 with SQLite, OpenTelemetry 0.33 with OTLP HTTP/protobuf, Tokio, Maud, and tracing-subscriber. The workspace package version is `1.0.0`, edition 2024, MSRV 1.100, license Apache-2.0.

See the [repository structure](docs/reference.md#repository-structure) for crate boundaries.

<h2 align="center">Quick start</h2>

Start with the bundled local stdio fixture. You can initialize an MCP session, make a tool call and inspect its trace and cost without an external MCP service or provider credentials.

### 1. Clone and run

Install Rust with rustup (the checkout pins Rust 1.100.1, rustfmt and Clippy) and Python 3 for the included fixture. Run the following from a terminal:

```sh
git clone https://github.com/ReyanshDixit/mcp-lens.git
cd mcp-lens
cp mcp-lens.example.toml mcp-lens.toml
cargo run --locked -p mcp-lens-gateway -- --config mcp-lens.toml
```

The example enables `local-tools` and registers `remote-tools` as disabled. The gateway creates its SQLite database automatically in the checkout. An OTLP collector is optional for the local dashboard; if no collector is running, export failures may appear in logs. Leave the gateway running for the next steps; replace the test fixture before using production traffic.

### 2. Verify health and open the dashboard

In a second terminal:

```sh
curl -fsS -o /dev/null -w 'health: %{http_code}\n' http://127.0.0.1:8080/healthz
curl -fsS http://127.0.0.1:8080/readyz
curl -fsS -o /dev/null -w 'dashboard: %{http_code}\n' http://127.0.0.1:8080/
```

Expected health/dashboard status: `200`. Open [http://127.0.0.1:8080/](http://127.0.0.1:8080/) in your browser. A new database shows an empty state. With the stock example configuration, readiness returns JSON equivalent to:

```json
{
  "failed_checks": [],
  "servers": [
    {"enabled": true, "name": "local-tools", "status": "up"},
    {"enabled": false, "name": "remote-tools", "status": "disabled"}
  ],
  "status": "ready"
}
```

An enabled server may report `down` while the gateway itself is ready; inspect the individual server status, not only the HTTP code.

### 3. Make a tool call

Configure the client to use Streamable HTTP and the selected server's URL, for example `http://127.0.0.1:8080/mcp/local-tools`. For other configured names, substitute the slug in `http://127.0.0.1:8080/mcp/{server_name}`. A single enabled server also accepts the bare `/mcp` path. The client must initialize the session, retain its session ID and use the negotiated protocol version. For a real downstream, call `tools/list` to discover that server's tools.

The following shell example targets the stock stdio fixture and demonstrates one complete session and a tool call (the fixture echoes the tool name). Run it with the fixture gateway already running; it is not a generic discovery script for a real server:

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

The JSON-RPC response, potentially framed as server-sent events, contains:

```json
{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"echo"}]}}
```

Reload [http://127.0.0.1:8080/calls](http://127.0.0.1:8080/calls) after asynchronous persistence. The fixture's default fixed model records 100,000 micro-cents, displayed as $0.0010, for this successful call.

### 4. Connect a real downstream server

Stop the fixture gateway with Ctrl-C before changing the configuration.

Open `mcp-lens.toml` in your editor. Replace the fixture command/arguments with a trusted real stdio MCP executable, or replace the file with this minimal HTTP configuration if the MCP endpoint is reachable at `http://127.0.0.1:9000/mcp`. Use a fresh database path to keep fixture data and stored prices out of the real deployment. Adjust the downstream URL and example pricing before starting.

```toml
[listener]
host = "127.0.0.1"
port = 8080

[storage]
db_path = "./mcp-lens-real.db"

[[servers]]
name = "local-tools"
transport = "http"
url = "http://127.0.0.1:9000/mcp"
enabled = true

[[pricing]]
server = "local-tools"
model = "fixed"
cost_micro_cents = 100000
```

The example pricing is $0.001 per call, not a universal rate. Configure a suitable model or supply a downstream cost annotation. An unannotated call without a configured price records zero with a warning; a zero is not proof the tool was free. For multiple servers, see [Configuration](#configuration).

### 5. Run the configured gateway

Start again with the `cargo run` command in step 1. For long-running source-built deployments, use the release binary under a process supervisor:

```sh
cargo build --release --locked -p mcp-lens-gateway
./target/release/mcp-lens-gateway --config mcp-lens.toml
```

Keep a single process on the selected port, ensure the database directory is writable, and restart after configuration changes. Relative command and database paths are resolved from the process working directory. Use the [production checklist](#production-deployment-checklist) and [Security](#security) before exposing the listener to other clients.

See [CLI flags, Docker and release binary installation](docs/reference.md#installation-reference). For a verified release, use the [release runbook](docs/release-runbook.md).

<h2 align="center">Configuration</h2>

### File selection and value precedence

Configuration is strict TOML. The first available file is selected in this order: explicit `--config <path>`, `MCP_LENS_CONFIG`, then `./mcp-lens.toml` if it exists. An explicitly specified missing/unreadable file is an error; when no implicit file exists, compiled defaults and environment overrides are used. A valid configuration still needs at least one enabled server. Unknown sections and keys, invalid types or ranges, and invalid transport/pricing combinations fail startup. TOML must parse even when an environment variable would override the value.

**Value precedence:** environment variable > TOML > compiled default. Primary environment names win over their listed legacy aliases. Environment variables must be UTF-8; the legacy stdio arguments value is a JSON array of strings. The gateway validates the effective configuration before listening. Internal `file` and `legacy_server` fields are not user-configurable TOML keys.

### Complete configuration reference

Use the exact key names below. Rates and limits are integers unless otherwise specified. An omitted optional key means no value, not an empty string.

<details>
<summary>Listener, storage, observability, shutdown, timeout and limit keys</summary>

| TOML key | Environment override (first wins) | Compiled default | Validation / meaning |
| --- | --- | --- | --- |
| `listener.host` | `MCP_LENS_HOST`, `MCP_LENS_BIND_ADDR` (legacy) | `"127.0.0.1"` | Only IPv4 `127.0.0.1` or `0.0.0.0`; use loopback behind ingress on the same host. |
| `listener.port` | `MCP_LENS_PORT` | `8080` | Unsigned 16-bit port, 1-65535. |
| `listener.mcp_path` | `MCP_LENS_PATH` | `"/mcp"` | Absolute static path; nonempty segments of ASCII letters, digits, hyphen, underscore or dot, excluding `.` and `..`; must not collide with `/`, `/health`, `/healthz`, `/readyz`, `/metrics`, `/calls`, `/calls/*`, `/servers`, `/cost`. |
| `listener.allowed_hosts` | `MCP_LENS_ALLOWED_HOSTS` (comma-separated) | `[]` | Additional nonempty hostname/authority entries, with optional numeric port; no user info or wildcards. Empty environment value sets an empty list. |
| `listener.allowed_origins` | `MCP_LENS_ALLOWED_ORIGINS` (comma-separated) | `[]` | Additional exact trusted browser HTTP(S) origins. Default local HTTP origins use the listener port; absent Origin is allowed. Explicit ports or scheme defaults are matched exactly; no wildcard, path, query, fragment, credentials or opaque `null` origin. Empty environment value clears additional entries. |
| `listener.trusted_ingress_acknowledged` | `MCP_LENS_TRUSTED_INGRESS_ACKNOWLEDGED` | `false` | Boolean acknowledgement that the operator intends to enforce trusted ingress. Non-loopback startup warns in either state; acknowledgement does not verify or enable any security control. |
| `storage.db_path` | `MCP_LENS_DB_PATH`, `MCP_LENS_DATABASE` (legacy) | `"./mcp-lens.db"` | Writable database file with an existing writable parent; `":memory:"` is for ephemeral testing. |
| `storage.max_connections` | `MCP_LENS_SQLITE_MAX_CONNECTIONS` | `8` | Positive unsigned 32-bit pool size. Not an HTTP connection or concurrency limit. |
| `storage.retention_days` | `MCP_LENS_RETENTION_DAYS` | `30` | Unsigned 32-bit days; `0` disables deletion. |
| `storage.retention_check_interval_secs` | `MCP_LENS_RETENTION_CHECK_INTERVAL_SECS` | `3600` | Positive unsigned 64-bit seconds within timer range. |
| `observability.otlp_endpoint` | `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT`, `OTEL_EXPORTER_OTLP_ENDPOINT` | Unset (HTTP/protobuf SDK default: `http://127.0.0.1:4318/v1/traces`) | Absolute HTTP(S) URL. The trace-specific override is exact; the generic base cannot contain query/fragment and receives `/v1/traces`. |
| `observability.service_name` | `MCP_LENS_SERVICE_NAME`, `OTEL_SERVICE_NAME` | `"mcp-lens"` | Nonempty name used in OTel resource. |
| `observability.sampling_ratio` | `MCP_LENS_SAMPLING_RATIO` | `1.0` | Finite ratio from 0.0 to 1.0. A lower ratio can omit spans while retaining cost events. |
| `observability.log_format` | `MCP_LENS_LOG_FORMAT` | `"pretty"` | `"json"` or `"pretty"`; environment-only alias `text` maps to pretty. |
| `observability.http_rate_microusd` | `MCP_LENS_HTTP_RATE_MICROUSD` | Unset | Nonnegative signed 64-bit micro-USD per legacy HTTP request; separate from tool micro-cents. |
| `shutdown.grace_ms` | `MCP_LENS_SHUTDOWN_GRACE_MS` | `30000` | Positive unsigned 64-bit milliseconds within timer range; shared request drain budget. |
| `timeout.downstream_ms` | `MCP_LENS_TIMEOUT_MS` | `30000` | Positive unsigned 64-bit milliseconds within timer range; downstream request deadline. |
| `timeout.http_header_ms` | `MCP_LENS_HTTP_HEADER_TIMEOUT_MS` | `30000` | Positive unsigned 64-bit milliseconds within timer range; HTTP/1 request-header deadline, including subsequent requests on keep-alive connections. It does not time out SSE response streams. |
| `limits.max_inflight` | `MCP_LENS_MAX_INFLIGHT` | `1024` | Positive integer; max admitted concurrent tool calls across all servers. |
| `limits.max_inflight_per_server` | `MCP_LENS_MAX_INFLIGHT_PER_SERVER` | `256` | Positive integer; max admitted concurrent tool calls per routed server. The global limit also applies. |
| `limits.max_payload_bytes` | `MCP_LENS_MAX_PAYLOAD_BYTES` | `10485760` | Positive integer; maximum serialized downstream tool result size in bytes. Oversize results return JSON-RPC -32005 and are attributed as errors. The limit is applied after transport decoding, not a raw wire-memory bound. rmcp independently caps JSON responses, SSE events and stdio lines at 16 MiB; exceeding those limits can fail at the transport layer before this check. |

</details>

Standard OTLP exporter environment settings, including `OTEL_EXPORTER_OTLP_HEADERS` and the SDK's timeout settings, are honored by the exporter. `http_rate_microusd` is a legacy observation and does not set tool pricing. Startup logs expose URL origins only, child command presence and argument counts rather than argument values. Invalid TOML and malformed legacy argument JSON diagnostics identify the input location without dumping their contents.

**Downstream array** (`[[servers]]`, defaults to an empty list):

| Key | Environment override | Default | Validation / meaning |
| --- | --- | --- | --- |
| `name` | `MCP_LENS_SERVER_NAME` in legacy mode | Required in TOML; legacy `"downstream"` | Unique 1-64 ASCII alphanumeric/hyphen/underscore slug; no leading hyphen. |
| `transport` | Selected by exactly one legacy transport override | Required | `"stdio"` or `"http"`. |
| `command` | `MCP_LENS_DOWNSTREAM_COMMAND` (legacy) | Unset | Required nonempty executable for stdio; forbidden for HTTP. |
| `args` | `MCP_LENS_DOWNSTREAM_ARGS` (legacy JSON array) | Omitted = `[]` for stdio | String array, stdio only; forbidden for HTTP. |
| `url` | `MCP_LENS_DOWNSTREAM_HTTP` (legacy) | Unset | Required absolute HTTP(S) URL with host and no whitespace for HTTP; forbidden for stdio. |
| `enabled` | None (legacy selected server is enabled) | `true` | Boolean; at least one effective enabled server required. |

**Pricing array** (`[[pricing]]`, defaults to an empty list; no environment override for individual pricing rows):

| Key | Environment override | Default | Validation / meaning |
| --- | --- | --- | --- |
| `server` | None | Required | Nonempty name referencing a configured or already stored server. |
| `tool` | None | Unset | Optional exact nonempty tool name; omitted is server-wide default. A server/tool pair is unique. |
| `model` | None | Required | `"fixed"`, `"duration"` or `"token"`; fields from other models are rejected. |
| `cost_micro_cents` | None | Unset | Required nonnegative i64 for fixed only. |
| `rate_per_second_micro_cents` | None | Unset | Required nonnegative i64 for duration only. |
| `prompt_rate_per_million_micro_cents` | None | Unset | Required nonnegative i64 for token only. |
| `completion_rate_per_million_micro_cents` | None | Unset | Required nonnegative i64 for token only. |

For legacy environment-only mode, see the [deployment reference](docs/reference.md#environment-only-deployment).

### Multi-server routing and slug rules

Set one or more `[[servers]]` entries to enabled. Each name must contain 1-64 ASCII letters, digits, hyphens or underscores, and must not begin with a hyphen. Unique slugs are safe path segments; URL encoding does not bypass validation.

| Request | Behavior |
| --- | --- |
| `/mcp/{server}` | Routes only to the selected enabled server (for example, `/mcp/local-tools`). Session IDs and capability negotiation are isolated by server. |
| `/mcp` (one enabled server) | Alias sharing the named server's session manager. |
| `/mcp` (multiple enabled servers) | HTTP 404 JSON, error `multiple_servers`; use a named endpoint. |
| `/mcp` (no enabled server) | Router returns 404 `not_configured`; normal gateway startup rejects this config. |
| `/mcp/unknown` | HTTP 404 `unknown_server`, includes configured server names. |
| Disabled configured server | HTTP 404 `disabled_server`. |
| Unavailable server after a failed recheck | HTTP 503 `downstream_unavailable`. |
| Pre-session POST at tool-call capacity | HTTP 503 JSON, error `admission_rejected`, message `Gateway at capacity`, routed `server_name`. |

Substitute your configured base path if it differs from `/mcp`. Rejected routes create no session, cost event or tool span. An already negotiated
session that reaches the global or per-server tool-call limit receives
JSON-RPC error `-32004` (`Gateway at capacity`); no downstream tool invocation,
cost event or tool span is created for an admission rejection. Negotiated
rejections may still be included in the separate legacy HTTP request
observations. The global
limit is evaluated before the per-server limit. The pre-session POST check
rejects new sessions when capacity is already exhausted; initialization does
not reserve a tool-call slot. These limits do not bound open sessions, queued
protocol messages or HTTP connections. Existing graceful-shutdown cancellation
continues to use `-32003`; a pre-session POST during shutdown receives HTTP
503 with error `shutting_down`. Clients should back off with jitter instead of
immediately retrying overloaded requests; retry only requests that are safe
to repeat.

Session tokens are isolated by server. Configuration is additive: removed TOML rows remain in storage; restart to load changed prices. See the [routing and pricing reference](docs/reference.md#routing-and-pricing-reference).

<h2 align="center">Usage guide</h2>

See [add a server and price](docs/reference.md#adding-a-server-and-price) for a worked example.

### Explore calls and traces

All dashboard pages are server-rendered HTML with no JavaScript or external runtime assets and use UTC timestamps. They are not public JSON APIs.

| Page | Use |
| --- | --- |
| [Summary](http://127.0.0.1:8080/) (`/`) | Last 24 hours by default: total calls, USD cost, p95 latency, failures, timeouts, top five server/tool pairs; legacy HTTP summary separately. |
| [Calls](http://127.0.0.1:8080/calls) (`/calls`) | Retained tool observations sorted newest first, filterable and paginated. |
| `/calls/{tool_call_id}` | Select a call to see its identity, pricing, latency, trace ID and related local spans, including external parent references. Unknown IDs return 404. |
| [Servers](http://127.0.0.1:8080/servers) (`/servers`) | Redacted stored server metadata (command presence, argument count, HTTP origin only) and default pricing references; enabled indicates configuration, not live connectivity. |
| [Cost](http://127.0.0.1:8080/cost) (`/cost`) | Time-range cost breakdowns by server, tool, caller and task; ranked dashboard breakdowns display up to 100 valid groups. Matched totals include hidden invalid historical groups; omitted/invalid groups are disclosed. Task grouping excludes untagged calls. |

The calls list supports server, tool, status, trace, time range and pagination filters. See [usage examples](docs/reference.md#usage-examples) for filter, metric, cost annotation and trace context commands.

<h2 align="center">Cost attribution</h2>

Every admitted, completed `tools/call` handled by the broker (successful result, tool-level error, JSON-RPC error or gateway timeout) schedules a CostEvent. It carries the invocation UUID, server, tool, caller, chosen pricing model/source, cost, completion timestamp in UTC epoch milliseconds, latency, status, trace and span IDs, and an internal legacy storage partition. Forced shutdown cancellation is recorded as an error. Persistence is best-effort and asynchronous.

**1 USD = 100 cents = 100,000,000 (10^8) micro-cents.** Costs are nonnegative signed i64 integers; widened aggregates use checked i128 arithmetic. USD is the only supported currency.

| Pricing source | Meaning |
| --- | --- |
| Annotation | Valid explicit total from the downstream wins. |
| Token | Configured prompt/completion rates × reported token counts. |
| Fixed | Configured flat amount per tool call. |
| Duration | Configured rate × measured duration. |

Missing pricing or invalid/missing required cost inputs can produce zero with a warning; zero is not a verified free call. Task IDs group observed costs by caller and task across servers; caller metadata remains self-asserted, not authorization. The caller subject (1–255 bytes) and role (1–128 bytes) accept printable nonspace ASCII; email (1–254 bytes) also requires exactly one @ and nonempty local/domain parts. Metadata fields take precedence over headers; invalid fields fall back individually to anonymous/omitted. This bounds attribution only; forwarding is unchanged. See [pricing arithmetic, annotation precedence, caller and task correlation](docs/reference.md#cost-attribution-reference).

<h2 align="center">Observability</h2>

mcp-lens is self-hosted; operators own their own on-call. This documentation is an operational baseline, not a 24/7 SOC guarantee.

Start with the [operations guide](docs/operations.md), [Prometheus rules and Grafana dashboard](docs/alerting/), [alert runbooks](docs/runbooks/), and [weekly security review script](scripts/weekly-review.sh).

### Health, readiness and metrics

| Endpoint | Semantics |
| --- | --- |
| `GET /healthz` | HTTP 200 when process serves requests. No storage or downstream checks. |
| `GET /health` | Legacy liveness endpoint; HTTP 204. |
| `GET /readyz` | HTTP 200 JSON when initialized, accepting work, the configured server registry is loaded with an enabled server, and SQLite returns the default tenant within 250 ms. Otherwise 503. Per-server array lists `up`, `down` or `disabled`; failed enabled probes appear as `downstream:<name>` checks without themselves forcing the whole gateway unready. |
| `GET /metrics` | Prometheus text (version 0.0.4; cache-control no-store). |

[Metrics reference and PromQL](docs/reference.md#metrics-and-probes) describes counters, label caps, scrape semantics, probes and OTLP sampling. Counters are process-local; storage and metrics can diverge.

<h2 align="center">Operations</h2>

### Scaling and limits

Set `limits.max_inflight` (default 1024) and `limits.max_inflight_per_server` (default 256) to bound admitted tool calls. Monitor `mcp_lens_admission_rejected_total` for capacity and shutdown rejections.

In the documented December 23, 2026 load-test baseline, the one-server run with 500 concurrent fixture sessions completed 2,500 of 2,500 calls in 9.653 seconds with zero errors, 1.212 s p95 end-to-end call latency, and one persisted cost event and span per successful call. This is historical evidence for a specific optimized binary, synthetic stdio workload and test environment — not a current release benchmark or production capacity guarantee. Reproduce it using the [load-test baseline](docs/load-test-baseline.md), then apply the [scaling guide](docs/scaling.md) to your real downstream mix.

SQLite uses WAL with bounded waits and retention. Keep it on a writable local disk; back up consistently before upgrades. Graceful shutdown has a shared drain budget and separate bounded finalization. See [database, shutdown, logs and Docker details](docs/reference.md#operations-reference) and [operations](docs/operations.md).

### Production deployment checklist

| Check | Action |
| --- | --- |
| Network boundary | Keep the gateway private. Use an authenticated reverse proxy that terminates TLS; never publish the gateway directly to an untrusted network. |
| Authentication and routing | Authorize access to tool paths and dashboard/metrics at ingress; forward approved Host headers and set `listener.allowed_hosts` explicitly if using DNS names; preserve the real incoming Origin header and explicitly set `listener.allowed_origins` for trusted browser origins. Ensure the proxy supports Streamable HTTP/SSE without unwanted buffering and preserves session/version headers. |
| Identity | Validate or replace both `params._meta.identity` and untrusted `X-Caller-*` headers using verified caller information. |
| Runtime limits | Set global/per-server tool-call admission limits and configure ingress request body, concurrent sessions/connections, request rate and timeout budgets. Use realistic server-specific rates and trusted tools; pool size is not an HTTP concurrency cap. |
| Downstreams and collector | Use trusted executable paths/URLs, define intended prices, verify each enabled server's readiness, set OTLP collector and credentials, and inspect logs and correlated spans. |
| Storage | Local writable restricted SQLite directory, durable volume, regular consistent backups, tested restore, retention and monitoring of disk size/free space. |
| Monitoring | Scrape /metrics, probe /healthz and /readyz, alert on per-server probe status, errors, timeouts, slow requests and telemetry sink failures. |
| Lifecycle | Use a process supervisor, send SIGTERM and allow the configured grace plus finalization, test restart and recovery, protect logs and DB files. |
| Release gates | Validate the RC's four native artifacts/checksums and both published container platforms before tagging stable. |

<h2 align="center">Security</h2>

mcp-lens is not an authentication, authorization, TLS or tenant-isolation proxy. Keep the listener private behind authenticated TLS ingress; authorize both MCP routes and operator pages. Accept only trusted Host authorities and browser origins; these checks are not authentication or CORS. Non-loopback startup always warns. The explicit `listener.trusted_ingress_acknowledged` setting records operator acknowledgement only; it never verifies TLS or ingress policy. Caller metadata in the body can override headers and is not proof of identity; verify or replace both sources through JSON-aware ingress policy.

The gateway uses parameterized SQL, escaped server-rendered HTML, bounded downstream tool calls and response size, structured logs and a non-root container. These controls do not replace connection/session, rate and body limits at ingress. Configure only trusted child executables and downstream URLs; protect SQLite, logs and traces. Persisted server metadata stores a redacted command marker, argument placeholders/count and canonical HTTP origin only; live forwarding keeps its configured values. Startup logically scrubs historical registry rows, not old WAL/journal pages or backups. Rotate previously exposed credentials and secure old files; this is not forensic erasure. Use the [security deployment reference](docs/reference.md#security-deployment-reference), [auth recipes](docs/auth/nginx-oauth2-proxy.md), [security checks](docs/security-testing.md) and [SECURITY.md](SECURITY.md).

<h2 align="center">Known limitations</h2>

- **LLM cost blind spot:** internal model calls require trusted downstream annotations. USD only; fixed/duration prices are estimates.
- **Trace inheritance:** W3C context extracted per tool call, not initialize; external traffic is not observed.
- **Sampling and trace hierarchy:** sampled spans may be absent even when costs exist; external parent spans are references.
- **MCP protocol:** session-aware lifecycle through 2025-11-25; no global discovery or newer stateless lifecycle guarantee.
- **Tenancy/auth:** the legacy default partition is not tenant isolation, authentication, authorization, TLS or verified identity.
- **Server name slugs:** active paths require safe slugs; historical stored names are not automatically renamed.
- **Pricing and telemetry durability:** asynchronous best-effort observation; no exactly-once ledger, durable outbox or independent invoice verification.
- **Aggregate range:** per-event signed i64 and checked i128 aggregates; overflow returns an explicit error.
- **Probes and shutdown:** readiness is based on initialization probes, not continuous monitoring; shutdown drain and finalization have distinct budgets.
- **Resource and status limits:** tool-call admission does not cap sessions/connections. Dashboard ranked groups are capped at 100; totals remain exact, invalid historical keys and omitted groups are disclosed. This bounds transfer and application memory, not the SQLite scan or temporary B-tree. The legacy storage APIs remain unbounded and lexical. Complex queries can still be expensive; timeout error provenance has limitations.
- **Configuration:** registry and prices are additive, not atomically replaced or automatically deleted.
- **Release pipeline:** stable release requires matched candidate CI, verified native artifacts and container publication/smokes; no stable claim without evidence.

See the [full limitation notes](docs/reference.md#full-limitation-notes) for details.

<h2 align="center">Upgrading to v1.0.0</h2>

No published v0.x upgrade path exists. Back up the database and configuration before migration. Existing source deployments must validate active server slugs and update references; see [upgrade guidance](docs/reference.md#upgrade-guidance).

<h2 align="center">Development and contribution</h2>

Use the pinned Rust 1.100.1 toolchain and Python 3 for fixtures.

```sh
cargo fetch --locked
cargo fmt --all --check
cargo clippy --all-targets --workspace --locked --frozen -- -D warnings
cargo test --workspace --locked --frozen
```

Read [development and release verification](docs/reference.md#development-and-release-verification), [CONTRIBUTING.md](CONTRIBUTING.md) and [stability gates](docs/stability-gates.md). Linux checks and the native macOS/Windows matrix must pass; platform CI does not publish Windows release artifacts.

<h2 align="center">Docs</h2>

| Document | Contents |
| --- | --- |
| [docs/reference.md](docs/reference.md) | Detailed runtime, pricing, CLI, deployment and usage reference |
| [docs/operations.md](docs/operations.md) | Monitoring, metrics interpretation, operational baseline |
| [docs/scaling.md](docs/scaling.md) | Admission limits, capacity planning, scale-out boundaries |
| [docs/load-test-baseline.md](docs/load-test-baseline.md) | Measured load-test baseline |
| [docs/alerting/](docs/alerting/) | Prometheus scrape example, alert rules, Grafana dashboard JSON |
| [docs/runbooks/](docs/runbooks/) | Alert runbooks |
| [docs/auth/](docs/auth/nginx-oauth2-proxy.md) | nginx, Caddy and Traefik ingress recipes |
| [docs/security-testing.md](docs/security-testing.md) | Security verification notes |
| [docs/test-playbook.md](docs/test-playbook.md) | Failure testing playbook |
| [docs/compatibility-matrix.md](docs/compatibility-matrix.md) | MCP client and transport compatibility evidence |
| [docs/screenshots/](docs/screenshots/README.md) | Real dashboard captures and reproduction steps |
| [docs/stability-gates.md](docs/stability-gates.md) | CI documentation and stability gates |
| [docs/release-runbook.md](docs/release-runbook.md) | Human-operated release verification |
| [docs/rollback.md](docs/rollback.md) | Withdrawal and rollback |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Local development and SQLx metadata |
| [SECURITY.md](SECURITY.md) | Private vulnerability reporting |
| [VERSIONING.md](VERSIONING.md) | Semantic Versioning and release policy |
| [CHANGELOG.md](CHANGELOG.md) | Historical changes |

<h2 align="center">License</h2>

Licensed under Apache-2.0. See [LICENSE](LICENSE).

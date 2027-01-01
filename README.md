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

The dashboard is server-rendered HTML with no JavaScript or external runtime assets. Pages use UTC timestamps and the default tenant. They are operator views, not public JSON APIs.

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

<details>
<summary>Request lifecycle (text diagram)</summary>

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

</details>

Tool spans include `mcp.method.name`, `mcp.session.id`, `mcp.protocol.version`, `mcp.tool.name`, `server.name` and `mcp.tool.call.id`. A valid optional task ID is stored as `mcp.task.id`. The invocation UUID is stored as `CostEvent.tool_call_id` and `mcp.tool.call.id`. The cost event carries the trace and span IDs from the same invocation. Pricing lookup and cost persistence are asynchronous; best-effort legacy HTTP request-span persistence is separate and has a bounded wait.

| Crate | Responsibility |
| --- | --- |
| `mcp-lens-core` | MCP protocol and transports, trace propagation, pricing arithmetic, cost events, operational state and storage traits |
| `mcp-lens-gateway` | Axum listener, config validation, per-server routing, probes, service wiring and process lifecycle |
| `mcp-lens-storage-sqlite` | Embedded migrations, transactions, pricing cache, retention and aggregation |
| `mcp-lens-ui` | Server-rendered Maud dashboard, filtering, formatting and trace hierarchy |

Workspace dependencies verified from `Cargo.toml` include Axum 0.8, rmcp 3.16, SQLx 0.9.1 with SQLite, OpenTelemetry 0.33 with OTLP HTTP/protobuf, Tokio, Maud, and tracing-subscriber. The workspace package version is `1.0.0`, edition 2024, MSRV 1.100, license Apache-2.0.

<details>
<summary>Repository structure</summary>

```text
mcp-lens/
├── Cargo.toml                      Workspace manifest, version 1.0.0, MSRV 1.100
├── rust-toolchain.toml             Pinned 1.100.1 with rustfmt and Clippy
├── mcp-lens.example.toml           Local stdio fixture plus disabled HTTP server
├── Dockerfile                      Locked release build, non-root Chainguard runtime
├── crates/
│   ├── mcp-lens-core/              Protocol, transports, traces, pricing, operations
│   ├── mcp-lens-gateway/           Listener, CLI, routing, config, process lifecycle
│   ├── mcp-lens-storage-sqlite/    SQLx migrations 0001-0004, retention, queries
│   └── mcp-lens-ui/                Maud dashboard routes and templates
├── docs/                           Operations, auth recipes, alerting, screenshots
├── scripts/                        CI coverage, smokes, security, load-test helpers
└── .github/workflows/              CI, Docker verify, tagged release
```

</details>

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

<details>
<summary>CLI flags and subcommands</summary>

The gateway parses a small hand-written CLI. Unknown arguments fail startup.

| Flag or command | Meaning |
| --- | --- |
| `--config <path>` | Load this TOML file. Duplicate `--config` is an error. |
| `--help`, `-h` | Print usage and exit 0. Does not require configuration. |
| `--version`, `-V` | Print `mcp-lens-gateway` and the package version, then exit 0. |
| `healthcheck` | Probe the configured listener `/healthz`. Does not start a gateway. |
| `seed-pricing --server <name> --tool <tool-or-wildcard> --model '<json>'` | Deprecated pricing write. Prefer `[[pricing]]` in TOML. `--tool '*'` is the server-wide default. |

Usage string from the binary:

```text
mcp-lens-gateway [--version] [--config <path>] [healthcheck | seed-pricing --server <name> --tool <tool-or-wildcard> --model '<json>']
seed-pricing is deprecated; prefer [[pricing]] in mcp-lens.toml.
```

File selection when starting the gateway: explicit `--config <path>`, then `MCP_LENS_CONFIG`, then `./mcp-lens.toml` if it exists.

</details>

### Docker alternative

Use Docker with an HTTP downstream reachable from the container (the address must be resolvable inside the container, not just on the host). From the checkout root, substitute your real container-reachable MCP server URL when prompted. Stop the source-built process on port 8080 before running the container.

```sh
docker build -t mcp-lens .
printf 'Container-reachable downstream MCP URL: '
read -r DOWNSTREAM_URL
docker run --rm --name mcp-lens -p 127.0.0.1:8080:8080 \
  -e "MCP_LENS_DOWNSTREAM_HTTP=$DOWNSTREAM_URL" \
  -e MCP_LENS_SERVER_NAME=local-tools \
  -v mcp-lens-data:/data \
  mcp-lens
```

The Dockerfile builds a locked release binary in a Rust builder image and runs it in the non-root, digest-pinned [Chainguard glibc-dynamic](https://images.chainguard.dev/directory/image/glibc-dynamic/overview) runtime. The native binary remains GNU/Linux compatible, with CA certificates and the required runtime libraries. The gateway listens on all container interfaces, but the host port mapping above binds to loopback. On a fresh database without configured prices, unannotated calls record zero cost with a warning. See Operations for mounting a full TOML configuration, networking, persistence and health checks. The release workflow is configured to publish verified multi-platform GHCR images; no candidate image has been verified or published yet.

### Release binary installation

Once verified release artifacts are published on [GitHub Releases](https://github.com/ReyanshDixit/mcp-lens/releases), select the matching file and obtain its SHA256SUMS from the same release:

| Platform | Asset |
| --- | --- |
| Linux x86-64 (GNU) | `mcp-lens-x86_64-unknown-linux-gnu` |
| Linux AArch64 (GNU) | `mcp-lens-aarch64-unknown-linux-gnu` |
| macOS Intel | `mcp-lens-x86_64-apple-darwin` |
| macOS Apple Silicon | `mcp-lens-aarch64-apple-darwin` |

Verify the binary against its exact checksum entry before execution. With all four files present, use `sha256sum --check SHA256SUMS` (Linux) or `shasum -a 256 -c SHA256SUMS` (macOS). Make the verified asset executable and optionally rename it to `mcp-lens-gateway`. Run with `--config mcp-lens.toml` and a real downstream configuration. A compatible prebuilt binary does not require Rust at runtime. Until assets are published and verified, use the source build.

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

### Environment-only deployment

Without a TOML file, set exactly one of `MCP_LENS_DOWNSTREAM_HTTP` or `MCP_LENS_DOWNSTREAM_COMMAND`. Stdio accepts `MCP_LENS_DOWNSTREAM_ARGS` as a JSON string array; HTTP mode does not use that value. Optionally set `MCP_LENS_SERVER_NAME`, which defaults to `downstream`. Other scalar environment variables in the reference remain available. A legacy transport override combined with more than one TOML server entry (even disabled entries) is rejected. If a single TOML server's name differs from the legacy server name, it is registered as disabled and the legacy server becomes the active route.

A name-only override without a transport override renames the one enabled TOML server if exactly one is enabled and is then slug-validated. With zero or multiple enabled servers, a nonempty name-only override has no routing effect and is not slug-validated. Whitespace-only names are rejected. Zero enabled servers still prevents startup. For multi-server routing, use TOML without legacy transport overrides.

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

Session tokens cannot be reused across different server paths; a sole-server alias shares the same session. `tools/list` lists the selected server only; the gateway does not namespace or aggregate tools. A fresh client session establishes a separate downstream connection with its own initialization negotiation.

Configuration writes are **additive**, not subtractive. Server and pricing entries absent from your TOML remain in SQLite; historical server rows displayed in the dashboard are not automatically activated. Restart to load updated prices; removing a pricing entry from TOML does not delete the stored rate. Manage obsolete persisted configuration explicitly with the gateway stopped and a backup.

The legacy `seed-pricing` subcommand remains available but is deprecated; prefer `[[pricing]]` in TOML. It writes a model to the selected database (use `--tool '*'` for the server-wide default). For example, with the gateway stopped:

```sh
cargo run --locked -p mcp-lens-gateway -- --config mcp-lens.toml seed-pricing \
  --server local-tools --tool '*' --model '{"Fixed":{"cost_micro_cents":100000}}'
```

Prices specified in TOML are upserted at startup and can overwrite a matching stored price. Restart after modifying stored pricing because the gateway loads a cache; there is no live admin configuration endpoint.

<h2 align="center">Usage guide</h2>

### Add a downstream and a tool-specific price

After stopping the running gateway, append the following entries to the configuration (use the real URL of an additional HTTP server; the example assumes it listens on port 9001). Choose meaningful prices; do not duplicate an existing server or pricing key.

```toml
[[servers]]
name = "search"
transport = "http"
url = "http://127.0.0.1:9001/mcp"
enabled = true

[[pricing]]
server = "search"
tool = "query"
model = "fixed"
cost_micro_cents = 250000
```

Restart using the Quick start command. Configure clients to use `/mcp/search`; the exact `query` tool then costs $0.0025 per call when no explicit total annotation overrides it. Existing `/mcp/local-tools` remains independent. Verify `/servers` and `/readyz` before sending traffic. With two enabled servers, bare `/mcp` no longer selects a default.

### Explore calls and traces

All dashboard pages are server-rendered HTML with no JavaScript or external runtime assets, use UTC timestamps, and show data for the default tenant. They are not public JSON APIs.

| Page | Use |
| --- | --- |
| [Summary](http://127.0.0.1:8080/) (`/`) | Last 24 hours by default: total calls, USD cost, p95 latency, failures, timeouts, top five server/tool pairs; legacy HTTP summary separately. |
| [Calls](http://127.0.0.1:8080/calls) (`/calls`) | Retained tool observations sorted newest first, filterable and paginated. |
| `/calls/{tool_call_id}` | Select a call to see its identity, pricing, latency, trace ID and related local spans, including external parent references. Unknown IDs return 404. |
| [Servers](http://127.0.0.1:8080/servers) (`/servers`) | Stored server configuration and default pricing references; enabled indicates configuration, not live connectivity. |
| [Cost](http://127.0.0.1:8080/cost) (`/cost`) | Time-range cost breakdowns by server, tool and caller. |

The calls list accepts `server`, `tool`, `status` (`ok`, `error`, `timeout`), `trace`, inclusive `from` and `to` (Unix epoch milliseconds), `page` (1-indexed), `per_page` (default 50, maximum 200). Missing time bounds on the calls page do not impose the summary page's 24-hour default. The summary and cost pages accept inclusive `from` and `to`; cost also accepts `server` to select the tool breakdown. Invalid ranges/pages return HTTP 400.

Filter the fixture call, or errors from a real downstream:

```sh
curl -fsS --get http://127.0.0.1:8080/calls \
  --data-urlencode 'server=local-tools' --data-urlencode 'tool=echo' \
  --data-urlencode 'status=ok' --data-urlencode 'per_page=20'
```

This returns HTML, including the matching call if it has been persisted. In the browser, follow the call's detail link and then its trace filter link to see related calls. External parent IDs are shown as references; the gateway cannot reconstruct external spans it never received.

### Check readiness and metrics

```sh
curl -fsS http://127.0.0.1:8080/readyz
curl -fsS http://127.0.0.1:8080/metrics
```

After exactly one successful `echo` call on a fresh gateway with the stock fixture and asynchronous attribution completed, metrics include:

```text
mcp_lens_tool_calls_total{server="local-tools",tool="echo",status="ok"} 1
mcp_lens_cost_micro_cents_total{server="local-tools",tool="echo"} 100000
mcp_lens_request_duration_seconds_count{server="local-tools",tool="echo"} 1
mcp_lens_inflight_requests 0
```

Totals grow with repeat calls and reset after process restart; use SQLite/dashboard for retained observations.

### Supply cost and caller context

A downstream MCP server can include a `_meta.cost` object on its tool result. The gateway observes it without modifying the tool's result. For example:

```json
{
  "jsonrpc": "2.0",
  "id": 2,
  "result": {
    "content": [{"type": "text", "text": "completed"}],
    "_meta": {
      "cost": {
        "total_micro_cents": 1050000,
        "prompt_tokens": 1000,
        "completion_tokens": 500,
        "currency": "USD"
      }
    }
  }
}
```

The reported total takes precedence over configured rates. A caller can add per-call context to `params._meta` in a `tools/call` request:

```json
{
  "jsonrpc": "2.0",
  "id": 3,
  "method": "tools/call",
  "params": {
    "name": "echo",
    "arguments": {},
    "_meta": {
      "identity": {"subject": "service-a", "role": "reader"},
      "traceparent": "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"
    }
  }
}
```

The gateway extracts trace context per call, creates a child span and injects updated context into downstream request metadata and W3C headers for HTTP. Valid `tracestate` and header-valid `baggage` can also be propagated. Malformed traceparent creates a root span and warning, rather than failing the tool call.

<h2 align="center">Cost attribution</h2>

Every admitted, completed `tools/call` handled by the broker (successful result, tool-level error, JSON-RPC error or gateway timeout) schedules a CostEvent. It carries the invocation UUID, server, tool, caller, chosen pricing model/source, cost, completion timestamp in UTC epoch milliseconds, latency, status, trace and span IDs, and tenant (`default`). Forced shutdown cancellation is recorded as an error. Persistence is best-effort and asynchronous.

### Units and worked pricing models

All persisted per-event costs are nonnegative signed 64-bit integers. **1 USD = 100 cents = 100,000,000 (10^8) micro-cents.** One cent is 1,000,000 micro-cents. USD is the only supported currency. Integer arithmetic uses checked intermediates and round-half-up; pricing does not use floating-point money.

| Model | Example config fields | Worked result |
| --- | --- | --- |
| Token | `model = "token"`; `prompt_rate_per_million_micro_cents = 300000000`; `completion_rate_per_million_micro_cents = 1500000000` | $3/M prompt + $15/M completion. 1000 prompt tokens = 300,000; 500 completion tokens = 750,000; total 1,050,000 ($0.0105). |
| Fixed | `model = "fixed"`; `cost_micro_cents = 100000` | Every call costs 100,000 ($0.001), independent of duration. |
| Duration | `model = "duration"`; `rate_per_second_micro_cents = 5000000` | $0.05/second. A 1500 ms span costs 7,500,000 ($0.075). |

Token buckets are calculated independently as `round_half_up(tokens * rate, 1000000)` then added with checked arithmetic. Duration uses elapsed span time truncated to whole milliseconds and `round_half_up(duration_ms * rate, 1000)`. All intermediate monetary operations use checked i128; results exceeding i64 are rejected. Sub-dollar amounts display to four decimal places, larger amounts to two decimals after the rounding boundary; raw storage is not rounded to display precision.

### Annotation format and precedence

The downstream result's `_meta.cost` fields are optional:

| Field | Meaning |
| --- | --- |
| `total_micro_cents` | Explicit downstream-computed total; nonnegative i64. |
| `prompt_tokens` | Nonnegative i64 prompt count. |
| `completion_tokens` | Nonnegative i64 completion count. |
| `currency` | If supplied, must be USD (case-insensitive). |

1. Valid explicit total wins over all configured pricing (`CostSource::Annotation`, no applied pricing model).
2. Otherwise use a matching server/tool pricing model, falling back to the server-wide default (`CostSource::PricingModel`).
3. If no pricing model is available, use the zero fixed-rate fallback and warn. A token model without both token counts reports MissingTokens and records zero.

Malformed annotations (wrong field types or structure) and unsupported currencies log a warning and are treated as absent, allowing the configured model to be applied. Negative totals or token counts, negative rates, missing required tokens, clock errors or arithmetic overflow log a warning and result in zero-cost attribution using the configured model. JSON-RPC errors and timeout results cannot supply cost annotations and use the configured model. A pricing lookup or sink failure does not change the tool response. The metrics update before successful database persistence, so metrics and retained counts can diverge during a storage failure.

### Caller attribution

The request metadata `params._meta.identity` object takes precedence over HTTP headers `X-Caller-Subject`, `X-Caller-Email`, `X-Caller-Role`. Missing or empty subject becomes `anonymous`; email and role are optional. This is self-asserted attribution, not verified identity. The gateway does not correlate callers to an authenticated user itself.

### Task correlation

Supply the same opaque `params._meta.task_id` on each tool call belonging to a logical user request or task. For example:

```json
{
  "jsonrpc": "2.0",
  "id": 3,
  "method": "tools/call",
  "params": {
    "name": "search",
    "_meta": {
      "identity": {"subject": "service-a"},
      "task_id": "request-8c64"
    }
  }
}
```

The optional ID must be 1-128 ASCII letters, digits, hyphens, underscores, dots or colons. Missing or invalid IDs leave the cost observation ungrouped; they do not fail a call. Use random opaque identifiers, not request text, credentials, email addresses, or personal information. The gateway persists valid IDs alongside cost events and as the custom span attribute `mcp.task.id`; they are not Prometheus labels or authentication credentials. Normal MCP metadata forwarding still applies.

The cost dashboard's **By task** table groups observed calls by caller subject and task ID across sessions and servers in the selected time window. Call detail also shows the provided ID. Reuse the ID consistently for one task, with a stable caller subject; distinct caller subjects are not merged. Metadata is self-asserted and may collide or be spoofed; trusted clients or authenticated ingress must control these fields. A task can cross time ranges, and missing, failed-to-persist, or expired observations make totals partial. No task completion event or exactly-once billing semantics are inferred. Historical calls without task IDs remain readable and are excluded from the task table. Startup applies the append-only 0004 SQLite migration; back up an existing database before upgrading and use that backup if reverting to a binary that predates the migration.

### Tools backed by an LLM

mcp-lens observes the MCP request/response boundary only. It cannot see an embedding model, completion API, summarization call or any other LLM operation that a downstream tool performs inside its implementation. It neither intercepts the tool's HTTP requests to an LLM provider nor infers prompt/completion token counts. Accurate per-token or explicit cost attribution requires the downstream server to participate by reporting trusted counts or a total. Fixed and Duration models are approximations; a Token model without the annotations produces a warning and zero cost. This is a structural limitation, not a promise of future automatic token detection.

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

<details>
<summary>Prometheus metrics reference</summary>

The instruments are:

| Instrument | Type | Labels |
| --- | --- | --- |
| `mcp_lens_tool_calls_total` | Counter | `server`, `tool`, `status` |
| `mcp_lens_cost_micro_cents_total` | Counter | `server`, `tool` |
| `mcp_lens_request_duration_seconds` | Histogram | `server`, `tool`; bucket series also `le`; count and sum included |
| `mcp_lens_inflight_requests` | Gauge | No labels; aggregate across all servers |
| `mcp_lens_admission_rejected_total` | Counter | `server`, `reason` (global_limit, per_server_limit, shutting_down) |
| `mcp_lens_storage_errors_total` | Counter | `operation` (bounded storage operation names) |
| `mcp_lens_retention_runs_total` | Counter | `status` (success, error); completed scheduled passes |
| `mcp_lens_otlp_export_failures_total` | Counter | No labels; failed OTLP export invocations, not failed spans |

Histogram buckets are defined in milliseconds as 5, 10, 25, 50, 100, 250, 500, 1000, 2500, 5000, 10000 and 30000, then exported as seconds. Tool-metric label pairs are capped at 1024 normal series; excess pairs use the reserved Prometheus labels `server="<overflow>",tool="<overflow>"`, which cannot identify a configured server. Update selectors for the previous `_other` overflow labels; a genuine `_other` server/tool pair remains separately attributed. Storage operation labels are bounded to `record_cost_event`, `refresh_pricing`, `record_request_span`, `request_summary`, `metrics_summary`, `get_cost_event`, `seed_pricing`, `list_cost_events`, `cost_summary_by_server`, `cost_summary_by_tool`, `cost_summary_by_caller`, `cost_timeseries`, `get_tenant`, `register_server`, `list_servers`, `recent_spans`, `span_by_trace_id`, `record_spans`, `retain_before`, `task_id_for_call` and `cost_summary_by_task`.

Example PromQL from the operations guide:

```promql
sum by (instance, server, status) (rate(mcp_lens_tool_calls_total[5m]))
histogram_quantile(0.95, sum by (instance, server, le) (rate(mcp_lens_request_duration_seconds_bucket[5m])))
sum by (instance, server) (rate(mcp_lens_cost_micro_cents_total[5m]))
sum by (instance, server, reason) (increase(mcp_lens_admission_rejected_total[5m]))
sum by (instance, operation) (increase(mcp_lens_storage_errors_total[5m]))
sum by (instance, status) (increase(mcp_lens_retention_runs_total[1h]))
sum by (instance) (increase(mcp_lens_otlp_export_failures_total[5m]))
mcp_lens_inflight_requests
```

</details>

Tool-metric label pairs are capped (1024 normal series, excess grouped into the reserved `<overflow>` server/tool label pair); counters reset on restart and may lag responses briefly. Storage counters cover failed or cancelled operations, not each internal contention retry. The retention counter includes deadline failures but excludes passes interrupted by intentional shutdown. OTLP export failures count terminal export errors reported by the SDK, not internal retries, partial-success responses, dropped batches, or individual spans. Scrape through trusted monitoring ingress. Record latency, error, timeouts and persistence failure warnings; alert on unavailable enabled servers even when global readiness is 200.

Enabled servers are probed concurrently during startup with a real initialization handshake bounded by the smaller of the configured downstream deadline and two seconds, then an explicit close attempt with a separate 100 ms bound. A route last known down is rechecked on request; it returns 503 if unavailable. Actual client connections are independent and lazy per session. Probe status is not continuous health monitoring; established sessions can fail afterward.

OpenTelemetry traces export over HTTP/protobuf to the configured OTLP endpoint. Sampling below `1.0` can omit spans while cost events remain. Standard exporter environment settings such as `OTEL_EXPORTER_OTLP_HEADERS` are honored. The gateway does not implement its own export retry/backoff stack.

<h2 align="center">Operations</h2>

### Scaling and limits

Set `limits.max_inflight` (default 1024) and `limits.max_inflight_per_server` (default 256) to bound admitted tool calls. Monitor `mcp_lens_admission_rejected_total` for capacity and shutdown rejections.

In the documented December 23, 2026 load-test baseline, the one-server run with 500 concurrent fixture sessions completed 2,500 of 2,500 calls in 9.653 seconds with zero errors, 1.212 s p95 end-to-end call latency, and one persisted cost event and span per successful call. This is historical evidence for a specific optimized binary, synthetic stdio workload and test environment — not a current release benchmark or production capacity guarantee. Reproduce it using the [load-test baseline](docs/load-test-baseline.md), then apply the [scaling guide](docs/scaling.md) to your real downstream mix.

### Database and retention

SQLite uses embedded ordered SQLx migrations, WAL journal mode, NORMAL synchronous mode, foreign keys enabled, a five-second busy timeout and five-second pool acquisition timeout. The default stored tenant is `default`. Keep the database on a local writable filesystem, not a network-shared WAL mount. In-memory databases use shared cache and lose data on restart; use file-backed storage in production.

Writes are transactional. Cost inserts retry SQLITE_BUSY/SQLITE_LOCKED up to three times (10, 50, 250 ms delays); cost attribution applies an outer 30-second SQLite sink deadline. Pricing lookup is bounded at 100 ms. A sampled span batch export to SQLite has a 10-second deadline. Gateway startup DB open/migration and registry/cache preparation each have a 30-second application deadline. Legacy HTTP observation writes wait at most five seconds; dashboard response preparation is bounded by 10 seconds with HTTP 503/no-store on timeout.

Retention defaults to 30 days and runs hourly, with a 30-second pass bound. It deletes rows strictly older than the cutoff in transactions containing at most 10,000 rows per table, pruning cost events, sampled spans and legacy HTTP requests. Each nonempty batch logs the row count; previously committed batches remain deleted if a pass times out. Pricing/server/tenant metadata are not pruned. Set `storage.retention_days = 0` (or `MCP_LENS_RETENTION_DAYS=0`) to disable. Deletion releases reusable SQLite pages, not necessarily disk space. Monitor DB size and configure retention to fit storage capacity.

Back up using SQLite's online backup facility or stop the process cleanly before copying a consistent database. Do not copy only the main DB file while a writer is using WAL. Store backups on separate protected media, and test restoration. Before an upgrade preserve both a consistent DB backup and the effective configuration; migrate against a copy if possible.

### Graceful shutdown

On SIGINT or SIGTERM, stop admitting new tool calls and stop the HTTP listener. In-flight calls across all servers share a single configured grace period (30 seconds by default). At expiry, outstanding calls are cancelled, WARN logged, and the gateway attempts to return JSON-RPC error -32003; a connection may instead close before the response is delivered. Session managers are cancelled and transports closed concurrently using the shared cleanup budget, with brief bounded cancellation-response cleanup. The process exits 0 on clean drain; forced cancellation, timed-out cleanup or shutdown errors yield nonzero status.

Additional finalization is bounded separately: stop retention (5 s), drain pending costs (35 s), SDK shutdown (5 s per span processor by default), close the SQLite pool (10 s). The grace setting is **not** a strict maximum whole-process exit time including those steps. Async deadlines bound application waits, not a blocked OS filesystem syscall or all synchronous work. Sudden process termination or failing sinks can lose pending observations; use an adequate supervisor termination budget.

### Structured logging and troubleshooting

Set `MCP_LENS_LOG_FORMAT=json` or `[observability] log_format = "json"` to emit structured JSON through tracing-subscriber. Each accepted MCP HTTP completion INFO record carries the routed `server_name` in its `mcp_route` span; tool-call context includes trace_id, span_id and tool_call_id in active spans. Rejected route paths return before emitting the accepted-completion record. Other log lines need not have a tool context. Fields include timestamp/level/target/message and active span fields. Example shape (values illustrative):

```json
{
  "timestamp": "2026-12-22T12:00:00Z",
  "level": "INFO",
  "fields": {"message": "MCP HTTP request completed", "method": "POST", "status": 200},
  "span": {"server_name": "local-tools", "name": "mcp_route"},
  "target": "mcp_lens_core"
}
```

Startup logs list enabled servers, effective configuration and whether the bare route is enabled. The gateway logs failures, missing pricing models with zero-cost fallback, invalid cost annotations and telemetry errors. Treat raw logs as potentially sensitive; SDK/exporter/downstream messages can contain user data. OTLP spans are sent over HTTP/protobuf; configure a trusted collector and headers via the reference above. The gateway does not implement its own export retry/backoff stack; behavior depends on the SDK and its configuration.

### Docker deployment

The Quick start Docker command is an environment-only single-server deployment. For multiple servers/prices, use a TOML file with HTTP URLs reachable from the container; mount it read-only and use a named volume for /data. The Dockerfile defaults to `MCP_LENS_DB_PATH=/data/mcp-lens.db`, `MCP_LENS_BIND_ADDR=0.0.0.0`, `MCP_LENS_PORT=8080`; those environment values override TOML. To use another port change both the runtime port and mapping, and set the build argument for matching EXPOSE metadata.

```sh
docker run --rm --name mcp-lens -p 127.0.0.1:8080:8080 \
  --mount "type=bind,source=$PWD/mcp-lens.toml,target=/data/mcp-lens.toml,readonly" \
  -v mcp-lens-data:/data \
  mcp-lens --config /data/mcp-lens.toml
```

Run the command after building the image and replacing the source-tree Python fixture with actual container-accessible downstreams. The mounted file must be readable by UID/GID 65532. The named volume stores the database; do not remove it accidentally. If the downstream and collector belong to a Docker network, attach the gateway to that existing network and use their service names/ports. `127.0.0.1` inside a container refers to that container; do not use the host loopback URL for an external downstream. Stdio deployments must supply a compatible downstream executable and its dependencies separately; the minimal runtime image has no shell or Python interpreter.

While the container is running, its built-in healthcheck executes the gateway's CLI against configured port /healthz. You can invoke the same check directly:

```sh
docker exec mcp-lens /usr/local/bin/mcp-lens-gateway healthcheck
```

Running `docker run --rm mcp-lens healthcheck` by itself fails with connection refused: no gateway is listening in that container. The healthcheck subcommand does not start a gateway. Run the full container with a reachable downstream as shown above, then in another terminal:

```sh
curl -fsS http://127.0.0.1:8080/healthz
curl -fsS http://127.0.0.1:8080/readyz
docker exec mcp-lens /usr/local/bin/mcp-lens-gateway healthcheck
```

The healthcheck must exit zero; inspect readiness for the configured server's `up` status. When finished, run `docker stop mcp-lens`. The tagged release workflow publishes `ghcr.io/reyanshdixit/mcp-lens:<tag>` only after building and verifying both Linux architectures; `latest` is reserved for stable releases. Verify the actual release candidate before using a registry image.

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

For practical failure testing and verification, see the [test playbook](docs/test-playbook.md), [security checks](docs/security-testing.md), and [MCP compatibility matrix](docs/compatibility-matrix.md). The gateway bounds HTTP/1 header reading and decoded tool results; continue to enforce body size, idle and connection limits at ingress.

Report suspected vulnerabilities privately via the instructions in [SECURITY.md](SECURITY.md).

mcp-lens deliberately does not implement built-in authentication, authorization, TLS termination, caller identity verification, or multi-tenant access controls. It accepts metadata supplied in the MCP body and headers. An authenticated reverse proxy is the production trust boundary: only trusted proxies/clients should reach the listener. Identity is never a substitute for authentication; the body metadata object takes precedence over headers, so merely stripping caller headers cannot prevent identity spoofing.

Host and Origin checks protect against unexpected authorities and help limit DNS rebinding; they are not access control. The default accepted hosts are loopback `127.0.0.1:<port>` and `localhost:<port>` (localhost case-insensitive; without port accepted for port 80). Add explicit authorities to `listener.allowed_hosts`; matching is case-insensitive, entries with a port match exactly, entries without a port match the hostname. When an `Origin` header is present, the gateway accepts only `http://127.0.0.1:<port>`, `http://localhost:<port>` or an explicitly configured exact HTTP(S) origin (with its effective port). Malformed, duplicate, opaque and unapproved values return HTTP 403 before route dispatch. Native MCP clients without an `Origin` header are unaffected. If browser clients connect through an authenticated TLS proxy, explicitly allow their trusted frontend origins; do not assume an allowed Host implicitly authorizes an Origin. This is not CORS support or a replacement for authentication. For example, behind an authenticated local proxy:

```toml
[listener]
host = "127.0.0.1"
port = 8080
allowed_hosts = ["mcp.example.com"]
allowed_origins = ["https://mcp.example.com"]
```

Use your actual trusted DNS authority, not a wildcard. Do not allow an untrusted direct client to set its own trusted identity.

TLS terminates at the authenticated reverse proxy. Running mcp-lens on a
non-loopback bind without a TLS-protected ingress is unsupported for
production; do not expose its plaintext listener to clients. A private,
isolated HTTP hop from the TLS proxy to the gateway (including a private
container network) is acceptable.

Deployment recipes:

- [nginx + OAuth2 Proxy with Keycloak OIDC](docs/auth/nginx-oauth2-proxy.md)
- [Caddy forward_auth with a Keycloak OIDC adapter](docs/auth/caddy-oidc.md)
- [Traefik ForwardAuth with a private identity mapping hop](docs/auth/traefik-forward-auth.md)

These authenticate managed clients at ingress, not in mcp-lens. For verified
attribution from untrusted MCP clients, upstream JSON-aware policy must also
reject or replace the body identity object; header mapping alone is insufficient.

| Attack surface | Current mitigation and residual risk |
| --- | --- |
| SQL injection | SQLx parameterized, compile-time checked queries for persisted data and filters; no untrusted SQL string assembly. Protect database file permissions. |
| Cross-site scripting | Maud escapes dynamic HTML; trusted static CSS/badges are the only raw constants. Relative encoded links, restrictive CSP and no-store on dashboard responses. |
| Denial of service | Bounded downstream calls/connect/probes, bounded database waits at gateway boundaries, SQLite connection pool max and metrics series cap. Tool-call admission is bounded globally and per server, but there is no gateway-wide HTTP connection/session admission limit: enforce ingress concurrency, body/rate limits and supervisor resource budgets. Large traces/queries still require careful operational limits. |
| Log injection and privacy | Structured JSON escapes field content, config summaries redact URL paths/credentials and argument values, malformed TOML diagnostics avoid source text. Downstream messages, user metadata, URLs, server configuration and span attributes can still contain sensitive data. Restrict log/dashboard access and avoid secrets in caller/tool metadata. |
| Untrusted downstreams | Only configure trusted operator-controlled processes/URLs; stdio children run with the gateway user's privileges. HTTP redirects are disabled. Explicit cost annotations are trusted, not independently validated against an LLM provider invoice. |

The Docker image runs as non-root (65532:65532) with a separate data directory. Built-in Host and path routing checks do not provide tenant isolation or prevent an authenticated caller from invoking any tools the downstream exposes; enforce that policy outside the gateway.

<h2 align="center">Known limitations</h2>

- **LLM cost blind spot:** only MCP-level traffic is visible; internal model calls require explicit downstream cost/token annotations. USD-only pricing, Fixed and Duration estimates, trust in supplied annotations.
- **Trace inheritance:** extraction/injection is per `tools/call`; a traceparent on initialize is not inherited. HTTP W3C headers are injected manually; internal downstream networking is not observed. Baggage is checked for valid header value, not a complete W3C baggage grammar.
- **Sampling and trace hierarchy:** sampling below 1.0 can omit spans while cost events remain; external parent span IDs are references only, not persisted unless the gateway observes those spans. Arbitrary cancellation can finish a span without creating a cost event.
- **MCP protocol:** session-aware initialize lifecycle through 2025-11-25; newer stateless discovery/subscription lifecycle and exact byte-for-byte forwarding of unknown extensions are not supported. No aggregated global tool discovery.
- **Tenancy/auth:** tenants schema and default row exist; the gateway uses `default` for all events and does not enforce tenant authorization. Multi-server routing is single-process, not multi-tenant routing. No authentication, TLS or verified caller identity.
- **Server name slugs:** path-unsafe names are rejected on active configuration; historical database rows remain readable and are not renamed.
- **Pricing and telemetry durability:** cost/trace persistence is asynchronous, best-effort; no durable outbox, exactly-once guarantee or independent annotation verification. Cost results can be lost on abrupt termination or permanent sink/export failure. Metrics are process-local and not a billing ledger. There is no gateway-managed exponential backoff for OTLP exports; exporter behavior depends on the SDK.
- **Aggregate range:** per-event amounts remain signed i64 micro-cents; aggregates use checked i128 integer accumulation rather than SQLite integer SUM, and dashboard USD formatting uses integer rounding. For example, two events each costing 9,223,372,036,854,775,807 micro-cents plus one costing 123,456,789 total exactly 18,446,744,073,833,008,403 micro-cents, displayed as $184,467,440,738.33. A total beyond the widened range returns an explicit error, not a clamped or floating-point value. The storage-only readiness probe is independent of aggregate sums.
- **Probes and shutdown:** readiness uses the last initialization probe; unavailable servers are retried on route requests, not continuously monitored. Arbitrary task cancellation may bypass explicit probe close; the shutdown grace covers shared drain rather than a strict whole-process exit budget.
- **Resource and status limits:** global and per-server tool-call limits do not cap sessions or outstanding reverse requests; use ingress limits. Large local trace hierarchies and summary queries may be expensive. A downstream error identical to the gateway timeout code/message/no-data tuple can be classified as a timeout; typed error provenance is not yet implemented.
- **Configuration:** registry/prices are additive, not authoritative deletes. A failed multi-row configuration update can leave previously committed rows; there is no atomic replacement of the entire registry.
- **Release pipeline:** the workflow accepts version-matching release candidates and stable tags, checks commit ancestry and CI, verifies native binaries and checksums, and builds and smoke-tests both container platforms before publishing. The actual candidate workflow and registry artifacts have not yet been verified; do not tag stable v1.0.0 until a candidate on the same commit passes.

<h2 align="center">Upgrading to v1.0.0</h2>

No v0.x releases have been published. v1.0.0 will be the first public release once its release gates pass. The earlier workspace versions describe development milestones, not previously published release binaries. There is no published v0.x upgrade path to choose from. When upgrading an existing source checkout or SQLite database, take a consistent backup of the database and configuration and test the migration using a copy before replacing the running binary. Embedded migrations are applied at startup; a migration error prevents serving.

The CHANGELOG migration entry is:

> Breaking configuration validation: downstream server names must be 1-64 ASCII letters, digits, hyphens or underscores, without a leading hyphen. Rename invalid `[[servers]].name` values (or `MCP_LENS_SERVER_NAME`), update corresponding `[[pricing]].server` entries and client endpoint paths. Historical database rows are preserved; no automatic data rename is performed.

1. Rename invalid `[[servers]].name` values (including names with slash, space, dot or other disallowed characters) to unique slugs.
2. Update every corresponding `[[pricing]].server`.
3. Update `MCP_LENS_SERVER_NAME` if set.
4. Update client URLs from `/mcp/{old_name}` to `/mcp/{new_name}` (or your custom base path).

Historical SQLite rows with non-slug names remain readable and visible in the /servers dashboard. No automatic database rename or deletion is performed. Invalid active config fails fast with a message naming the invalid value, for example `servers.name = "bad/name": expected a slug of 1 to 64 ASCII alphanumeric, hyphen or underscore characters, not beginning with a hyphen`. Stored observations retain their original names. Back up and manage historical rows explicitly instead of rewriting them automatically. After upgrade, verify health, individual downstream readiness, metrics and a representative tool call with its trace and cost event.

<h2 align="center">Development and contribution</h2>

The workspace declares Rust 1.100 as its MSRV (`Cargo.toml`); the exact
development and CI toolchain is pinned to 1.100.1 in
`rust-toolchain.toml`, with rustfmt and Clippy. Older versions and the
1.100.0 patch release are not separately verified by the current CI. All
four crates inherit the workspace Rust version. Use Python 3 for integration
fixtures.

CI resolves no new workspace dependency versions: it fetches the committed
lockfile's dependencies first, then builds, tests and lints with
`--locked --frozen`. Frozen mode also disables network access for Cargo's
dependency resolver; it does not establish bit-for-bit artifact reproducibility.
The fetch and security-tool installation steps need network access, and
advisory checks deliberately refresh their databases. Formatting does not
resolve dependencies and does not accept lock/frozen flags.

From the repository root, run:

```sh
cargo fetch --locked
cargo fmt --all --check
cargo clippy --all-targets --workspace --locked --frozen -- -D warnings
cargo test --workspace --locked --frozen
cargo build --release --workspace --locked --frozen
cargo install cargo-audit --version 0.23.0 --locked
cargo audit --deny warnings
cargo install cargo-deny --version 0.22.3 --locked
cargo deny --locked fetch db index
cargo deny --locked --frozen check
```

The CI workspace test suite runs twice per applicable workflow, with at
least 90 passed tests required independently per run. Native smoke checks,
configuration/endpoint documentation coverage, stability contract, SBOM
and both Linux Docker smoke and security scans are required for review.
The dependency policy in `deny.toml` is enforced by cargo-deny on pushes,
pull requests, and the scheduled security check. See [stability gates](docs/stability-gates.md).

The native release matrix targets x86-64/AArch64 Linux GNU and macOS, with SHA256SUMS for all four binaries. Follow the [release runbook](docs/release-runbook.md) and [withdrawal and rollback guide](docs/rollback.md); do not tag stable until the candidate on the same commit passes the complete verification gate.

Keep changes focused, document behavior and limitations, write deterministic regression tests, and open draft pull requests for human review. See [CONTRIBUTING.md](CONTRIBUTING.md) for development and SQLx metadata regeneration, [VERSIONING.md](VERSIONING.md) for the release policy and [CHANGELOG.md](CHANGELOG.md) for historical changes.

<h2 align="center">Docs</h2>

| Document | Contents |
| --- | --- |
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

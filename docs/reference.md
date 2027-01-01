# Technical reference

Detailed configuration, lifecycle, usage, pricing and operations guidance for [mcp-lens](../README.md). Use the Quick start in the README first.

## Request lifecycle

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

## Repository structure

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

## Installation reference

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

## Environment-only deployment

Without a TOML file, set exactly one of `MCP_LENS_DOWNSTREAM_HTTP` or `MCP_LENS_DOWNSTREAM_COMMAND`. Stdio accepts `MCP_LENS_DOWNSTREAM_ARGS` as a JSON string array; HTTP mode does not use that value. Optionally set `MCP_LENS_SERVER_NAME`, which defaults to `downstream`. Other scalar environment variables in the reference remain available. A legacy transport override combined with more than one TOML server entry (even disabled entries) is rejected. If a single TOML server's name differs from the legacy server name, it is registered as disabled and the legacy server becomes the active route.

A name-only override without a transport override renames the one enabled TOML server if exactly one is enabled and is then slug-validated. With zero or multiple enabled servers, a nonempty name-only override has no routing effect and is not slug-validated. Whitespace-only names are rejected. Zero enabled servers still prevents startup. For multi-server routing, use TOML without legacy transport overrides.

## Routing and pricing reference

Session tokens cannot be reused across different server paths; a sole-server alias shares the same session. `tools/list` lists the selected server only; the gateway does not namespace or aggregate tools. A fresh client session establishes a separate downstream connection with its own initialization negotiation.

Configuration writes are **additive**, not subtractive. Server and pricing entries absent from your TOML remain in SQLite; historical server rows displayed in the dashboard are not automatically activated. Restart to load updated prices; removing a pricing entry from TOML does not delete the stored rate. Manage obsolete persisted configuration explicitly with the gateway stopped and a backup.

The legacy `seed-pricing` subcommand remains available but is deprecated; prefer `[[pricing]]` in TOML. It writes a model to the selected database (use `--tool '*'` for the server-wide default). For example, with the gateway stopped:

```sh
cargo run --locked -p mcp-lens-gateway -- --config mcp-lens.toml seed-pricing \
  --server local-tools --tool '*' --model '{"Fixed":{"cost_micro_cents":100000}}'
```

Prices specified in TOML are upserted at startup and can overwrite a matching stored price. Restart after modifying stored pricing because the gateway loads a cache; there is no live admin configuration endpoint.

## Adding a server and price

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

## Usage examples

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

## Cost attribution reference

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

The request metadata `params._meta.identity` fields take precedence over HTTP headers `X-Caller-Subject`, `X-Caller-Email`, `X-Caller-Role`. Missing or invalid subject becomes `anonymous`; invalid optional caller fields are omitted individually. The subject accepts 1–255 printable nonspace ASCII bytes (including opaque punctuation for identifiers), role accepts 1–128, and email accepts 1–254 with exactly one @ and nonempty local/domain parts. Email is asserted, not verified. These limits apply to the recorded attribution; live forwarding remains unchanged. This is self-asserted attribution, not verified identity. The gateway does not correlate callers to an authenticated user itself.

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

The cost dashboard's **By task** table groups observed calls by caller subject and task ID across sessions and servers in the selected time window. Ranked dashboard breakdowns return at most 100 valid groups, sorted by exact cost descending with a deterministic name tie-break. The totals include all matched rows, including invalid historical group keys, with excluded-invalid and omitted group counts visible. Legacy public storage APIs still return all rows in lexical order. The SQLite top-N query limits result transfer and application memory, not the scan or temporary B-tree, and task breakdown excludes untagged calls. Call detail also shows the provided ID. Reuse the ID consistently for one task, with a stable caller subject; distinct caller subjects are not merged. Metadata is self-asserted and may collide or be spoofed; trusted clients or authenticated ingress must control these fields. A task can cross time ranges, and missing, failed-to-persist, or expired observations make totals partial. No task completion event or exactly-once billing semantics are inferred. Historical calls without task IDs remain readable and are excluded from the task table. Startup applies the append-only 0004 SQLite migration; back up an existing database before upgrading and use that backup if reverting to a binary that predates the migration.

### Tools backed by an LLM

mcp-lens observes the MCP request/response boundary only. It cannot see an embedding model, completion API, summarization call or any other LLM operation that a downstream tool performs inside its implementation. It neither intercepts the tool's HTTP requests to an LLM provider nor infers prompt/completion token counts. Accurate per-token or explicit cost attribution requires the downstream server to participate by reporting trusted counts or a total. Fixed and Duration models are approximations; a Token model without the annotations produces a warning and zero cost. This is a structural limitation, not a promise of future automatic token detection.

## Metrics and probes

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

## Operations reference

### Database and retention

SQLite uses embedded ordered SQLx migrations, WAL journal mode, NORMAL synchronous mode, foreign keys enabled, a five-second busy timeout and five-second pool acquisition timeout. The retained legacy storage partition `default` is internal, not a verified tenant or tenant-isolation boundary. Keep the database on a local writable filesystem, not a network-shared WAL mount. In-memory databases use shared cache and lose data on restart; use file-backed storage in production.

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

## Upgrade guidance

No v0.x releases have been published. v1.0.0 will be the first public release once its release gates pass. The earlier workspace versions describe development milestones, not previously published release binaries. There is no published v0.x upgrade path to choose from. When upgrading an existing source checkout or SQLite database, take a consistent backup of the database and configuration and test the migration using a copy before replacing the running binary. Embedded migrations are applied at startup; a migration error prevents serving.

The CHANGELOG migration entry is:

> Breaking configuration validation: downstream server names must be 1-64 ASCII letters, digits, hyphens or underscores, without a leading hyphen. Rename invalid `[[servers]].name` values (or `MCP_LENS_SERVER_NAME`), update corresponding `[[pricing]].server` entries and client endpoint paths. Historical database rows are preserved; no automatic data rename is performed.

1. Rename invalid `[[servers]].name` values (including names with slash, space, dot or other disallowed characters) to unique slugs.
2. Update every corresponding `[[pricing]].server`.
3. Update `MCP_LENS_SERVER_NAME` if set.
4. Update client URLs from `/mcp/{old_name}` to `/mcp/{new_name}` (or your custom base path).

Historical SQLite rows with non-slug names remain readable and visible in the /servers dashboard. No automatic database rename or deletion is performed. Invalid active config fails fast with a message naming the invalid value, for example `servers.name = "bad/name": expected a slug of 1 to 64 ASCII alphanumeric, hyphen or underscore characters, not beginning with a hyphen`. Stored observations retain their original names. Back up and manage historical rows explicitly instead of rewriting them automatically. After upgrade, verify health, individual downstream readiness, metrics and a representative tool call with its trace and cost event.

## Development and release verification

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
pull requests, and the scheduled security check. See [stability gates](stability-gates.md).

The native release matrix targets x86-64/AArch64 Linux GNU and macOS, with SHA256SUMS for all four binaries. Follow the [release runbook](release-runbook.md) and [withdrawal and rollback guide](rollback.md); do not tag stable until the candidate on the same commit passes the complete verification gate.

Keep changes focused, document behavior and limitations, write deterministic regression tests, and open draft pull requests for human review. See [CONTRIBUTING.md](../CONTRIBUTING.md) for development and SQLx metadata regeneration, [VERSIONING.md](../VERSIONING.md) for the release policy and [CHANGELOG.md](../CHANGELOG.md) for historical changes.

## Security deployment reference

For practical failure testing and verification, see the [test playbook](test-playbook.md), [security checks](security-testing.md), and [MCP compatibility matrix](compatibility-matrix.md). The gateway bounds HTTP/1 header reading and decoded tool results; continue to enforce body size, idle and connection limits at ingress.

Report suspected vulnerabilities privately via the instructions in [SECURITY.md](../SECURITY.md).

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

The boolean `listener.trusted_ingress_acknowledged` (environment: `MCP_LENS_TRUSTED_INGRESS_ACKNOWLEDGED`, default false) acknowledges operator intent only. Non-loopback startup warns whether true or false; it never verifies the controls or enables auth.

TLS terminates at the authenticated reverse proxy. Running mcp-lens on a
non-loopback bind without a TLS-protected ingress is unsupported for
production; do not expose its plaintext listener to clients. A private,
isolated HTTP hop from the TLS proxy to the gateway (including a private
container network) is acceptable.

Deployment recipes:

- [nginx + OAuth2 Proxy with Keycloak OIDC](auth/nginx-oauth2-proxy.md)
- [Caddy forward_auth with a Keycloak OIDC adapter](auth/caddy-oidc.md)
- [Traefik ForwardAuth with a private identity mapping hop](auth/traefik-forward-auth.md)

These authenticate managed clients at ingress, not in mcp-lens. For verified
attribution from untrusted MCP clients, upstream JSON-aware policy must also
reject or replace the body identity object; header mapping alone is insufficient.

| Attack surface | Current mitigation and residual risk |
| --- | --- |
| SQL injection | SQLx parameterized, compile-time checked queries for persisted data and filters; no untrusted SQL string assembly. Protect database file permissions. |
| Cross-site scripting | Maud escapes dynamic HTML; trusted static CSS/badges are the only raw constants. Relative encoded links, restrictive CSP and no-store on dashboard responses. |
| Denial of service | Bounded downstream calls/connect/probes, bounded database waits at gateway boundaries, SQLite connection pool max and metrics series cap. Tool-call admission is bounded globally and per server, but there is no gateway-wide HTTP connection/session admission limit: enforce ingress concurrency, body/rate limits and supervisor resource budgets. Large traces/queries still require careful operational limits. |
| Log injection and privacy | Structured JSON escapes field content, config summaries redact URL paths/credentials and argument values, malformed TOML diagnostics avoid source text. Downstream messages, user metadata, URLs, server configuration and span attributes can still contain sensitive data. Persisted registry metadata redacts executable values and arguments (marker and placeholders/count), stores canonical downstream HTTP origin only, and startup logically scrubs old rows. The servers dashboard exposes only command presence, argument count and origin, not raw command or argv. Live forwarding is unchanged. Old SQLite WAL/journal pages, backups and logs may still contain original values; protect them and rotate exposed credentials. This is not forensic erasure. Restrict log/dashboard access and avoid secrets in caller/tool metadata. |
| Untrusted downstreams | Only configure trusted operator-controlled processes/URLs; stdio children run with the gateway user's privileges. HTTP redirects are disabled. Explicit cost annotations are trusted, not independently validated against an LLM provider invoice. |

The Docker image runs as non-root (65532:65532) with a separate data directory. Built-in Host and path routing checks do not provide tenant isolation or prevent an authenticated caller from invoking any tools the downstream exposes; enforce that policy outside the gateway.

## Full limitation notes

- **LLM cost blind spot:** only MCP-level traffic is visible; internal model calls require explicit downstream cost/token annotations. USD-only pricing, Fixed and Duration estimates, trust in supplied annotations.
- **Trace inheritance:** extraction/injection is per `tools/call`; a traceparent on initialize is not inherited. HTTP W3C headers are injected manually; internal downstream networking is not observed. Baggage is checked for valid header value, not a complete W3C baggage grammar.
- **Sampling and trace hierarchy:** sampling below 1.0 can omit spans while cost events remain; external parent span IDs are references only, not persisted unless the gateway observes those spans. Arbitrary cancellation can finish a span without creating a cost event.
- **MCP protocol:** session-aware initialize lifecycle through 2025-11-25; newer stateless discovery/subscription lifecycle and exact byte-for-byte forwarding of unknown extensions are not supported. No aggregated global tool discovery.
- **Tenancy/auth:** the legacy internal partition `default` remains for storage compatibility and provides neither tenant authorization nor tenant isolation. Multi-server routing is single-process, not multi-tenant routing. No authentication, TLS or verified caller identity.
- **Server name slugs:** path-unsafe names are rejected on active configuration; historical database rows remain readable and are not renamed.
- **Pricing and telemetry durability:** cost/trace persistence is asynchronous, best-effort; no durable outbox, exactly-once guarantee or independent annotation verification. Cost results can be lost on abrupt termination or permanent sink/export failure. Metrics are process-local and not a billing ledger. There is no gateway-managed exponential backoff for OTLP exports; exporter behavior depends on the SDK.
- **Aggregate range:** per-event amounts remain signed i64 micro-cents; aggregates use checked i128 integer accumulation rather than SQLite integer SUM, and dashboard USD formatting uses integer rounding. For example, two events each costing 9,223,372,036,854,775,807 micro-cents plus one costing 123,456,789 total exactly 18,446,744,073,833,008,403 micro-cents, displayed as $184,467,440,738.33. A total beyond the widened range returns an explicit error, not a clamped or floating-point value. The storage-only readiness probe is independent of aggregate sums.
- **Probes and shutdown:** readiness uses the last initialization probe; unavailable servers are retried on route requests, not continuously monitored. Arbitrary task cancellation may bypass explicit probe close; the shutdown grace covers shared drain rather than a strict whole-process exit budget.
- **Resource and status limits:** global and per-server tool-call limits do not cap sessions or outstanding reverse requests; use ingress limits. Large local trace hierarchies and summary queries may be expensive. A downstream error identical to the gateway timeout code/message/no-data tuple can be classified as a timeout; typed error provenance is not yet implemented.
- **Configuration:** registry/prices are additive, not authoritative deletes. A failed multi-row configuration update can leave previously committed rows; there is no atomic replacement of the entire registry.
- **Release pipeline:** the workflow accepts version-matching release candidates and stable tags, checks commit ancestry and CI, verifies native binaries and checksums, and builds and smoke-tests both container platforms before publishing. The actual candidate workflow and registry artifacts have not yet been verified; do not tag stable v1.0.0 until a candidate on the same commit passes.

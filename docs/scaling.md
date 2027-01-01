# Scaling and capacity planning

mcp-lens is a single-process gateway with per-server routes and local SQLite
observations. Capacity depends on the downstream tools, their transport and
session lifecycle, gateway host resources, telemetry rate and SQLite write
contention. The default limits are guardrails, not throughput claims or
service-level guarantees.

## Admission control

Set these positive integers in the normal TOML configuration:

```toml
[limits]
max_inflight = 1024
max_inflight_per_server = 256
```

The equivalent overrides are `MCP_LENS_MAX_INFLIGHT` and
`MCP_LENS_MAX_INFLIGHT_PER_SERVER`; environment overrides TOML. The first
is the total number of concurrently admitted tool calls and the second is
the maximum for any one routed server. A call must satisfy both; when both
are saturated the global-limit reason wins. A per-server limit greater than
the global limit is valid, but cannot raise the effective global capacity.
The limits are configured at startup; restart gracefully to change them.
Choose lower values first when the downstream is resource-constrained.

A new-session POST reaching an already saturated gateway may return HTTP
503 JSON with `error: "admission_rejected"`, `message: "Gateway at capacity"`
and the routed `server_name`. The check is not a reservation for
initialization. A negotiated tool call rejected by admission receives
JSON-RPC `-32004` with message `Gateway at capacity`. No downstream
tool invocation, cost event or tool span is created for these admission
rejections. Negotiated requests may still produce a separate legacy HTTP
request observation; this is not a tool call span or cost event. The existing
shutdown cancellation behavior remains
`-32003`; pre-session POSTs rejected while shutting down return HTTP 503
with error `shutting_down`. Admission decisions are made without waiting for a permit;
clients should use jittered exponential backoff and bounded deadlines.
Do not automatically retry non-idempotent tool calls after an ambiguous
transport error, because the original operation may already have executed.

Tool-call admission is distinct from HTTP connection, session and protocol
mailbox limits. The gateway does not impose a global bound on the number
of persistent MCP sessions, outstanding reverse requests or buffered
protocol traffic. Long-lived SSE connections may consume resources even
at zero active calls. Configure concurrent request/connection/session
limits, body-size limits, rate limits and idle lifetimes at a trusted
reverse proxy; isolate untrusted downstream processes, use supervisor
resource budgets and authenticate every route. See the
[security configuration](../README.md#security).

## Measure before changing capacity

Use a production-like but isolated environment and a representative mix
of tools, downstream latency and payload sizes. Preserve the exact
gateway version, Rust build profile, host CPU/RAM/OS, storage location,
transport mix, configured sampling, limits, test duration and concurrency
for each run. Start with a warm-up, then record steady state and overload
separately. Verify persisted cost-event/span counts after allowing
asynchronous telemetry to drain; do not mistake missing data for zero cost.

Increase concurrency gradually until the downstream, gateway or SQLite
shows sustained pressure. Reduce both admission limits if tail latency
or memory grows while useful throughput stops increasing. A higher limit
can increase work in progress and latency without increasing completed
requests. Approximate required in-flight concurrency from the stable
observed throughput multiplied by mean call latency in seconds; treat
that as an estimate, not a sizing formula for tail latency or overload.

Run measurements with default sampling and with any deliberate lower
sampling setting as distinct scenarios. A lower sampling ratio reduces
trace collection but does not disable cost-event computation. Do not
interpret results from a mock downstream as real provider throughput,
latency or billing accuracy. The [benchmark baseline](load-test-baseline.md)
records the measured test environment and reproducible procedure; re-run
on your own hardware before setting SLOs.

## Observed baseline

On a nine-logical-CPU Linux VM with 9.73 GiB reported RAM and an ext4
virtual disk, the final one-server runs of the local short-call fixture
completed as follows (successful client tool-call latency):

| Concurrent sessions | Calls per session | Calls completed | p95 | Peak gateway RSS |
| ---: | ---: | ---: | ---: | ---: |
| 50 | 20 | 1,000 | 102.304 ms | 39.520 MiB |
| 200 | 10 | 2,000 | 444.862 ms | 68.211 MiB |
| 500 | 5 | 2,500 | 1,212.247 ms | 116.230 MiB |

All final runs had zero planned-call errors and zero admission rejections;
all expected spans and cost events were persisted. The client sustained up
to 500 simultaneous HTTP tool requests, but the sampled gateway active-call
peak for that run was 47, not 500. The fixture is so short that 100 ms
Prometheus sampling misses brief admissions. Do not infer a hard hardware
ceiling or a guaranteed 500-user SLO from these runs. The admission cap
itself is separately tested with simultaneous hanging tools and low limits.

The substantial tail-latency increase and modest throughput decline at
higher concurrency identify an operating point worth investigating, not a
proven root cause: HTTP/client scheduling, process-per-session stdio overhead
and SQLite writes all contribute. SQLite permits only one writer and the
legacy HTTP request observation is persisted on the response path.
The two-server comparison did not materially reduce the tail latency.
For latency-sensitive tools, start below the high-load point, measure with
real downstream latency and sustained traffic, and set limits against a
chosen error/latency budget. The [full baseline](load-test-baseline.md)
includes actual timings, RSS scope, cleanup observations, raw CSV, and
environment caveats.

## Monitor and respond

Scrape `/metrics` through trusted ingress. Example PromQL queries (choose
window and thresholds appropriate for your traffic):

```promql
sum(mcp_lens_inflight_requests)
sum by (server, reason) (rate(mcp_lens_admission_rejected_total[5m]))
sum by (server, status) (rate(mcp_lens_tool_calls_total[5m]))
histogram_quantile(0.95,
  sum by (server, le) (rate(mcp_lens_request_duration_seconds_bucket[5m])))
sum by (server) (rate(mcp_lens_cost_micro_cents_total[5m]))
```

Track completed calls, admission rejections, p50/p95/p99 latency, timeouts,
CPU, resident memory, open sessions/connections, SQLite size, WAL growth
and persistence/export warnings. Admission rejections are counted separately
from tool completions, and readiness does not imply spare admission capacity.
`/readyz` reports per-server probe state, but a failed enabled downstream
does not automatically make otherwise initialized gateway readiness fail.
Alert on individual unavailable servers as well as overall health. The
tool-metric label-pair cap groups excess cardinality into the reserved
`server="<overflow>",tool="<overflow>"` pair (formerly `_other`); ordinary
server and tool labels are unchanged.
Metrics are process-local and reset on restart, not a durable cost or
audit ledger.

## Storage and scale-out boundaries

SQLite uses WAL with NORMAL synchronous mode, five-second busy and pool
acquisition timeouts, bounded batch retention and transactional writes.
The default connection pool maximum is eight. More connections do not
increase SQLite's single-writer concurrency; measure write contention and
dashboard read latency before increasing the pool. Use a local durable
filesystem with adequate capacity and I/O headroom. Keep a tested, consistent
backup and configure retention for the measured event rate. Never mount
one SQLite WAL database across independently running replicas on shared
network storage.

Each gateway process owns its local sessions, per-server downstream clients,
admission counters and registry/pricing caches. Do not assume replicas
share MCP sessions, cost data or readiness state. For multiple instances
use separate local databases, route a session consistently to the same
instance (including the bare alias when used), and drain active sessions
before replacing an instance. Aggregate metrics/traces in a trusted
monitoring backend if necessary, while accounting for replica labels
and process restarts. This is operational partitioning; the gateway
does not implement session migration, shared-state clustering, tenant
authorization or a distributed admission limit. If a downstream has a
global capacity budget, partition that budget across replicas and enforce
it at the upstream policy layer. Do not describe multiple replicas as
a highly available stateful service without testing failure and recovery.

## Implementation references

- [Operations admission state and constructor](../crates/mcp-lens-core/src/operations.rs#L77-L98): one process-wide watch state, with a global active count and an ordered map keyed by server name.
- [Atomic admission and release](../crates/mcp-lens-core/src/operations.rs#L100-L116), [admission decision](../crates/mcp-lens-core/src/operations.rs#L162-L209): both limits and shutdown state are checked in the same synchronous mutation; the RAII guard releases both counts on drop.
- [Pre-session HTTP gate](../crates/mcp-lens-gateway/src/routing.rs#L302-L331) and [negotiated tool-call gate](../crates/mcp-lens-core/src/protocol.rs#L293-L318): capacity errors precede cost and tool-span creation.
- [Downstream actor mailbox](../crates/mcp-lens-core/src/protocol.rs#L148) (64 entries) and [per-route local session manager](../crates/mcp-lens-core/src/protocol.rs#L709-L721): session and transport state remain independent.
- [SQLite pool setup](../crates/mcp-lens-storage-sqlite/src/lib.rs#L50-L77): WAL, busy and acquire timeouts, and configured max connections.
- [Gateway startup wiring](../crates/mcp-lens-gateway/src/main.rs#L297-L300): one Operations instance shared by every enabled route.

The [README operations section](../README.md#operations) explains the
shutdown grace period and additional bounded finalization.

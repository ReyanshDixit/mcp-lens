# Operations guide

Start with the [README](../README.md), the [authentication recipes](auth/nginx-oauth2-proxy.md)
and the [scaling guide](scaling.md). Assign an actual operator before
accepting production traffic.

## What mcp-lens does and does not promise

mcp-lens routes session-aware MCP calls, records observed costs and trace
context, and exposes local operational indicators. The operator owns the
runtime, storage, access control, monitoring, backups and incident response.

This self-hosted project does not offer a hosted service, contractual SLA,
guaranteed response or remediation time, or a 24/7 security operations center
or on-call team. A successful tool response is not proof that its asynchronous
cost event or sampled span was persisted/exported. Costs are estimates or
downstream assertions, and caller metadata is not independently authenticated.
The default tenant does not provide tenant access isolation. Use TLS and
authenticated policy enforcement outside the gateway.

## How to monitor mcp-lens

Scrape private `/metrics`; poll both `/healthz` and `/readyz` from a trusted
monitoring network. Do not expose these endpoints to untrusted clients. For
the default local listener:

```sh
curl --fail --silent --show-error http://127.0.0.1:8080/healthz
curl --silent --show-error http://127.0.0.1:8080/readyz
curl --fail --silent --show-error http://127.0.0.1:8080/metrics
```

Readiness is HTTP 200 when gateway initialization/admission, registry loading
and the bounded default-tenant storage probe pass. Failed enabled downstreams
appear in `failed_checks` and per-server statuses without necessarily changing
HTTP 200 to 503. Inspect them or use separately authorized non-mutating probes.
Liveness is not storage or downstream health; readiness is not spare capacity.

| Metric | Type and labels | Interpretation |
| --- | --- | --- |
| `mcp_lens_tool_calls_total` | Counter; `server`, `tool`, `status` | Completed observed calls, `ok`, `error`, `timeout`; rejects counted separately. |
| `mcp_lens_cost_micro_cents_total` | Counter; `server`, `tool` | Observed cost, 100,000,000 micro-cents = USD 1. |
| `mcp_lens_request_duration_seconds` | Histogram; `server`, `tool`; `le` on buckets | Tool-call latency in seconds; use `_bucket`, `_sum`, `_count`. |
| `mcp_lens_inflight_requests` | Gauge; no metric labels | Admitted concurrent tool calls across the process. |
| `mcp_lens_admission_rejected_total` | Counter; `server`, `reason` | `global_limit`, `per_server_limit`, `shutting_down`. |
| `mcp_lens_storage_errors_total` | Counter; `operation` | Terminal error or canceled/timed-out storage operation, not individual retries. |
| `mcp_lens_retention_runs_total` | Counter; `status` | One scheduled pass outcome, `success` or `error` (including timeout). |
| `mcp_lens_otlp_export_failures_total` | Counter; no metric labels | Terminal failed OpenTelemetry exporter batch invocations, not individual spans or SDK retries. |

Storage labels are bounded to known operations: `record_cost_event`,
`refresh_pricing`, `record_request_span`, `request_summary`, `metrics_summary`,
`get_cost_event`, `seed_pricing`, `list_cost_events`, `cost_summary_by_server`,
`cost_summary_by_tool`, `cost_summary_by_caller`, `cost_timeseries`, `get_tenant`,
`register_server`, `list_servers`, `recent_spans`, `span_by_trace_id`,
`record_spans`, `retain_before`. Successful retries do not count as failures.
The metric does not include raw pool accesses, pre-start failures before the
metrics endpoint serves, or in-memory pricing lookups. Inspect startup logs.

Retention is disabled at zero days, so inactivity then is expected.
A pass interrupted by intentional shutdown before its outcome is recorded
is not counted as a failed scheduled run. A failed pass may already have committed some batches. OTLP export failures
do not count SQLite span failures, exporter construction errors,
flush/shutdown errors, drops before the exporter, or partial-success responses
that the SDK logs as warnings but returns as success. Review logs separately.
Counters reset on restart, tool-label series are capped and excess grouped
into the reserved `server="<overflow>",tool="<overflow>"` pair (formerly
`_other`); missing tool series do not prove absence of failures.

Example PromQL (scope to your gateway targets and retain instance labels):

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

Use the dashboard for UTC ranges and persistent per-call investigations.
Do not reconstruct durable billing totals from process counters. Monitor CPU,
memory, connections, DB/WAL size, free blocks and inodes using the host/container
monitoring stack. These are not native mcp-lens metrics. Scrape node exporter
separately for the optional filesystem alert. Replicas do not share sessions,
limits or SQLite state.

## Log-based debugging

Set `[observability] log_format = "json"` (override
`MCP_LENS_LOG_FORMAT=json`) and collect stdout/stderr. Restrict log access
and retention. The JSON formatter includes timestamp, level, target and
`fields.message`. Actual context:

- `fields.server_name`, `span.server_name` or a matching `spans[]` element:
  routed server, where present.
- `span.name = "mcp_tool_call"` carries `trace_id`, `span_id` and
  `tool_call_id`. Descendant logs may contain these in the span list.
  Cost-sink errors may carry `fields.tool_call_id` directly.
- `span.name = "mcp_route"` carries routed server on accepted HTTP completion
  records; `fields.method` and `fields.status` describe HTTP. HTTP 200
  is not proof of a successful JSON-RPC tool call.
- Tool names and details appear in some event fields, e.g. pricing warnings.
  Startup, lifecycle, rejected routes and batched exporter messages may not
  carry per-call context.

Save a restricted local JSON-lines snapshot as `gateway.jsonl`. Queries
tolerate absent spans and skip malformed/non-JSON lines:

```sh
jq -Rrc 'fromjson? | select(.level == "WARN" or .level == "ERROR") | {timestamp,level,target,message:.fields.message,server:(.fields.server_name // .span.server_name // null)}' gateway.jsonl

jq -Rrc --arg server "local-tools" 'fromjson? | select(.fields.server_name == $server or .span.server_name == $server or any(.spans[]?; .server_name == $server)) | {timestamp,level,message:.fields.message,status:.fields.status}' gateway.jsonl

jq -Rrc --arg id "REPLACE_WITH_TOOL_CALL_ID" 'fromjson? | select(.fields.tool_call_id == $id or .span.tool_call_id == $id or any(.spans[]?; .tool_call_id == $id)) | {timestamp,level,message:.fields.message,target}' gateway.jsonl

jq -Rrc --arg trace "REPLACE_WITH_TRACE_ID" 'fromjson? | select(.fields.trace_id == $trace or .span.trace_id == $trace or any(.spans[]?; .trace_id == $trace)) | {timestamp,level,target,message:.fields.message}' gateway.jsonl
```

Filter before sharing; selected messages can still be sensitive. Never publish
authorization headers, session IDs, config arguments, caller identities,
database rows or private trace attributes. Compare UTC time, route and call
ID with the dashboard, downstream and collector logs. A `cost sink timed out`
or `cost sink rejected event` warning means observation failure even if the
tool succeeded. Look separately for `retention failed`, `retention pass timed out`,
startup/migration failures and SDK exporter errors.

## Weekly 30-minute security review

The designated operator should keep a private dated checklist. Run longer
scans/remediation separately; this is a 30-minute review, not a guarantee
that security work fits in half an hour.

| Minutes | Checklist |
| --- | --- |
| 0-5 | Verify running version and CI for its commit; check private vulnerability inbox, new advisories and escalation ownership. |
| 5-10 | Run the weekly review script, review open issues and human-authored/Dependabot PRs, RustSec/cargo-deny reports and dependency/toolchain changes; scrutinize exceptions. |
| 10-15 | Review image scan, SBOM, ZAP report and release artifact/digest evidence; record skipped scans as missing evidence, not PASS. |
| 15-20 | Review previous-week storage, export, retention, admission, error/latency and readiness alerts; investigate repeated warnings and anomalous access. |
| 20-25 | Check TLS expiry/renewal, auth and caller-identity policy, ingress limits, restricted DB/config access, free space, latest backup and restoration test date. |
| 25-30 | Record findings, severity, owner, due date and next step; report vulnerabilities privately, redact ordinary bug reports; schedule follow-up checks. |

Pre-run the repository's strict checks as needed:

```sh
cargo audit --deny warnings
cargo fetch --locked
cargo deny --locked fetch db index
cargo deny --locked --frozen check
```

Run `bash scripts/weekly-review.sh` for the read-only audit, dependency-policy,
GitHub issue/Dependabot and public advisory summary. Review human-authored
PRs and private reports yourself. See [security testing](security-testing.md) for the exact local image scan,
XSS/raw HTTP regressions and passive ZAP baseline. Verify the private-reporting
control in repository settings if ownership/settings change. Do not delay
urgent security or operational incidents until the weekly review.

## Alerting baseline

See the [alerting setup](alerting/README.md), [Prometheus alert rules](alerting/prometheus-rules.yml) and [runbooks](runbooks/README.md). Rules are starting points,
not SLOs. Tune against measured traffic and downstream budgets. Configure jobs `mcp-lens` (metrics) and `mcp-lens-readiness` (blackbox HTTP
probe) independently; the optional
node exporter job `mcp-lens-node` must select the mount holding SQLite.
Check rules with `promtool check rules docs/alerting/prometheus-rules.yml`
and `promtool test rules docs/alerting/prometheus-rules.test.yml` before reload and verify alert and resolved notifications
using a disposable target, not intentional production interruption.

| Alert | Starting condition |
| --- | --- |
| McpLensReadinessDown | Metrics scrape or HTTP readiness probe fails continuously for 2 min. |
| McpLensHighErrorRate | Completed error + timeout rate > 5% over 5 min per server, nonzero traffic. |
| McpLensHighP95Latency | Approximate p95 > 2 s over 5 min per server, nonzero traffic. |
| McpLensAdmissionRejections | Any increase over 5 min per server/reason. |
| McpLensStorageErrors | Any increase over 5 min per operation. |
| McpLensOtlpExportFailures | Any increase over 5 min per gateway instance. |
| McpLensRetentionJobFailed | Any retention error increase over 5 min per gateway instance. |
| McpLensDiskUsageHigh | Optional: filesystem used > 85% (available-capacity basis), for 10 min. |

Group by alert name and instance; preserve server, operation or reason when
available. Deliver only to approved operator channels. Suppress expected
shutdown-capacity signals during documented maintenance for that instance only.
A stopped target, missing series, zero traffic and insufficient samples are not
proof of health. Ratios/histograms may be absent without traffic. Monitor
individual downstream probe states even when readiness is 200.

## Escalation and incident response

1. Acknowledge if responsible; record UTC times, version/instance, affected
   downstreams, impact and observations. Follow the matching runbook.
2. For suspected compromise, disclosure or unsafe access, isolate the affected
   ingress and gateway as appropriate. Preserve restricted logs and consistent
   backups; rotate affected credentials through their actual owner.
3. For outages contact the deployment owner/on-call rotation, if one exists,
   and the downstream/storage/collector/network owner as necessary. Verify
   recovery with approved non-mutating checks.
4. Follow [rollback.md](rollback.md) and [release-runbook.md](release-runbook.md)
   for binary/schema decisions. Never move/delete tags or destructively
   modify a live database.
5. Report project vulnerabilities privately via [SECURITY.md](../SECURITY.md).
   Report ordinary bugs with redacted reproduction and exact version. There
   is no guaranteed project response or remediation deadline; deployment
   containment remains the operator's responsibility.
6. Complete the [incident template](incident-template.md) with evidence,
   resolution, residual impact and follow-up owners. An alert resolving
   does not restore previously lost observations.

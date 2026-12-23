# Prometheus alerting and Grafana

This example uses the gateway's existing Prometheus /metrics endpoint
and optional external probes. It does not expose metrics publicly or add
an Alertmanager, Grafana server, or node exporter to mcp-lens itself.

## Configure scraping

Load [prometheus-rules.yml](prometheus-rules.yml) via Prometheus
rule_files. The rules and [Grafana dashboard](grafana-dashboard.json)
use the scrape job name mcp-lens. Adjust the targets for your deployment,
and if you use different job names, update both the rules and dashboard.
For a local installation with Prometheus on the same host:

```yaml
global:
  scrape_interval: 30s
  evaluation_interval: 30s
rule_files:
  - /etc/prometheus/prometheus-rules.yml
scrape_configs:
  - job_name: mcp-lens
    metrics_path: /metrics
    static_configs:
      - targets: ['127.0.0.1:8080']
  - job_name: mcp-lens-readiness
    metrics_path: /probe
    params:
      module: [mcp_lens_ready]
    static_configs:
      - targets: ['http://127.0.0.1:8080/readyz']
    relabel_configs:
      - source_labels: [__address__]
        target_label: __param_target
      - source_labels: [__param_target]
        target_label: instance
      - target_label: __address__
        replacement: '127.0.0.1:9115'
```

The second job requires a separately installed Prometheus Blackbox exporter
listening at the shown address. In its configuration, define:

```yaml
modules:
  mcp_lens_ready:
    prober: http
    timeout: 5s
    http:
      method: GET
      valid_status_codes: [200]
      follow_redirects: false
      preferred_ip_protocol: ip4
```

This verifies the gateway's actual /readyz HTTP status, not just
whether /metrics responds. If Prometheus or the Blackbox exporter runs
in a different network namespace, replace loopback addresses with the
reachable protected targets. The probe's Host header must be allowed by
the gateway's configured listener and MCP_LENS_ALLOWED_HOSTS;
configure the correct internal DNS/authority rather than weakening Host
validation. Use the existing authenticated TLS ingress where appropriate,
and keep /metrics and the probe endpoint restricted to authorized
monitoring systems. See the [authentication recipes](../auth/) for
deployment guidance.

/readyz can return HTTP 200 while an individual downstream is marked
unavailable in the JSON response. The readiness alert does not claim
per-downstream health, and up only means Prometheus could scrape the
target. Observe failed calls and inspect the readiness JSON for server
details.

Configure Alertmanager separately, including notification destinations,
silences, and escalation policy. This repository contains no operator-
specific contact details or notification credentials.

## Alert semantics

| Alert | Condition | Severity |
| --- | --- | --- |
| [McpLensReadinessDown](../runbooks/McpLensReadinessDown.md) | Gateway scrape fails or readiness probe fails continuously for 2 minutes | Critical |
| [McpLensHighErrorRate](../runbooks/McpLensHighErrorRate.md) | Per-instance, per-server errors and timeouts exceed 5% of completed calls in 5 minutes, with positive call volume | Warning |
| [McpLensHighP95Latency](../runbooks/McpLensHighP95Latency.md) | Per-instance, per-server histogram p95 estimate exceeds 2 seconds over 5 minutes, with positive call volume | Warning |
| [McpLensAdmissionRejections](../runbooks/McpLensAdmissionRejections.md) | Admission rejection counter increases in 5 minutes, by instance, server and reason | Warning |
| [McpLensStorageErrors](../runbooks/McpLensStorageErrors.md) | Storage error counter increases in 5 minutes, by instance and operation | Warning |
| [McpLensOtlpExportFailures](../runbooks/McpLensOtlpExportFailures.md) | OTLP export failure counter increases in 5 minutes, by instance | Warning |
| [McpLensRetentionJobFailed](../runbooks/McpLensRetentionJobFailed.md) | Retention run counter with status error increases in 5 minutes, by instance | Warning |
| [McpLensDiskUsageHigh](../runbooks/McpLensDiskUsageHigh.md) | Optional external filesystem available capacity below 15% for 10 minutes | Warning |

The *_total counters and classic histogram buckets are cumulative;
rate() and increase() account for observed resets. At least two
scraped samples are needed to estimate a rate or increase. A counter
created by its first error between scrapes may begin with a nonzero
sample, and the increase cannot be reconstructed without an earlier
observed sample. Missing metrics, removed targets and failed exporter
scrapes can also remove time series; absence is not evidence of health.
Monitor the Prometheus/Blackbox and target inventory independently.
No traffic produces no high-error-rate or p95 alert; at very low traffic,
one error or a slow observation may legitimately exceed the threshold.
The histogram quantile is a bucket-interpolated estimate, not an exact
sample percentile. No additional hold time is imposed on the five-minute
window rules.

False and true alert examples are exercised by
[prometheus-rules.test.yml](prometheus-rules.test.yml). Validate locally
with the installed Prometheus promtool:

```sh
promtool check rules docs/alerting/prometheus-rules.yml
promtool test rules docs/alerting/prometheus-rules.test.yml
```

## Optional disk exporter

The gateway does not expose disk-capacity metrics. The disk alert is
inactive unless Prometheus scrapes an external node exporter under the
job name mcp-lens-node. For example, add a private scrape job for the
host that actually stores the SQLite database:

```yaml
- job_name: mcp-lens-node
  static_configs:
    - targets: ['127.0.0.1:9100']
```

The example matches filesystem mountpoints /data or
/var/lib/mcp-lens. Change the mountpoint regex to the actual host
mount containing the database volume (including / if applicable).
For container volumes, use the containing host filesystem mountpoint,
not necessarily the path inside the container. The rule excludes
common temporary/pseudo/container overlay filesystems and zero-size
filesystems; review these filters for your storage topology. It uses
node_filesystem_avail_bytes and node_filesystem_size_bytes to alert
on capacity available to ordinary users, not on the SQLite file's logical
size. Do not treat absent node exporter metrics as available disk space.

## Import the Grafana dashboard

In Grafana, select **Dashboards > New > Import**, upload
[grafana-dashboard.json](grafana-dashboard.json), and select your
Prometheus datasource when prompted. Its placeholder UID is
${DS_PROMETHEUS}; no account-specific datasource ID is hard-coded.
The panels show tool-call rate by server and status, USD cost rate by
server, p50/p95/p99 server latency, in-flight calls by instance, admission
rejections by server and reason, storage errors by operation and
retention runs by status. Rates use a rolling five-minute window and
are converted to per-minute units where indicated. Costs are converted
from integer micro-cents using 100,000,000 micro-cents per USD.
Observations from multiple gateway instances are combined where the
panel groups by server or status instead of instance; the admission
and storage alerts retain instance labels for diagnosis.

The datasource and scrape target must be configured by the operator.
Import does not start Grafana, expose the gateway, or apply any alert
configuration automatically.

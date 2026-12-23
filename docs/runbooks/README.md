# Alert runbook index

These runbooks correspond to the [Prometheus rules](../alerting/prometheus-rules.yml).
Thresholds are starting points; modify the rule and its runbook together.
The deployment owner is responsible for monitoring and response.

| Alert | Severity | Investigate |
| --- | --- | --- |
| [McpLensReadinessDown](McpLensReadinessDown.md) | Critical | Unreachable scrape or readiness probe. |
| [McpLensHighErrorRate](McpLensHighErrorRate.md) | Warning | Completed tool errors/timeouts. |
| [McpLensHighP95Latency](McpLensHighP95Latency.md) | Warning | High approximate tail latency. |
| [McpLensAdmissionRejections](McpLensAdmissionRejections.md) | Warning | Capacity or shutdown rejections. |
| [McpLensStorageErrors](McpLensStorageErrors.md) | Warning | Terminal or canceled storage operations. |
| [McpLensOtlpExportFailures](McpLensOtlpExportFailures.md) | Warning | Failed OTLP batch exports. |
| [McpLensRetentionJobFailed](McpLensRetentionJobFailed.md) | Warning | Failed retention pass. |
| [McpLensDiskUsageHigh](McpLensDiskUsageHigh.md) | Warning (optional) | External node-exporter filesystem capacity. |

Use the [operations guide](../operations.md) for monitoring and structured
log queries. Record significant events in the [incident template](../incident-template.md).
Do not collect or share raw secrets, caller data, or private traces.

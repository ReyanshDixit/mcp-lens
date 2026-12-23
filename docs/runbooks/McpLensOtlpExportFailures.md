# McpLensOtlpExportFailures

## What this means

**Trigger:** warning; any increase in `mcp_lens_otlp_export_failures_total`
over 5 minutes, grouped by `job`, `instance`. Counts terminal failed OTLP
exporter batch calls, not individual spans or SDK internal retries.

## First 3 debugging steps

1. Check effective `observability.otlp_endpoint` and overrides
   `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` / `OTEL_EXPORTER_OTLP_ENDPOINT`.
   Redact URL credentials and header values.
2. Query `increase(mcp_lens_otlp_export_failures_total[5m])`.
   Inspect SDK/exporter and collector logs for TLS, DNS, HTTP errors,
   auth failures, throttling and backpressure.
3. Check collector reachability through trusted monitoring and verify the
   OTLP HTTP/protobuf endpoint supports traces. Do not probe arbitrary
   external collectors without authorization.
   Separate OTLP failures from local SQLite span persistence; inspect
   `record_spans` errors and dashboard independently. The failure counter
   excludes startup/flush/shutdown errors, queue drops and partial-success
   responses the SDK logs as WARN but reports as success.

## Mitigate

Restore collector/network/TLS/auth configuration through the responsible
owner. Reduce telemetry load deliberately if needed; lower sampling
changes coverage and does not disable cost computation. Gateway retries
are SDK-dependent; do not assume an exactly-once export or replay guarantee.

## Known false positives

- Collector maintenance, intentionally disabled test collector, or sandbox fault injection may produce expected failures. Confirm delivery and deployment expectations rather than interpreting every alert as a production outage.

## When to escalate

With sampling enabled, send an approved non-mutating fixture/tool call and
verify its correlated trace arrives at the intended collector. Confirm no
further failed batches over a representative window. Report potential
missing spans to the deployment/collector owner; local SQLite observations
may still exist. Record residual impact in the
[incident template](../incident-template.md).

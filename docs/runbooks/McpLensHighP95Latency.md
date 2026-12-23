# McpLensHighP95Latency

## What this means

**Trigger:** warning; estimated p95 duration above 2 seconds over 5 minutes
with positive completed-call rate, grouped by `job`, `instance`, `server`.
Histogram estimates are approximate, especially at low volume.

## First 3 debugging steps

1. Check request volume, inflight count, error/timeout rate and admission
   rejections. A retry storm can worsen latency.
   ```promql
   histogram_quantile(0.95, sum by (instance, server, tool, le) (rate(mcp_lens_request_duration_seconds_bucket[5m])))
   mcp_lens_inflight_requests
   ```
2. Compare call details and downstream timing, recent workload changes,
   CPU/memory, process/session count, DB contention, and network latency.
3. Check configured downstream deadlines and per-server/global limits.
   Review [measured load baseline](../load-test-baseline.md) for methodology,
   not a throughput guarantee for your environment.

## Mitigate

- Reduce concurrency or rate to the affected downstream; prioritize
  critical routes at ingress. Scale/repair the actual bottleneck.
- Adjust limits only from measurements; avoid raising timeouts or
  pool size blindly. Keep session stickiness and use separate databases
  for independent replicas.

## Known false positives

- Sparse samples, histogram interpolation, planned long-running tools, or changed tool mix can raise the estimate without a new regression. Confirm sample volume and per-tool timing.

## When to escalate

Confirm p95 recovery on representative nonzero traffic and no elevated
error/rejection rate, then compare resource usage. Escalate persistent
tail latency to gateway/downstream owners. Record changes and follow-up
tests in the [incident template](../incident-template.md).

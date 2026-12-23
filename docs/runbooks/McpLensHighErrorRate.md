# McpLensHighErrorRate

## What this means

**Trigger:** warning; error plus timeout rate is greater than 5% of completed
tool-call rate over 5 minutes, with nonzero traffic, scoped by
`job`, `instance` and `server`. Admission rejections are separate.

## First 3 debugging steps

1. Confirm call volume and split errors/timeouts by tool and server:
   ```promql
   sum by (instance, server, tool, status) (rate(mcp_lens_tool_calls_total[5m]))
   ```
   At low volume, one error can exceed the threshold.
2. Check the corresponding dashboard time range, call detail and trace ID.
   Inspect correlated gateway/downstream logs. HTTP 200 can carry JSON-RPC
   errors or tool results with `isError`.
3. Check upstream availability, credential/transport changes and timeout
   configuration. Gateway timeout is `-32001`. Forced cancellation during
   shutdown is `-32003`. Review maintenance context and distinguish
   downstream application failure from lost cost/trace observations.

## Mitigate

- Isolate or reduce load to the failing server as appropriate; preserve
  healthy routes. Coordinate downstream fixes with its owner.
- Correct invalid configuration after review; use the
  [rollback guide](../rollback.md) for a regression. Avoid blind retries
  of non-idempotent requests or extending timeouts without capacity review.

## Known false positives

- A small call count can exceed 5% after one error. Expected shutdown cancellation or deliberate fixture failures can contribute; distinguish these from production impact.

## When to escalate

Confirm nonzero successful completed traffic, sustained error/timeout rate
below threshold, and representative tool results. Check storage and trace
observations separately. Escalate persistent/user-impacting errors to
deployment/downstream owners. Record impact in the
[incident template](../incident-template.md).

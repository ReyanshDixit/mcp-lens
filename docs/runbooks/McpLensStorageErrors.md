# McpLensStorageErrors

## What this means

**Trigger:** warning; any increase in `mcp_lens_storage_errors_total` over
5 minutes, grouped by `job`, `instance`, `operation`. Includes terminal
errors and canceled/timed-out storage futures, not successful retries.

## First 3 debugging steps

1. Identify failing operation:
   ```promql
   sum by (instance, operation) (increase(mcp_lens_storage_errors_total[5m]))
   ```
2. Check readiness `storage_reachable`, gateway WARN/ERROR logs and
   dashboard time range. Cost-sink/exporter persistence can fail after
   a successful tool response.
3. Inspect actual configured local DB path and permissions, free space
   and inodes, WAL growth, SQLite busy/locked errors and competing writers.
   Run `df -h ACTUAL_DB_DIRECTORY` and `df -i ACTUAL_DB_DIRECTORY`.
   Check shutdown timing; cancellations may be expected during maintenance.
   Inspect startup/migration logs separately: a process that fails startup
   may never expose the storage metric.

## Mitigate

- For low space, follow [McpLensDiskUsageHigh](McpLensDiskUsageHigh.md);
  for retention failures, follow [McpLensRetentionJobFailed](McpLensRetentionJobFailed.md).
- Reduce write contention and expensive reads, confirm one local volume
  per gateway, and repair permissions with least privilege.
- If corruption is suspected, stop affected writes and preserve a consistent
  backup. Inspect/restore a copy using the [rollback guide](../rollback.md).
  Never delete active DB/WAL/SHM files or run destructive repair on live data.

## Known false positives

- Expected shutdown cancellation or intentional fault tests can increment terminal-operation errors. Compare maintenance timing and operation label; do not dismiss a failed write merely because traffic succeeded.

## When to escalate

Require healthy storage readiness and successful representative writes/reads.
Check cost/trace continuity; lost best-effort observations cannot be
guaranteed recoverable. Escalate corruption, data loss, or persistent
write failures promptly to the storage/deployment owner. Record in the
[incident template](../incident-template.md).

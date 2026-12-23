# McpLensRetentionJobFailed

## What this means

**Trigger:** warning; any increase of
`mcp_lens_retention_runs_total{status="error"}` over 5 minutes, grouped
by `job`, `instance`. A failed pass can include timeout or clock error.

## First 3 debugging steps

1. Query `increase(mcp_lens_retention_runs_total{status="error"}[5m])`.
   Look for `retention failed` or `retention pass timed out` logs.
   Check storage errors with operation `retain_before`, disk/inodes, WAL
   growth and concurrent writes.
2. Check `storage.retention_days` and `storage.retention_check_interval_secs`.
   Default retention is 30 days, checks hourly. Zero days disables the
   worker; no increments are expected then. A pass interrupted by
   intentional shutdown before completion is not counted as a failed run.
3. Each pass has a bounded deadline; already committed batches remain
   deleted despite later failure. Verify UTC clock and backup status.
   Deletion frees reusable pages, not guaranteed filesystem bytes.

## Mitigate

Address storage contention, disk space, permissions or clock issue.
Tune retention and interval to policy and measured event volume; do not
disable retention merely to silence alerts. Never manually delete active
SQLite DB/WAL/SHM files or purge data without authorization and a valid
backup. Follow [McpLensStorageErrors](McpLensStorageErrors.md) and
[McpLensDiskUsageHigh](McpLensDiskUsageHigh.md) when appropriate.

## Known false positives

- Deliberate fault tests or an authorized temporary storage outage can explain a failed pass. Zero-day disabled retention should not produce failure increments; intentional shutdown interruption may not count.

## When to escalate

At the next configured pass, check `status="success"` increases and no
new error, plus batch logs, storage growth and retained range; an idle
five-minute alert window is not evidence of a recovered hourly job.
Escalate persistent failures or inability to meet retention policy to
storage/deployment owner. Record evidence and any policy change in the
[incident template](../incident-template.md).

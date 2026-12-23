# McpLensDiskUsageHigh

## What this means

**Trigger:** optional warning; used capacity (one minus available bytes
divided by positive filesystem size) exceeds 85% for 10 minutes.
External node exporter job `mcp-lens-node`, example mountpoints
`/data` or `/var/lib/mcp-lens`. Set selector to the real host DB mount.
The rule excludes tmpfs, devtmpfs, overlay and squashfs filesystems.

## First 3 debugging steps

1. Verify the alert's device, instance, filesystem and mountpoint match the
   volume holding this deployment's actual `storage.db_path`.
2. On the trusted host, substitute the actual mounted data directory:
   ```sh
   df -h /var/lib/mcp-lens
   df -i /var/lib/mcp-lens
   du -sh /var/lib/mcp-lens
   ```
3. Check recent event volume, DB/WAL growth, retention success, backups
   and unrelated data consuming the same filesystem. Distinguish reclaimable
   free SQLite pages from space returned to the filesystem.

## Mitigate

Expand underlying storage or reduce avoidable external disk usage via
approved operator policy. Limit incoming traffic if approaching exhaustion.
Ensure valid, consistent backup and retention policy. Never delete active
SQLite database/WAL/SHM files, force unsafe checkpoint/compaction, or remove
the data volume. Plan maintenance and validated restore/compaction
offline if needed.

## Known false positives

- The wrong example mountpoint, a nearly full unrelated volume, or stale node-exporter metadata can trigger misattribution. Confirm actual database filesystem; reserved blocks affect available-capacity percentage.

## When to escalate

Confirm correct mount has safe free blocks/inodes, storage writes and
readiness succeed, retention runs and the disk alert resolves. Ensure
backups remain intact. Escalate imminent exhaustion to the storage/host
owner promptly; record impact and recovery in the
[incident template](../incident-template.md).

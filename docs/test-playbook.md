# Production test playbook

These tests exercise the release gateway and its storage on disposable
local resources. They complement the existing unit, integration, smoke and
stability gates. They are not a promise that the gateway survives every
production failure or provides exactly-once billing.

## Contents

- [Prerequisites and full verification](#prerequisites-and-full-verification)
- [Fault injection](#fault-injection)
- [Cache validation and SQLite concurrency](#cache-validation-and-sqlite-concurrency)
- [Crash recovery and WAL](#crash-recovery-and-wal)
- [Schema upgrade](#schema-upgrade)
- [Security and compatibility](#security-and-compatibility)
- [Continuous integration](#continuous-integration)
- [Adding a failure test](#adding-a-failure-test)

## Prerequisites and full verification

Run from a clean source checkout using the pinned Rust toolchain, Python 3
and a writable temporary directory on a local filesystem. Process signal
and permission tests use Unix semantics; use Linux for the complete
playbook. Docker, cargo-audit, cargo-deny and Trivy are needed for the
corresponding security checks. Docker-dependent scans are explicitly
reported as skipped when unavailable.

```sh
cargo fetch --locked
cargo fmt --all --check
cargo clippy --all-targets --workspace --locked --frozen -- -D warnings
cargo test --all --locked --frozen
cargo test --all --locked --frozen
cargo audit --deny warnings
cargo deny check
```

Use fresh temporary databases and loopback listeners only. Never send
SIGKILL to a production process or weaken real database permissions.
Fixtures contain no user or production data. The narrow fault tests own
all child processes and use bounded waits; do not run live fault injection
against a production downstream.

## Fault injection

```sh
cargo test -p mcp-lens-gateway --test fault_injection --locked -- --nocapture
cargo test -p mcp-lens-gateway --test fault_injection --locked -- --list
# Substitute the exact test name printed by --list:
cargo test -p mcp-lens-gateway --test fault_injection --locked stdio_child_crash_mid_call_returns_without_hanging -- --exact --nocapture
```

| Failure | Expected observation | What it does not prove |
| --- | --- | --- |
| Stdio child dies during a five-second call | Wait for fixture's entered-call PID marker, kill only that child, receive a bounded JSON-RPC transport error; one mock cost event with Error status and one error span. | Does not automatically restart a crashed downstream or prove arbitrary child-process recovery. |
| Two gateway instances contend for one local WAL database | 50 concurrent real calls per process, distinct routed server identity, a held SQLite write transaction while both observe work, exactly 100 unique committed cost events and correlated spans. | Not a supported shared-state cluster or network-shared WAL deployment. A busy timeout may absorb contention without a retry; the storage retry unit test separately exercises retry logic. |
| Read-only database parent | Startup fails nonzero, names `storage.db_path`, and creates no database elsewhere. Run without root privilege (root can bypass Unix mode bits). | Does not simulate disk-full, inode exhaustion, or remote filesystem behavior. |
| Invalid JSON, numeric method, oversized numeric ID and long unknown method | Rejected with HTTP 4xx or JSON-RPC error, not server panic or tool observations. | Unknown notifications lack a request ID: JSON-RPC requires no response to a notification, so an accepted HTTP 202 with no reply is valid in addition to strict decoder rejection. |
| Oversized downstream tool result | Default 10 MiB serialized result boundary, real 11 MiB stdio response rejected explicitly with JSON-RPC `-32005`; recorded as one error, no truncated success. Small-limit tests also exercise both stdio and HTTP. | Checked after transport decoding; not a raw-wire memory bound. rmcp separately limits raw response bodies, SSE events and stdio lines. A larger raw message may fail at the transport layer before the configured result check. |
| Incomplete HTTP headers (slowloris) | Real TCP connection sends a partial header, deadline configured to 100 ms; connection closes or returns 408 while /healthz remains responsive. | Header deadline is not a request-body deadline or a global TCP/session admission cap. Use authenticated ingress body, rate and connection limits. |
| Clock change | Paused Tokio timer advances by one hour before a subsequent actual tool call. Cost latency and epoch timestamp correlate to the emitted span and the fixed cost remains non-negative. A separate fixed-wall-anchor test verifies monotonic span completion and cancellation durations. | Advancing Tokio time is not changing the system wall clock; no host clock mutation or privileged time adjustment is performed. |

Two exposed limits:

- `[limits].max_payload_bytes`, default 10,485,760 bytes; override
  `MCP_LENS_MAX_PAYLOAD_BYTES`. The exact serialized downstream tool result
  is checked using a bounded counting writer without allocating a second
  full result buffer. The protocol envelope and SSE framing are separate.
- `[timeout].http_header_ms`, default 30,000 ms; override
  `MCP_LENS_HTTP_HEADER_TIMEOUT_MS`. Applied by Hyper's HTTP/1 header timer
  for the first and subsequent requests on a connection; not a timeout on
  long-lived SSE responses. The gateway was already HTTP/1 at its listener.

Span creation anchors an epoch wall timestamp at start, then computes end
from elapsed monotonic time rather than a second wall-clock read. A
backward wall clock adjustment cannot create a negative tool-call duration.
This also keeps elapsed cost attribution consistent with the span.

## Cache validation and SQLite concurrency

```sh
cargo test -p mcp-lens-gateway --test cache_validation --locked -- --nocapture
cargo test -p mcp-lens-gateway --test fault_injection --locked contention::two_gateway_processes_share_wal_and_preserve_100_concurrent_cost_events -- --exact --nocapture
```

The cache test uses distinct pools on one temporary WAL file. A real
unpriced invocation produces one zero-cost event. A committed row becomes
visible to a separate reader immediately, but a running pricing snapshot
does not change until its explicit refresh. Direct SQL insertion and update
followed by refresh produce actual calls with costs 0, 123 and 456
micro-cents. There is no permanent memoization of the synthetic zero model
inside the attributor. Administrators must refresh/restart after changes;
a second process has its own cache. This does not imply linearizable
cross-process configuration or automatic hot reload.

The contention test is intentionally a local fault scenario, not guidance
to operate multiple independent gateway replicas against one shared
network file. See [scaling](scaling.md#storage-and-scale-out-boundaries).

## Crash recovery and WAL

```sh
cargo test -p mcp-lens-gateway --test crash_recovery --locked -- --nocapture
```

A real gateway with file-backed SQLite completes and durably records the
first 50 of 100 planned tool calls. A gate in a local HTTP fixture confirms
the other 50 are in progress before the owned gateway receives SIGKILL.
Restart against the exact same file; verify the already committed records,
trace correlation and `PRAGMA integrity_check`. Calls still in flight at
the crash are not durable events; their loss is expected and counted, not
a success acknowledgement or an exactly-once ledger guarantee. The
verified run reported: `100 planned, 50 committed preserved, 50 entered
unfinished absent, integrity_check=ok, checkpoint=0 busy/0 remaining`. No
external service or child PID is killed.

The test checks that the live WAL is nonempty before the crash and checks a clean restart. A
graceful shutdown releases connections; SQLite can checkpoint/remove
`-wal` and `-shm` files itself. An explicit independent
`PRAGMA wal_checkpoint(TRUNCATE)` after all gateway connections are closed
must return no busy readers, no remaining log frames and no remaining
checkpoint work. WAL files may legitimately remain while other connections
or readers are active. This test is not a hardware power-loss guarantee:
SQLite synchronous NORMAL and asynchronous telemetry have their documented
loss boundaries. Back up with SQLite's consistent backup mechanism, not
by copying an active database file alone.

## Schema upgrade

```sh
cargo test -p mcp-lens-gateway --test upgrade_path --locked -- --nocapture
```

No historical release tag was available at the test baseline. The original
migration files were found in the actual history and preserved byte for byte
with their SQLx migration checksums. The first scenario constructs a
database at the original first-two-migration prefix, inserts preexisting
cost/span data and lets the current binary apply the third migration. This
simulates an interrupted deployment, not an invented published release.
The second constructs the complete historical schema and legacy
non-slug server, pricing and cost rows. On current gateway startup,
`/servers` shows the escaped historical server name, old cost data stays
queryable, and there is no migration checksum error or crash. Active
configuration still requires slugs, and no automatic data rename occurs.

When upgrading a real deployment, back up and test migration on a copy,
verify integrity, row counts and dashboard data, and keep the previous
binary and recovery procedure. A successful forward migration does not
promise a compatible downgrade. Do not edit an applied migration.

## Security and compatibility

See [security testing](security-testing.md) for scanner policy, exact
commands, skips and limitations, and [compatibility matrix](compatibility-matrix.md)
for verified MCP transports and manual client checks. Real-client and
external server results are distinct from the synthetic local fixtures.
Never use public live services for fault or vulnerability probing.

```sh
bash scripts/security-checks.sh
```

The script distinguishes PASS, FAIL, WARN and SKIP, and reports actual
test or scan failures with a nonzero exit. A skip is not a clean scan.
Review the ZAP/Trivy reports before publishing an image.

## Continuous integration

The normal rust/audit/deny/doc coverage/SBOM/Docker workflows remain
unchanged. The additional jobs run independently:

- `fault-injection`: explicit integration suite on pushes and PRs.
- `cache-and-crash`: cache, crash recovery and upgrade tests on pushes
  and PRs.
- `security-checks`: main pushes only; builds an isolated local image,
  runs the scanner suite and uploads reports. External vulnerability
  databases and ZAP's heavier image are intentionally not downloaded
  for every PR. Local Rust regression tests and the existing mandatory
  PR audit, deny and native Docker/Trivy gates still run on every PR.

All use the lockfile; build/test operations use frozen mode after locked
fetch. The new jobs have bounded execution times and do not change the
dependencies or trigger conditions of existing jobs.

## Adding a failure test

1. State the specific failure mode and the observable invariant. Choose a
   unit test for arithmetic or a real integration boundary for a process,
   transport, database or shutdown failure.
2. Create isolated fixtures using a temporary directory, ephemeral port,
   deterministic timestamps and a known protocol version. Never require
   real credentials or production endpoints for automated tests.
3. Synchronize the failure with an observable barrier, marker, state
   transition or persisted query. Avoid relying on elapsed sleeps to
   guess that a call or write has entered.
4. Assert the error code/status and exact changes in durable events/spans,
   or their absence, including uniqueness and bounded completion where
   applicable. Keep fixture events distinct from real observations.
5. Ensure cleanup on failure; release held transactions, close connections,
   terminate only owned processes and drain/reap them.
6. Run the individual test, then the full suite twice, and update the
   relevant playbook/compatibility/security documentation. Report
   untested conditions or skipped tools honestly; do not lower a safety
   gate to make CI appear green.

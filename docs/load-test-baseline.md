# Load test baseline

Measured on 2026-12-23 UTC from an optimized Task 5 gateway build,
using the load driver in [scripts/load-test](../scripts/load-test/README.md).
The source started from main commit
`7fd67e1fb6835ebda8fc8d27babfce082b0d5637` with the Task 5 runtime changes
(admission limit configuration, global/per-server accounting, metrics and
routing integration) applied in the working tree. The release executable
used for every final measured run had SHA-256:

```text
064a16c701ba36137ed84c51ee8ae5af829d4ca735fc3fbfb8c84d925b8c9ac9
```

The executable was built using the project's pinned Rust 1.100.1 toolchain
with the locked dependency graph. The later global-only compatibility constructor adjustment and its regression
test do not change the shared two-limit gateway startup path used by these
runs. This is evidence for the measured executable and fixture,
not a claim that every future build has the same performance.

## Hardware and workload

| Attribute | Observed |
| --- | --- |
| Kernel and architecture | Linux 6.18.64, SMP, x86_64 (kernel build Fri Nov 20 00:21:14 UTC 2026) |
| CPU model, reported by /proc/cpuinfo | AMD EPYC 9V74 80-Core Processor |
| Logical CPU visibility and process affinity | 9 / 9 |
| /proc/meminfo MemTotal | 10,206,448 KiB (approximately 9.73 GiB) |
| Database filesystem | ext4 on virtual block device /dev/vdb, not tmpfs |
| Physical disk type | Unknown; lsblk could not inspect /sys/dev/block in this environment |
| cgroup memory, CPU and PID quotas | Unavailable through the expected cgroup v2 files; not inferred from visible memory or CPU count |
| Client | Python HTTPX 0.28.1, async loopback HTTP |
| Downstream | Existing multi_server_stdio.py, one stdio child per session |
| Storage and telemetry | Fresh file-backed SQLite, full span sampling, local OTLP receiver; fixed 1 micro-cent per successful tool call |
| Limits | Default 1,024 global and 256 per downstream server concurrent admitted tools/call requests |

A separate direct warm-stdio fixture probe, invoked as
`python3 scripts/load-test/fixture_latency.py`, made 10 warmup calls and
100 measured calls. Direct pipe round-trip latency was p50 0.023 ms,
p95 0.040 ms, maximum 0.207 ms. This measures this fixture under isolated
conditions, not the latency of arbitrary production MCP tools under load.

## Reproduction

After building the release binary, run each scenario sequentially from
the repository root. If a separate Cargo target directory is used,
export CARGO_TARGET_DIR first. No provider credentials or external MCP
services are required.

```sh
bash scripts/load-test/load-test.sh --sessions 50 --calls 20 --duration 30s --output /tmp/load-50.json
bash scripts/load-test/load-test.sh --sessions 200 --calls 10 --duration 30s --output /tmp/load-200.json
bash scripts/load-test/load-test.sh --sessions 500 --calls 5 --duration 30s --output /tmp/load-500.json
bash scripts/load-test/load-test.sh --sessions 500 --calls 5 --duration 30s --servers 2 --output /tmp/load-500-two-servers.json
python3 scripts/load-test/analyze.py /tmp/load-50.json /tmp/load-200.json /tmp/load-500.json /tmp/load-500-two-servers.json --output /tmp/load-baseline.csv
```

The 30-second workload deadline begins before session initialization and
excludes gateway startup and post-workload cleanup. Calls are sequential
within each session, concurrent across sessions. Each accepted session
is kept open until the whole workload completes. The driver verifies
successful JSON-RPC results, then closes sessions, sends SIGTERM, waits
for shutdown, and checks exact persisted costs and spans. The revised
cleanup uses at most 64 simultaneous DELETE requests, a 10-second
per-request timeout and a 20-second overall deadline (outside the load
measurement).

## Final measured runs

All four final driver invocations exited 0. All planned calls were
attempted, all succeeded, and every successful call corresponded to
one persisted cost event, one persisted span and exactly one micro-cent.
All gateways exited 0. No cost or span loss was observed in these runs.

| Sessions x calls/session | Servers | Successful/planned | Workload seconds | Client peak in-flight calls | Sampled gateway peak | Metric samples | Admission rejections | Peak SQLite footprint MiB (main/WAL/SHM) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 50 x 20 | 1 | 1000/1000 | 2.136 | 50 | 0 | 22 | 0 | 6.560 |
| 200 x 10 | 1 | 2000/2000 | 5.424 | 200 | 2 | 55 | 0 | 25.830 |
| 500 x 5 | 1 | 2500/2500 | 9.653 | 500 | 47 | 104 | 0 | 24.539 |
| 500 x 5 | 2 | 2500/2500 | 9.903 | 500 | 2 | 107 | 0 | 26.275 |

The following CSV is the actual analyzer output for those runs, in the same
order as the table (the final row is the two-server comparison). RSS is
peak sampled gateway process memory in MiB, excluding fixture child
processes. DB size is the final main SQLite file size in MiB.

```csv
timestamp,concurrent_sessions,concurrent_calls,p50_ms,p95_ms,p99_ms,errors,rss_mb,db_size_mb
2026-12-23T10:41:12+00:00,50,50,82.896,102.304,115.581,0,39.52,1.082
2026-12-23T10:41:15+00:00,200,200,382.059,444.862,464.927,0,68.211,2.098
2026-12-23T10:41:22+00:00,500,500,1114.809,1212.247,1292.993,0,116.23,2.629
2026-12-23T10:41:36+00:00,500,500,1083.058,1191.789,1228.328,0,118.801,2.633
```

## First attempt and observed breakpoint

An earlier run of the same executable used a 5-second overall session
cleanup deadline and no independent gateway gauge sampling. The initial
50 x 20 and 200 x 10 runs passed (1,000/1,000 and 2,000/2,000 calls).
The initial 500 x 5 run returned driver exit 1 because the aggregate DELETE
cleanup exceeded that deadline. Importantly, all 2,500 tool calls succeeded,
all 2,500 cost events and spans persisted, gateway exit code was 0, and the
tool-call workload took 8.940 seconds. Its p50/p95/p99 were
1043.518/1202.249/1233.081 ms, sampled RSS 121.586 MiB, final DB 2.621 MiB.
The cleanup deadline failure is retained here, not reported as an overload
rejection or silently discarded. After explicitly increasing and bounding
cleanup fanout, the consistently sampled final runs above all passed.

The 256 limit is for **admitted active tool calls per server**, not 256
open sessions. Five hundred clients can have requests outstanding in the
client/network stack while far fewer requests are executing at the
gateway simultaneously. The default single-server 500-session scenario
recorded no admission rejections. The gateway gauge was polled roughly
every 100 ms and captures a lower bound on the true peak; the extremely
short fixture calls may complete between samples (including the zero
sampled peak in the smallest scenario). The client-observed peak and
gateway gauge must not be equated. No tool-call admission saturation, OOM
or persistence-loss breakpoint was reached by these specific workloads.
The dedicated admission-control tests exercise rejection deterministically.

Latency increased significantly from the smallest to the largest run,
with p95 rising from about 102 ms to 1.21 s, while the fixture itself is
sub-millisecond in isolation. This indicates queueing and end-to-end
contention in the combined client, runtime, subprocess and persistence
path, rather than a measured downstream service slowdown. The two-server
comparison is a single measurement, not evidence of a reliable scaling
improvement. Larger or longer-duration tools can reach the admission
limits much sooner. Production capacity planning should measure the
actual downstream mix, rate, storage media, exporter, authentication,
TLS, and CPU/memory quotas, and repeat measurements before choosing
limits or defining an SLO.

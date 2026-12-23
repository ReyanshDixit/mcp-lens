# MCP gateway load test

The driver starts its own loopback-only gateway, a local OTLP collector and
a fresh file-backed SQLite database. It reuses the existing
`multi_server_stdio.py` fixture (no external MCP provider, network service or
billing API). Every run operates on an isolated temporary directory, waits
for readiness, then opens independent Streamable HTTP MCP sessions.

## Run

Requirements: a built gateway release binary, Linux for process RSS and
hardware sampling, Python 3.11+ and HTTPX. Install HTTPX in an isolated
virtual environment if necessary:

```sh
python3 -m venv /tmp/mcp-lens-load-venv
. /tmp/mcp-lens-load-venv/bin/activate
python3 -m pip install 'httpx==0.28.1'
cargo build --release --locked --package mcp-lens-gateway
bash scripts/load-test/load-test.sh --sessions 50 --calls 20 --duration 30s
```

Optional arguments:

- `--binary PATH`: use a specific release gateway executable (default:
  `target/release/mcp-lens-gateway`, honoring `CARGO_TARGET_DIR` when set).
- `--output PATH`: retain the complete JSON record at the selected path.
  The default is a newly created temporary results directory; the driver
  prints the path. The driver also prints one CSV row and header.
- `--work-dir PATH`: parent directory for the temporary database and logs
  (default: source checkout). Choose a representative disk-backed filesystem
  for persistence measurements instead of a memory-backed /tmp.
- `--servers N`: round-robin sessions across N independent stdio downstream
  fixtures. Default 1; use multiple servers only as a separately labelled
  comparison.
- `--duration 30s`: maximum workload time, covering MCP initialization and
  tool calls. This is a fixed-count run with a deadline, not a fixed-rate
  generator. It can finish sooner. Startup readiness, bounded cleanup,
  shutdown drain and database verification are outside that deadline.

To combine completed results into a CSV:

```sh
python3 scripts/load-test/analyze.py /tmp/load-50.json /tmp/load-200.json \
  /tmp/load-500.json --output /tmp/load-baseline.csv
```

## What it measures

N session initialization tasks start concurrently. After the initialization
barrier, each accepted session sends M sequential `tools/call` requests
while the other sessions run concurrently. All initialized sessions remain
open until the workload finishes, so early cleanup cannot mask capacity
limits. Every successful response must match its JSON-RPC request ID and
fixture tool content. The workload uses one fixed micro-cent per call,
full span sampling and a local no-op OTLP receiver that accepts exports.

The JSON records requested sessions, sessions initialized, calls planned
(N times M), attempted calls, successful calls, rejected sessions, failed
calls, calls not attempted, all recorded error details and the exact
gateway exit code. The run fails if any planned call is unsuccessful,
initialization or cleanup failed, the gateway cannot shut down normally,
or SQLite does not contain exactly one successful cost event and one span
per planned call. The error count is **planned calls minus successful
calls**, so a rejected session or cancelled call cannot make an incomplete
run look successful. On failure the JSON includes a bounded gateway log
tail, useful for diagnosing timeouts, overload and process/resource limits.

The CSV has the requested fields:

| Column | Meaning |
| --- | --- |
| timestamp | Start time in UTC. |
| concurrent_sessions | Configured number of simultaneous MCP sessions, including any that fail initialization. |
| concurrent_calls | Observed peak in-flight client tool requests; the JSON separately records configured calls per session. |
| p50_ms, p95_ms, p99_ms | Nearest-rank percentiles of successful tool-call round trips, measured from the client using a monotonic clock. Initialization is excluded. |
| errors | Exact planned minus successful tool calls. |
| rss_mb | Peak sampled gateway-process RSS in MiB, not the HTTP client or child-process tree. Includes initialization, workload and shutdown. |
| db_size_mb | Final main SQLite file size in MiB after process shutdown; JSON also records peak main/WAL/SHM footprint. |

If no call succeeds, latency fields are empty in CSV (null in JSON), not
zero. Resource sampling occurs every 50 ms, and RSS is unavailable on
systems without a readable Linux process status interface. The JSON also records the sampled gateway peak in-flight requests, the
number of independent approximately 100 ms gateway metric samples, and the
last observed cumulative admission rejection counter. It captures uname, CPU model and affinity, memory totals, visible cgroup
limits, filesystem and available disk-device information; a virtual
filesystem may hide physical disk media.

## Interpretation

These results are a workload-specific baseline, not production capacity
or a broad latency SLO. Measurements include loopback HTTP, session lookup,
local stdio subprocess dispatch, tracing and persistence overhead, plus the
local Python fixture. Real downstream tools, separate hosts, sustained
arrival rates, TLS and authentication can change the result. Report
hardware and binary revision with every comparison. Avoid concurrent builds
or unrelated load while measuring. A single-server run at 500 sessions
may exceed the gateway's default per-server admitted-call capacity if
enough requests actually overlap inside the gateway; open sessions and
client-outstanding requests are not the admission gauge. Report the error
counts, rather than increasing limits silently. A separately labelled
multi-server run can show whether capacity improves when spread over
independent downstreams.

To independently measure 100 warm direct fixture calls, run
`python3 scripts/load-test/fixture_latency.py`.

See [load-test-baseline.md](../../docs/load-test-baseline.md) for recorded
runs and the observed breakpoint.

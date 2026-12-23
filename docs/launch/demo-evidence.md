# Synthetic MCP gateway demo: actual execution evidence

**This is a synthetic workload, not a provider invoice or actual model usage.**
All prices are intentionally arbitrary fixed rates configured for local Python fixtures. No external model/provider API, payment, customer data, or live user identity is involved. Identity is self-asserted demo metadata; the three MCP routes have independent wire sessions. The experiment shares one explicitly supplied trace, not one shared MCP session.

## Reproduce

From the repository root with the pinned toolchain and Python 3.8 or later:

```sh
cargo build --locked -p mcp-lens-gateway
python3 docs/launch/run-demo.py --binary target/debug/mcp-lens-gateway
```

To keep the real dashboard running for recording, add `--hold`; the runner prints the live Summary URL and actual call detail URL, then waits for Enter before sending SIGTERM. To retain actual response snapshots, add `--capture-dir /path/to/new/synthetic-capture` (must be a new directory). The runner creates fresh temporary databases, dynamic loopback ports and a local OTLP receiver; no network service outside the host is contacted during the demo. It verifies responses, exact stored records, correlated spans, metrics and dashboard status, and cleans up both gateway processes. A failed assertion returns nonzero. The example config's paths are relative to the repository root.

## Observed build and run

- Checked source commit: [24b0c80357bb688517c5c858637eaf6ca035b522](https://github.com/ReyanshDixit/mcp-lens/tree/24b0c80357bb688517c5c858637eaf6ca035b522).
- Rust: `rustc 1.100.1 (20ddd0171 2026-11-25)`.
- `cargo build --locked -p mcp-lens-gateway`: exit 0, unoptimized debug profile finished in 1m 51s.
- The verification environment used a separate Cargo target directory, so the actual invocation was:

```sh
python3 docs/launch/run-demo.py --binary ../task10-target/debug/mcp-lens-gateway --capture-dir ../task10-demo-capture
```

Exit 0; `mcp-lens-gateway 1.0.0`; accepted event timestamps 2026-12-23T12:43:51.210+00:00 through 2026-12-23T12:43:51.338+00:00. All captures below came from the real local process. UUIDs, generated span IDs, timestamps, exporter byte counts and timings can differ on subsequent runs.

## Exact observed totals

| Configured downstream/tool | Actual successful calls | Synthetic fixed micro-cents per call | Persisted micro-cents | Displayed USD |
| --- | ---: | ---: | ---: | ---: |
| `lookup` | 5 | 20,000,000 | 100,000,000 | $1.00 |
| `extract` | 8 | 125,000,000 | 1,000,000,000 | $10.00 |
| `summarize` | 1 | 3,000,000,000 | 3,000,000,000 | $30.00 |
| Total | 14 | | 4,100,000,000 | $41.00 |

One USD is 100,000,000 micro-cents. Every downstream was initialized independently and returned its advertised fixture tool; each tool call returned the expected fixture text. The runner submitted 14 successful calls and observed 14 distinct persisted call IDs, all with status `ok`, cost source `pricing_model`, synthetic subject `synthetic-agent`, role `demo`. Exactly 14 sampled tool spans were persisted with status `ok` and the matching trace/span pair and `mcp.tool.call.id`, `server.name`, and `mcp.tool.name` attributes.

### Trace and cost rows

- Trace ID explicitly supplied on each tool call: `4bf92f3577b34da6a3ce929d0e0e4736`.
- External parent span ID: `00f067aa0ba902b7` (not generated or persisted by this gateway).
- The inspected detail page displays the external-parent note and links to all calls in the common trace.

| Server/tool | Actual call UUID | Actual span ID | Micro-cents | Status |
| --- | --- | --- | ---: | --- |
| lookup/lookup | `9fff50d9-a638-43a2-bd2e-30034d51e376` | `62272b319e2218cd` | 20,000,000 | ok |
| lookup/lookup | `c824031f-38a3-4487-a36a-db812a17e4a6` | `2e20e0d31376faac` | 20,000,000 | ok |
| lookup/lookup | `9c342198-426e-4963-b634-92c724af237d` | `8ab8b73e8eec3a38` | 20,000,000 | ok |
| lookup/lookup | `abb12b6c-2ca8-4bb5-909a-41250558c739` | `a3ac1f9b8a7f3621` | 20,000,000 | ok |
| lookup/lookup | `2ad3b3be-97c6-4411-a900-ceb4ec3706b5` | `efb80252eb77b3d1` | 20,000,000 | ok |
| extract/extract | `10cc3c73-7cc4-4cba-9e5c-38267499eeca` | `fde2c1834561e96c` | 125,000,000 | ok |
| extract/extract | `dd5ea551-1cec-453e-8d76-c17d7a967e37` | `ee44d1756f196528` | 125,000,000 | ok |
| extract/extract | `98f5f139-2c82-48e0-8b4d-12bdb128b8f5` | `467383be76a7c1b9` | 125,000,000 | ok |
| extract/extract | `c883d039-e5a0-4d88-95ba-3efa03b1a62f` | `aeb6346aece75064` | 125,000,000 | ok |
| extract/extract | `b2737723-c838-4fbd-8313-d33bbae647b1` | `c7b055de3f4ce93f` | 125,000,000 | ok |
| extract/extract | `7dfd1ee9-1e6c-4916-866b-48cd19051556` | `829e91e3ca36bdd6` | 125,000,000 | ok |
| extract/extract | `eff5687e-3787-4fbd-8e1d-7a6bac436f0e` | `3351c76b18a8228a` | 125,000,000 | ok |
| extract/extract | `3f61affd-3cd2-4e98-b851-51633e24eb3c` | `51dc044912f0be34` | 125,000,000 | ok |
| summarize/summarize | `5229cec4-7635-409e-8803-29dc19736525` | `9098889fe1f72a60` | 3,000,000,000 | ok |

## Actual HTTP and metrics checks

Liveness and readiness returned HTTP 200. All three downstream readiness states were `up`. The following checked pages returned:

| Route | HTTP status | Observed content |
| --- | ---: | --- |
| `/` | 200 | Total calls; $41.00 |
| `/calls/5229cec4-7635-409e-8803-29dc19736525` | 200 | Trace ID; external parent note; $30.00 |
| `/calls?trace=4bf92f3577b34da6a3ce929d0e0e4736` | 200 | Showing 1-14 of 14 calls; summarize |
| `/cost` | 200 | $41.00; lookup, extract, summarize |
| `/servers` | 200 | lookup, extract, summarize |

The actual Prometheus response included these exact lines:

```text
mcp_lens_inflight_requests 0
mcp_lens_tool_calls_total{server="lookup",tool="lookup",status="ok"} 5
mcp_lens_cost_micro_cents_total{server="lookup",tool="lookup"} 100000000
mcp_lens_tool_calls_total{server="extract",tool="extract",status="ok"} 8
mcp_lens_cost_micro_cents_total{server="extract",tool="extract"} 1000000000
mcp_lens_tool_calls_total{server="summarize",tool="summarize",status="ok"} 1
mcp_lens_cost_micro_cents_total{server="summarize",tool="summarize"} 3000000000
```

The local OTLP HTTP receiver accepted one nonempty trace payload (4839 bytes). Graceful SIGTERM exit: 0. The temporary SQLite database and gateway log were cleaned up; captured response HTML, metrics and JSON contain only synthetic test data. No actual user activity or provider costs were measured.

## Stock example smoke and limitation

A separate fresh database and gateway using the committed `mcp-lens.example.toml` verified readiness, MCP initialize and a direct `tools/call` of `echo`: returned `echo`, persisted exactly 100,000 micro-cents ($0.001) with status `ok`, and exited 0 on SIGTERM. The stock `cost_stdio.py` fixture did not return a normal advertised tools array on `tools/list`; this was observed by the smoke check (AssertionError), and its source has no dedicated `tools/list` response. The three-server demo instead uses the existing `multi_server_stdio.py` fixture, which implements both list and call. Do not present the stock example as a feature-complete discovery fixture.

This execution establishes that the source-built gateway recorded and displayed the synthetic observations. It is not a stable release, benchmark, uptime claim, a production deployment, an exactly-once billing ledger, or evidence of any provider's actual charges.

# X launch thread draft

**Hold:** Use only after verifying stable v1.0.0 and the quick start. Each numbered block is one post; publish manually and omit this note. Follow [X authenticity rules](https://help.x.com/en/rules-and-policies/authenticity): no coordinated amplification or repetitive links. Suggested weekday 9 AM PT / 10:30 PM IST in PST (9:30 PM IST in PDT). Attach the real synthetic screenshot `docs/screenshots/after-summary.png` to post 1 (alt text: summary dashboard with call and cost charts), `after-call-detail.png` to post 3 (alt text: call details with trace hierarchy), and `after-cost.png` to post 4 if helpful; use only reviewed released-build imagery and disclose synthetic data.

1. I maintain mcp-lens, a self-hosted Rust gateway for MCP tool calls. It links traces, errors, latency and cost events so you can inspect what actually happened between an agent and its tools. https://github.com/ReyanshDixit/mcp-lens

2. The gateway accepts Streamable HTTP and routes sessions to stdio or HTTP downstream servers. You can inspect multiple MCP servers in one place without moving your tools into a new hosting platform.

3. A failing tool call is easier to investigate when the trace and cost event share an invocation ID. mcp-lens records that correlation so you can follow one call instead of stitching logs together.

4. Cost is only as good as the inputs. A tool can report actual usage or cost. Otherwise, configured pricing can give an estimate. mcp-lens can't infer hidden token usage and isn't a billing ledger.

5. Observations stay in SQLite you operate. The dashboard is served by the gateway; OpenTelemetry lets you export sampled spans to your collector. No hosted control plane required.

6. One boundary I kept explicit: the gateway isn't your auth layer. Put authentication and TLS at ingress, and treat caller metadata as asserted, not verified.

7. I’d like feedback from teams running several MCP servers: when a tool call goes wrong, what's missing from your current view? The repo has a source quick start and the architecture notes. https://github.com/ReyanshDixit/mcp-lens

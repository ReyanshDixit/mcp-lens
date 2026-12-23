# mcp-lens v1.0.0: 60-second product demo

**Operator notes (not spoken or published):** Hold until the stable tag and public release are verified, the released binary passes the documented demo, and the owner approves recording/publication. The owner records the video manually. Capture your actual local gateway and dashboard; do not generate a fake product screenshot. Use the repository's synthetic [demo-fixture.toml](demo-fixture.toml) and [run-demo.py](run-demo.py) and review [demo evidence](demo-evidence.md) first. If the run does not produce the expected values below, do not record until the discrepancy is understood and the script updated. Do not use real customer data, credentials, internal tool outputs, private paths, tokens, or live session IDs. Use a clean local browser profile, hide notifications and bookmarks, and inspect every frame.

## Before recording

1. Build or install the verified stable gateway according to the README.
2. From the repository root run `cargo build --locked -p mcp-lens-gateway`, then `python3 docs/launch/run-demo.py --binary target/debug/mcp-lens-gateway --hold`. Open the live Summary URL printed by the script; it remains running until Enter. For an installed verified binary, pass its absolute path instead. The tested source run and exact evidence are in [demo-evidence.md](demo-evidence.md). It comprises three distinct MCP sessions, one per configured stdio route, and 14 tool invocations in a single *demonstration workload*, not one MCP wire session. The SQLite data must be from the actual demo run, not a fabricated screenshot or the separate 50-row screenshot fixture.
3. Confirm that the dashboard Summary shows 14 calls and exactly $41.00 in cost; the three server costs should be $1.00, $10.00 and $30.00. Record only synthetic values verified from the running gateway. Confirm the detail page displays an observed call and correlated local span. Wait for asynchronous writes and span export if required by the demo instructions.
4. Have the browser open to the actual local dashboard Summary. Zoom for clear, readable charts and numbers. Preview a selected call detail and the Cost page; keep a second tab available for the GitHub quick start. Use a clean 16:9 desktop capture, and add plain captions with no motion clutter. Keep the label "Synthetic demo, not customer spend" visible whenever cost figures are on screen.

## Recording timeline

| Time | On-screen action and text | Voiceover |
| --- | --- | --- |
| 0–5 s | Opening card over the actual Summary. Show `$41.00`, then title: "Where did this MCP cost come from?" Lower third: "Synthetic demo, not customer spend." | "Imagine this forty-one-dollar MCP workload. Which tool cost the most?" |
| 5–15 s | Show Summary. Point to total calls (14), total cost ($41.00), and top tool/server rows. Draw attention to the calls and cost charts if shown by the released build. Overlay: "14 calls / 3 routes / 3 MCP sessions". | "This is mcp-lens, a self-hosted Rust gateway. Our synthetic workload made fourteen calls across three servers, with traces, latency and costs in one dashboard." |
| 15–30 s | Click **Calls**, select the summarize call's **View call** link. Scroll from server/tool and recorded cost to trace hierarchy. Highlight associated call ID, trace and span IDs, status, latency, and pricing source only if visible and verified. Overlay: "One invocation, correlated trace + cost". | "Open one call to inspect its server, tool, outcome, latency and configured cost. The event and OpenTelemetry span share correlation identifiers, so we can follow the invocation instead of stitching unrelated logs together." |
| 30–45 s | Click **Cost**. Show the server breakdown, then overlay the arithmetic below. Refer to each row, and highlight total $41.00. Keep synthetic label visible. | "The demo uses fixed prices: five lookups at twenty cents, eight extractions at one dollar twenty-five, and one summary at thirty dollars. That's exactly forty-one dollars, calculated in integer micro-cents." |
| 45–60 s | Show final card: "Self-hosted. SQLite. OpenTelemetry. Try the quick start." Include the repository URL `github.com/ReyanshDixit/mcp-lens`. Show the README Quick start briefly, and end on the URL card for at least 3 seconds. | "mcp-lens observes the MCP boundary, not hidden model calls, and isn't a billing ledger. Put authentication and TLS at ingress. Try the quick start and tell me what's missing from your workflow." |

## Exact synthetic cost calculation for the overlay

| Tool | Calls | Configured fixed cost per call | Cost |
| --- | ---: | ---: | ---: |
| lookup | 5 | $0.20 (20,000,000 micro-cents) | $1.00 |
| extract | 8 | $1.25 (125,000,000 micro-cents) | $10.00 |
| summarize | 1 | $30.00 (3,000,000,000 micro-cents) | $30.00 |
| Total | 14 | | $41.00 (4,100,000,000 micro-cents) |

These are illustrative fixed rates configured for synthetic local tools, not market pricing or an actual provider invoice. Fixed rates are approximations when applied to real tools; accurate LLM costs require trusted downstream annotations. The gateway stores observations asynchronously and does not promise exactly-once accountancy.

## Final review

- Verify that each displayed number matches the actual synthetic demo evidence and current released dashboard.
- Keep product claims aligned with the README. Do not imply automatic internal LLM token detection, verified caller identity, production authentication/TLS, stateless MCP support, or billing-grade retention.
- Check captions, readable contrast, no private data, no unrelated branding or implied endorsements, and a final runtime of 60 seconds (not including operator setup notes).
- Publish only after owner review and approval.

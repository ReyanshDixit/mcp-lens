# LinkedIn vertical demo (60 seconds)

**[HUMAN ACTION REQUIRED]** Record manually only after release readiness and your own approval. No video was posted or recorded. Use the real synthetic fixture, not staged or fabricated financial screenshots. Run from the repository root:

```sh
cargo build --locked -p mcp-lens-gateway
python3 docs/launch/run-demo.py --binary target/debug/mcp-lens-gateway --hold
```

For the launch, use the verified release executable with the same runner. Open the printed dashboard URL and the printed actual call-detail URL. The runner waits for Enter and then shuts down. Check the [observed evidence](../demo-evidence.md) and repeat the run before capturing. Expect 14 calls, 3 routes, 3 independent MCP sessions, 14 persisted matching sampled tool spans and cost events, and $41.00 in configured costs. Do not use real customer data, credentials, session tokens, or provider billing data.

## Shot list

Record 1080 x 1920 (9:16), with large legible text, clean cuts and captions. Do not zoom the entire desktop into tiny unreadable text; crop to the actual cards, table and trace hierarchy. Keep the label "Synthetic demo, not provider spend" on all cost scenes.

| Time | On-screen text | Voiceover | What to show on screen |
| --- | --- | --- | --- |
| 0-3 s | "$41 in synthetic MCP costs. Which tool?" | "Forty-one dollars in configured costs. Which MCP tool accounted for it?" | Start on the actual summary; place the hook and synthetic label over a crop of the total. |
| 3-15 s | "14 calls / 3 servers / 3 sessions" | "Here's mcp-lens, a self-hosted gateway. This local workload made fourteen calls across three independently initialized servers. Each call has an observed outcome, latency and configured cost." | Show Summary cards, top tools and charts; slowly pan rather than shrink the screen. |
| 15-30 s | "One call ID joins trace and cost" | "Open a call. The server, tool and pricing source sit next to the trace and span IDs. The same invocation UUID links the cost event to the sampled OpenTelemetry span." | Click Calls, select the summarize row's View call, then scroll to its trace hierarchy and external-parent note. Highlight actual IDs and status. |
| 30-45 s | "5 × $0.20 = $1; 8 × $1.25 = $10; 1 × $30 = $30; total $41" | "Five lookups, eight extractions, and one summary. The configured rates add up to exactly forty-one dollars using integer micro-cents. This is not a provider bill." | Open Cost, show server breakdown. Overlay the math in readable rows, highlight summarize and total. |
| 45-60 s | "Self-hosted Rust · SQLite · OpenTelemetry" then "github.com/ReyanshDixit/mcp-lens" | "The gateway sees MCP calls, not hidden LLM requests, and it's not a billing ledger. Authentication and TLS stay at ingress. If you operate MCP, try the quick start and tell me what you'd need before adopting it." | End on the verified README Quick start and static repo URL for at least three seconds. |

## No-video alternative: four-image carousel

Capture the real UI; if using a PDF document post, arrange one screenshot per page with readable high-contrast captions. Preserve the synthetic label and never draw fake records.

1. **Problem and summary:** 1080 x 1350 portrait crop of Summary with 14 calls and $41.00. Caption: "Synthetic workload, not a provider invoice." Alt text: "Gateway summary showing fourteen synthetic calls."
2. **Call detail:** same dimensions; show summarize tool, exact observed invocation ID, trace ID, cost and external-parent note. Caption: "One invocation, correlated cost and trace." Alt text: "Call detail joining a sampled span and cost event."
3. **Cost:** same dimensions; Cost server rows and the three multiplications in the shot list. Caption: "Exact math on configured inputs." Alt text: "Synthetic server costs of one, ten and thirty dollars, totaling forty-one."
4. **Next step and limits:** capture the actual README quick start, add the repo URL and three short lines: "Not hidden model-token visibility. Bring authenticated TLS ingress. Best-effort event persistence." Alt text: "Repository quick start and limitations."

Review every frame for readability, authenticity, private details, and correct release status. Do not attach unrelated screenshots from the 50-row historical dashboard fixture and label them as this workload.

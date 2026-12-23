# r/MachineLearning: designated self-promotion thread only

**HOLD:** No standalone submission. The published [AutoModerator self-promotion thread](https://www.reddit.com/r/MachineLearning/comments/1g2fmfw) shows the designated format, but that linked thread is old and is not a posting destination. Rules JSON returned HTTP 403 with a network-security block. Locate a current open moderator thread and verify the [current rules](https://www.reddit.com/r/MachineLearning/about/rules/), comment format, and AI-assistance policy. Before using the copy, verify the stable v1.0.0 release and the source quick start. If there's no current eligible thread, skip.

**Title for internal reference, not a separate post:** Observing MCP tool calls from ML applications
**Flair:** None for a comment; follow the host thread format. **Timing:** While the current moderator thread is open; the thread schedule takes priority over launch timing.

**Thread comment:**

I maintain mcp-lens, a free Apache-2.0 project for observing Model Context Protocol tool calls in ML applications. There is no subscription. I’m sharing it here because when an agent calls a retrieval or ranking tool through MCP, two failures can look the same from the outside: the model makes a poor decision, or the tool returns an error or times out. Tracing the boundary helps separate those questions before changing the model or prompt.

The gateway takes Streamable HTTP from the client and routes each session to a configured stdio or HTTP downstream. On a tool call, it creates an OpenTelemetry span and assigns an invocation ID that also appears in its cost event. SQLite retains the observations locally; the dashboard can show recent calls and their outcomes.

A reproducible starting point is to run the source quick start against a test downstream that returns a successful tool response and then a JSON-RPC error. Compare the two observations before trying it against a real retrieval pipeline. That exercise checks routing and error visibility, not retrieval quality, answer faithfulness, or model accuracy. The gateway does not evaluate those and is not a billing ledger.

Source and quick start: https://github.com/ReyanshDixit/mcp-lens

Disclosure: I maintain the project; this comment was drafted with AI assistance.

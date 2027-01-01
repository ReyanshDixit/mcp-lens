# Ahead of AI

## Operator header (do not paste)

- **Route: VERIFY BEFORE POSTING.** [Ahead of AI's official About page](https://magazine.sebastianraschka.com/about) directs readers to [Sebastian Raschka's contact page](https://sebastianraschka.com/contact/). It lists general and business correspondence but not a newsletter tool-submission channel. The author explicitly states limited capacity for email and difficulty keeping up with direct messages.
- **Policy and fit:** This research-oriented publication is a weaker fit for a generic launch announcement. Only use the draft if the author is accepting relevant technical story tips or has invited a response. A genuine technical question about MCP-layer experimentation is more useful than promotion. Do not send an unsolicited marketing pitch to personal or business correspondence addresses, or spam public comments.
- **Suggested time:** Tuesday–Thursday during the recipient's confirmed working hours; 9–11 a.m. US Eastern (7:30–9:30 p.m. IST in winter) is only a planning default, not a verified schedule or location.
- **Gate:** Human approval and confirmation of an appropriate story-tip route or invitation. Review public source and known limits; no claims of a released v1.0.0 or research results not measured.

## Paste-ready pitch

Subject: Technical story idea: measuring MCP tool calls without guessing LLM costs

Hi Sebastian, I'm Reyansh, the maintainer of mcp-lens, an Apache-2.0 gateway for measuring MCP tool invocations. I thought the distinction between tool-boundary observability and actual model usage might be relevant to readers interested in how agents use tools in practice.

The gateway forwards calls to configured HTTP or stdio servers and records correlated OpenTelemetry spans, call outcomes, latency and cost events in SQLite. A key limitation is that it cannot observe hidden model calls inside tools, so token-based cost needs downstream annotations and otherwise only fixed or duration-based estimates are possible.

The source and implementation notes are at https://github.com/ReyanshDixit/mcp-lens. The stable release is still in preparation. If that measurement boundary is a topic you plan to cover, I'd be interested in your perspective on how to make this kind of instrumentation useful for reproducible agent experiments.

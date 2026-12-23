# r/LLMDevs: conditional FOSS project draft

**HOLD:** An unauthenticated request to the rules JSON endpoint returned HTTP 403 and a network-security block page. The [moderators' August 2025 rule update](https://www.reddit.com/r/LLMDevs/comments/1mvuw5x/community_rule_update_clarifying_our/) permits qualifying free open-source work, not disguised marketing. Check the [current rules](https://www.reddit.com/r/LLMDevs/about/rules/) and pinned posts first. Confirm the project remains fully Apache-2.0 with no paywalled feature split. If AI-assisted drafts are permitted, retain the disclosure. Do not use this as a poll, lead-generation post, or a request for market research. Also verify a published stable v1.0.0 and a runnable quick start.

**Flair:** Open Source or Tools only if available and appropriate. **Timing:** One weekday 8–11 a.m. Pacific, if moderators do not designate a different thread or time.

**Title:** Separating observed tool costs from estimates in an LLM agent trace

**Body:**

I maintain mcp-lens, an Apache-2.0 Rust gateway for tracing MCP tool calls. I wanted to make a distinction that can get lost in an LLM application: an application trace tells you what happened to the request, but it doesn't tell you what an MCP tool spent on a model call it made internally.

A hypothetical example: your invoice shows an extra $41, and you can see the agent called a retrieval tool many times. The number of calls is evidence of activity, not of what caused the charge. If the tool reports usage or cost, you can attribute that to the call. Without that signal, a configured rate is an estimate, not a reconstruction of the provider bill.

The gateway accepts Streamable HTTP, connects to a stdio or HTTP downstream, and assigns one invocation ID that links the OpenTelemetry span to the cost event. SQLite keeps the gateway's observations on infrastructure you operate. That doesn't make the model local or eliminate external downstreams.

To see the distinction on the same setup, use the source quick start, inspect a call with a downstream cost annotation, then compare it with a call billed at a configured fixed rate. Source: https://github.com/ReyanshDixit/mcp-lens

Disclosure: I maintain this project. This write-up was drafted with AI assistance.

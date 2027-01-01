# TLDR AI

## Operator header (do not paste)

- **Route: VERIFY BEFORE POSTING.** No current editorial inbox, editor contact or submission form was verified on the [official AI newsletter page](https://tldr.tech/ai), [current archive](https://tldr.tech/ai/archives), or [latest inspected issue](https://tldr.tech/ai/2026-12-22). Do not rely on third-party suggested email addresses or the support/privacy inbox. If a current issue in the user's inbox invites story tips, verify its exact reply route before sending.
- **Policy and fit:** TLDR AI covers open-source developer tools and research. That is a good editorial fit, but it does not itself authorize unsolicited pitches. [TLDR Community rules](https://tldr.tech/community/about) describe limited self-submission and human-written comments for new members; a community post is not an editorial submission. Access to that live rules page was unavailable during this check, so recheck before using the forum. Do not paste AI-written text into a community channel that requires human writing.
- **Suggested time:** Monday–Thursday, 9–11 a.m. US Eastern (7:30–9:30 p.m. IST in winter), once the actual editorial route is confirmed. Newsletter is published weekdays; the proposed timing is an estimate, not an editor-published preference.
- **Gate:** Hold this draft until human approval, confirmed editorial route and public quick-start review. Do not represent the pending v1.0.0 as a released artifact.

## Paste-ready pitch

Subject: Open-source tool tip: MCP tracing and cost attribution in Rust

Hi TLDR AI team, I'm Reyansh, the maintainer of mcp-lens. It's an open-source, self-hosted gateway that helps AI engineers connect the outcomes and costs of individual MCP tool calls to their traces.

The single Rust binary takes Streamable HTTP requests, forwards them to configured stdio or HTTP MCP servers, records OpenTelemetry spans and SQLite cost events, and serves a local dashboard and Prometheus metrics. Costs come from explicit server annotations or configured pricing rather than inferred internal LLM usage.

The source, Apache-2.0 license and local setup are here: https://github.com/ReyanshDixit/mcp-lens. The stable release is still in preparation. If you're accepting engineering-tool submissions, would this be suitable for consideration in TLDR AI?

# Show HN owner-authored submission worksheet

**[HUMAN ACTION REQUIRED] Do not paste generated text into Hacker News.**
The [HN guidelines](https://news.ycombinator.com/newsguidelines.html)
prohibit generated submission text and generated or AI-edited comments.
The [Show HN guidelines](https://news.ycombinator.com/showhn.html) require
a substantive project you personally worked on that readers can actually
try. This file is a factual planning worksheet, not submission copy.

Requested title from the maintainer's brief, for reference only:
`Show HN: mcp-lens – observability and cost attribution for MCP tool calls`.
Choose your own title and write your own text; do not simply copy or edit
AI-generated paragraphs.

## Facts to use when you write your 3–4 paragraphs yourself

1. Problem: a **synthetic** demonstration of a 41 USD attributed total
   over 14 tool calls across three downstream servers. The proposed
   real-incident hook is not supported by evidence. Do not state that
   you or a customer actually incurred a 41 USD bill. In the local
   exercise no paid provider is called; model prices are configured
   assumptions. If describing a personal incident, use only your own
   actual experience.
2. Project: Apache-2.0, single Rust gateway executable. Streamable HTTP
   inbound; stdio or Streamable HTTP downstream. One tool-call span
   and cost observation for admitted calls, subject to sampling and
   best-effort persistence; local SQLite and same-listener dashboard.
   The project observes the protocol boundary, not private LLM traffic.
3. Limitations: authentication/TLS at external ingress; stateless MCP
   not supported; no durable outbox or guaranteed delivery; no
   verified multi-tenant isolation or billing ledger. Use the [README](https://github.com/ReyanshDixit/mcp-lens)
   and its local quick start. Confirm the stable release really exists.
4. Ask from your own curiosity about the reader's actual observability
   stack, an attribution gap they personally encountered, and the
   production requirements that matter. Ask only the questions you
   actually want answered; use your own phrasing.

Submit from your own account at <https://news.ycombinator.com/submit>.
Suggested weekday 8–10 AM PT (9:30–11:30 PM IST in PST; 8:30–10:30 PM
IST in PDT); reserve four hours for genuine technical replies. The
requested sign-off about being in the thread all day should be used only
if you genuinely can be available, stated in your own words. No AI replies,
vote solicitation, repost campaign or automatic submissions.

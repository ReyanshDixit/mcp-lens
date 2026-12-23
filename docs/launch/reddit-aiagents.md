# r/AI_Agents  -  HOLD, human verification required

[HUMAN ACTION REQUIRED] No submission yet. Rules checked 2026-12-23.
The requested unauthenticated rules JSON request timed out (curl exit 28,
HTTP 000). The [current rules page](https://www.reddit.com/r/AI_Agents/about/rules/)
returned an empty rules shell to the logged-out reader; old Reddit rules
were inaccessible. A [current moderator notice](https://www.reddit.com/r/AI_Agents/comments/1yoiwn7/removed/)
states that links must be in comments instead of the post. This is evidence
of a link-placement rule, not blanket self-promotion permission.

**Before posting:** verify current self-promotion, AI-written content,
account eligibility, post timing and flair. Ask moderators once if uncertain.
Use a direct repository link in a comment only when explicitly allowed;
don't use comments to bypass a ban. Suggested flair: Discussion or Project,
only if appropriate and available. Suggested slot: one weekday 9-11 a.m.
Pacific (10:30 p.m.-12:30 a.m. IST in winter; 9:30-11:30 p.m. in summer),
after verified stable release. If AI-written text is forbidden, discard
the draft.

## Conditional draft (do not paste until rules are confirmed)

**Title:** How do you distinguish an expensive agent run from an expensive tool call?

**Body:**

I've been working on mcp-lens, a self-hosted open-source MCP gateway. My main question was how to debug which part of an agent's interaction with tools is actually driving errors, latency or estimated cost, without sending our gateway observations to a hosted dashboard.

As a hypothetical example, imagine an agent's model invoice is $41 for a run, while its tool-side annotations show $14 for particular calls and configured flat rates estimate another $3. These are illustrative numbers, not real bills or measured savings. The figures might overlap, and they shouldn't automatically be added together.

At the MCP layer, the gateway can correlate a tool name, server, duration, status and caller metadata with a trace identifier. A tool can supply an explicit cost annotation, or token counts if configured for token pricing. Alternatively, an operator can assign a fixed cost or a duration-based estimate.

The difficult part is the visibility boundary: if a search or summarization tool makes its own model requests but does not report usage, the gateway cannot know the actual token bill. The observations are best effort, not an invoice ledger. The dashboard and SQLite data remain self-hosted; identity still needs a trusted ingress.

I'm the maintainer, and used AI assistance for the implementation and drafting. I'm interested in how other agent builders handle this distinction. Do you ask every tool to report a real cost, instrument the model provider separately, or accept an approximation?

**Optional link comment, only if current rules and moderators allow it:** Repository (maintainer disclosure): https://github.com/ReyanshDixit/mcp-lens

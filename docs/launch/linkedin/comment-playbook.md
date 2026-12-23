# Comment playbook: real conversations, not engagement farming

For each post, reserve the first two hours for personal responses. Stay online for at least the first hour; review comments at +30, +60, +90 and +120 minutes. Aim to reply to every substantive comment within 60 minutes of arrival during that window, and follow up within a day thereafter. This is a service target, not a ranking trick or a 24/7 availability promise. If you cannot be present, choose a different publishing slot.

## Principles

- Answer the actual question first. Link to an exact relevant documentation section when useful; disclose that you maintain the repository. If uncertain, say so and investigate rather than promising a feature.
- Ask at most one meaningful follow-up question to learn about the reader's workflow. Do not ask a question when the issue has been resolved or when it would artificially prolong a thread.
- Never DM first. Only consider a manual DM when someone explicitly requests it, and keep it to their request. Do not send connection requests, sales sequences or unsolicited pitches.
- For criticism: thank the person, restate the concern, address the evidence and limitation, and open a public issue if appropriate. Do not argue.
- Emoji-only reactions and one-word praise need no reply. Do not seed replies from friends, automate comments or ask for amplification.
- If hostile: respond once politely if useful, then disengage. Report actual abuse through platform controls rather than retaliating.
- Use these examples as prompts, not automated or repeated responses. Personalize each response, verify the current behavior, and disclose extensive AI assistance if used. [LinkedIn's guidance on authentic conversations](https://news.linkedin.com/2026/keeping-conversations-real-on-linkedin) rejects automated and artificially amplified conversation.

## Five sample replies

**1. "How do you get token cost?"**

I'm the maintainer. We can only calculate token pricing when the downstream tool reports prompt and completion token counts, or trust its explicit USD cost annotation. Fixed and duration rates are estimates for tools without that data. Does your server already expose token usage in its response?

**2. "I already have OpenTelemetry. Why use this?"**

That makes sense. mcp-lens is a narrow MCP boundary observer, not a replacement for your APM. The additional part is a per-invocation cost record correlated with the sampled span. Where are you joining tool observations and usage or cost today?

**3. "You say it's production-ready but authentication is missing."**

Thanks for raising that. You're right that authentication is not built into the gateway. It must be behind a trusted reverse proxy that terminates TLS and verifies identity, including metadata the client can supply. The README documents that boundary; I wouldn't expose it directly to untrusted traffic. Would an ingress integration example answer your concern, or do you need gateway-native authentication?

**4. "Does it work with my MCP client?"**

The gateway supports session-based Streamable HTTP and downstream stdio/HTTP. Our fixtures cover both transports, but we have not verified every client, and the newer stateless lifecycle is not supported. Which client and MCP protocol version are you using? I'll check the compatibility notes before claiming support.

**5. "This is pointless; all such projects are useless."**

I understand that another gateway may not be useful for every stack. This one's scope is deliberately limited to the MCP boundary and correlated observations. Thanks for taking a look.

For a private DM request, reply manually only after verifying the person asked for it. Never use these replies as an excuse to solicit contact details, especially if the original discussion can stay public.

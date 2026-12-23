# Community discussion playbook

See [verified GitHub setup and published thread URLs](github-setup.md). The pre-release introduction is pinned; four feedback threads are already published. Do not duplicate them.

The goal is to help MCP operators solve real problems, collect reproducible feedback and keep the project's claims accurate. Do not treat discussions in other projects as advertising opportunities.

## Before posting

- The discussion sources and release-dependent drafts are in [discussions/](discussions/). Recommended categories: Announcements (release announcement), Q&A (debugging opener), Polls (pricing and post-release questions, or use General if Polls is unavailable), Show and tell (deployment recipes), and Ideas (feature priorities).
- Verify the current main branch, relevant README section and any linked documentation. Use stable, direct links to sections or files; quote exact README wording when it is helpful. Read the user's question first rather than sending a generic project pitch.
- Release-dependent drafts are held until the stable tag and published release exist and the release gates are verified. The post-release feedback poll is also held until users have actually had time to evaluate the stable release. The drafts are not evidence of publication.
- The announcement is a release announcement, not a pre-release introduction. If a pre-release introduction is needed, make the status explicit: "I'm preparing mcp-lens v1.0.0; source builds are available, but the native artifacts, checksums and container publication are release gates." Avoid implying that unavailable release assets are ready.
- For each draft, use the H1 as the discussion title and the plain Markdown below it as the body; omit the HTML operator note. The regular GitHub GraphQL discussion creation mutation accepts title/body/category, so numbered options can be posted as a normal discussion with replies as votes. Do not claim it created an interactive native poll. If a native GitHub poll is requested and the API does not support option creation, create it only through the authorized GitHub UI and verify its options; do not silently substitute a regular discussion.
- Public posting, commenting, or cross-posting must be authorized by the owner. A prepared response or template does not authorize sending it. In third-party threads, follow community rules and disclose project ownership where relevant ("I maintain mcp-lens"). Do not reply to off-topic threads or repeatedly promote the project.

## How to respond

1. Answer the actual question first, in the thread's language and level of technical detail.
2. Cite the exact section of README or relevant documentation. If quoting, quote the current wording exactly and use quotation marks; do not paraphrase as a quote.
3. Explain limitations openly, distinguish observations from guesses, and ask for one actionable follow-up at most. Do not ask for logs or configuration containing live secrets, caller PII, tokens, raw session IDs or private trace attributes.
4. If the reply concerns a bug, collect a small reproducible case (version or commit, platform, client, transport, configuration shape and expected/actual result). Do not promise a fix or release date that has not been agreed.
5. Never turn an unrelated support thread into a marketing reply. If the question is outside the project's scope, acknowledge it and leave the thread alone. If it is a vulnerability, direct the reporter to the private reporting instructions in [SECURITY.md](https://github.com/ReyanshDixit/mcp-lens/blob/main/SECURITY.md), not a public disclosure or detailed public exploit.

## Five concrete response templates

Replace bracketed details with verified facts before sending. Each example asks one specific follow-up.

### 1. Genuine question about MCP tracing

> Trace context should be carried with the individual tool invocation. I maintain mcp-lens, which extracts a W3C traceparent from `params._meta` on `tools/call` and injects the child context downstream. The README's [Supply cost and caller context](https://github.com/ReyanshDixit/mcp-lens#supply-cost-and-caller-context) says, "The gateway extracts trace context per call, creates a child span and injects updated context into downstream request metadata and W3C headers for HTTP." A context supplied only at initialize is not inherited. Are you trying to correlate calls to an existing upstream trace, or start a trace at the MCP boundary?

### 2. Someone asking "how do I see tool costs?"

> At the MCP boundary, a valid downstream `_meta.cost.total_micro_cents` takes precedence over the configured model. Otherwise Token pricing needs both prompt and completion counts; Fixed or Duration pricing can provide an estimate. The [Units and worked pricing models](https://github.com/ReyanshDixit/mcp-lens#units-and-worked-pricing-models) section shows the integer cost conversion, and [Tools backed by an LLM](https://github.com/ReyanshDixit/mcp-lens#tools-backed-by-an-llm) explains, "mcp-lens observes the MCP request/response boundary only." I maintain mcp-lens; its [Cost dashboard](https://github.com/ReyanshDixit/mcp-lens#explore-calls-and-traces) breaks down observed costs by server, tool and caller. Does your downstream return token usage or an explicit cost total?

### 3. Someone complaining about MCP production issues

> That sounds frustrating. Start by separating gateway health from the state of the specific downstream, then correlate a failing invocation with its trace and downstream error. The [Structured logging and troubleshooting](https://github.com/ReyanshDixit/mcp-lens#structured-logging-and-troubleshooting) and [Health, readiness and metrics](https://github.com/ReyanshDixit/mcp-lens#health-readiness-and-metrics) sections describe how I approach this in mcp-lens, which I maintain. A gateway can be ready even when a particular downstream is down, and a missing span can also reflect sampling. Could you share a minimal sanitized example of one failing tool call and its transport?

### 4. Polite decline to self-promote on an irrelevant thread

Default: do not reply. If directly asked whether it is appropriate to promote mcp-lens in a thread about something unrelated, reply without a project link or pitch:

> Thanks for asking. This thread is about a different issue, so I don't want to derail it by promoting my project here.

No follow-up or README citation is necessary in this case; that would defeat the purpose.

### 5. Thank-you reply for positive feedback

> Thanks for trying mcp-lens and for sharing what worked. It means a lot to hear that [specific verified feature or workflow] was useful. If you run it again, what's one improvement that would make that workflow easier for your team?

Use the concrete detail the person actually shared; don't claim they deployed it, solved an issue, or recommended it if they didn't. No project link is necessary for a simple thank-you; cite the relevant README section only if the reply additionally answers a question.

## Follow-up and moderation

- Follow up when there is a useful new finding, reproduction, verified patch or substantive clarification; avoid repetitive reminders or generic engagement prompts.
- If a bug is confirmed, link to the relevant issue or PR only after it exists. If a requested feature is outside the present scope, explain the tradeoff and collect feedback; no unsupported dates.
- Thank contributors for actionable reports. When making corrections, say specifically what was wrong and link directly to the corrected documentation or commit.
- Do not request access to systems, sensitive payloads or account credentials in a public discussion.

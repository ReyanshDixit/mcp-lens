# Reddit publication decisions and rule research

Checked 2026-12-23, read-only. All eight requested public rules JSON
requests were attempted with the exact requested User-Agent:
`curl -s "https://www.reddit.com/r/<sub>/about/rules.json" -H "User-Agent: mcp-lens-maintainer/1.0"`.
A bounded connection/total timeout and HTTP status capture were added to
observe failure rather than hanging. No account login, CAPTCHA bypass,
alternate identities, or posts were attempted. The response for every
subreddit was unavailable as valid rules JSON. Do not interpret this
as permission or as a Reddit-wide policy ban.

## Exact outcomes and decisions

| Subreddit | Requested API observation | Alternate primary evidence | Decision |
| --- | --- | --- | --- |
| r/mcp | curl exit 28, HTTP 000 (timeout); earlier HTTP 403 HTML | [Rules URL](https://www.reddit.com/r/mcp/about/rules/) exposed an incomplete shell, no permission verified | **HOLD** [conditional draft](reddit-mcp.md). No known showcase thread/flair verified. |
| r/LocalLLaMA | curl exit 28, HTTP 000 | [Current old Reddit rules](https://old.reddit.com/r/LocalLLaMA/about/rules/) Rules 2–4: relevant LLM content, prohibits primarily LLM-generated text/code; affiliation and limited self-promotion | **NO SUBMISSION** [worksheet](reddit-localllama.md). Significant AI-assisted project; translation exception does not authorize AI-written code. |
| r/AI_Agents | curl exit 28, HTTP 000 | [Moderator notice](https://www.reddit.com/r/AI_Agents/comments/1yoiwn7/removed/) indicates links belong in comments; complete rules unverified | **HOLD** [conditional draft](reddit-aiagents.md). Only add link if current rules permit; not a generic promotion allowance. |
| r/ClaudeAI | curl exit 28, HTTP 000 | [Official Rule 7 update](https://www.reddit.com/r/ClaudeAI/comments/1qe5wtt/rule_7_is_getting_a_glowup_less_spam_more_how_the/) and [current removal notice](https://www.reddit.com/r/ClaudeAI/comments/1yrgcej/removed/) require meaningful actual Claude contribution | **NO SUBMISSION** [eligibility worksheet](reddit-claudeai.md). No actual Claude-specific role established. |
| r/LLMDevs | HTTP 403 HTML: blocked by network security | [Aug 2025 moderator update](https://www.reddit.com/r/LLMDevs/comments/1mvuw5x/community_rule_update_clarifying_our/) allowed qualifying free open-source projects, prohibited disguised marketing | **HOLD** [conditional FOSS draft](reddit-llmdevs.md). Strongest conditional fit, verify current rules and AI policy before publishing. |
| r/MLOps | HTTP 403 HTML: blocked by network security | [Reopening moderator post](https://www.reddit.com/r/mlops/comments/1t6e6he/rmlops_has_been_reopened/) allows meaningful OSS discussion but excludes AI-generated submissions | **NO AI-WRITTEN SUBMISSION** [worksheet](reddit-mlops.md). No standalone AI launch draft. |
| r/MachineLearning | HTTP 403 HTML: blocked by network security | [Historic AutoModerator thread](https://www.reddit.com/r/MachineLearning/comments/1g2fmfw) designated self-promotion; not a current posting destination | **THREAD ONLY IF VERIFIED** [conditional thread comment](reddit-machinelearning.md); no standalone launch. |
| r/RAG | HTTP 403 HTML: blocked by network security | [Rules URL](https://www.reddit.com/r/RAG/about/rules/) full text not exposed | **HOLD** [conditional draft](reddit-rag.md); relevance and current policy unverified. |

None of the eight was verified to permit this exact launch post today.
The historical moderation statements are evidence of restrictions or a
conditional route, not current explicit approval for mcp-lens. No
current "Showoff Saturday" schedule or equivalent was verified; never
invent a thread, launch date, flair or account threshold. Read the
live rules and pinned threads; if ambiguous, ask the moderator once in
the appropriate channel or skip. Use no other account to get around
restrictions. If AI-generated posts or AI-assisted code are disallowed,
do not paste an AI-generated draft or disguise authorship.

Suggested launch budget: one genuinely relevant, cleared subreddit per
day at most, with substantive original context and maintainer disclosure.
No repost after removal or using a comment to evade a link ban.

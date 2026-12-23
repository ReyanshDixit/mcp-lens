# Community publication rules and channel decisions

Research date: 2026-12-23. Repository reference: main
`e5389b56c7152295fcf3d352c3543b22a5862957`. No published stable release
was observed at this review. External-account launch activity is preparation only:
**[HUMAN ACTION REQUIRED]** for external submissions, messages, posts and publication. GitHub-native community work is recorded separately in [github-setup.md](github-setup.md).
Recheck the live rules, account eligibility, and exact release evidence
on the day of publication. A public rules page or example post does
not amount to approval of this particular project.

## Common constraints

Identify yourself truthfully as the mcp-lens maintainer, disclose AI
assistance where required, and describe the actual tested scope rather than
vendor endorsement or generalized compatibility. Keep the distinction
between self-hosted observability metadata and authenticated/billing-grade
records. Don't claim stable binaries, container publication, scan success,
or external client support until independently verified. Give the actual
license, installation steps, and limitations. Invite technical feedback
only when the audience welcomes it.

Do not solicit stars, votes, follows, comments or re-shares to influence
ranking. Never purchase engagement, coordinate reciprocal voting, use
sockpuppets, fake reviews, scrape contact lists, automate replies or DMs,
circumvent filters, or repost removed content. No repetitive link-drops.
Do not use GitHub issues for promotion. If a community forbids a launch,
skip it rather than trying a different account, title or disguised link.
A one-off permission question is not a license to post repeatedly.
The author should respond to actual questions in their own words.

## MCP communities and Reddit

Source-wide rules: [Reddit Rules](https://redditinc.com/policies/reddit-rules)
and [Reddit spam guidance](https://support.reddithelp.com/hc/en-us/articles/360043504051-Spam)
require authentic participation and respect for each community's
moderators; avoid mass engagement, unsolicited promotion and manipulation.
A post that is OSS is not automatically permitted by every community.

| Community | Evidence checked and rule | Decision before publication |
| --- | --- | --- |
| Official MCP Contributor Discord | [Official contributor communication policy](https://modelcontextprotocol.io/community/communication) explicitly disallows marketing products/services; purpose is protocol contribution, not general support. [Discord guidelines](https://discord.com/guidelines) ban bulk unsolicited messages, self-bots and artificial engagement. | **Skip a launch announcement.** Only participate with a relevant genuine specification, interoperability or SDK contribution in its appropriate channel, disclosing affiliation if relevant. Do not invent a showcase channel. |
| Unofficial MCP Community Discord (if a separate community is intended) | The exact server identity, channel and rules are not established. The [Discord guidelines](https://discord.com/guidelines) still apply. Official contributor policy above does not imply authorization elsewhere. | **Verify before posting.** Confirm server and designated showcase/self-promotion channel in the actual server rules; ask a moderator if unclear. Do not join or DM members for a promotion campaign. |
| r/mcp | [Current rules URL](https://www.reddit.com/r/mcp/about/rules/) returned a rules shell without the texts when checked logged out. No current posting permission verified. | **Verify before posting**: read sidebar/rules, pinned threads, any link/flair/AI/account/participation restrictions and permitted discussion channel; ask mods once if uncertain. If allowed, one relevant technical experience post; otherwise skip. |
| r/AI_Agents | [Current rules URL](https://www.reddit.com/r/AI_Agents/about/rules/) did not expose full text. A [recent moderator/removal notice](https://www.reddit.com/r/AI_Agents/comments/1yoiwn7/removed/) indicates links belong in comments instead of the post; the complete rule and eligibility were not verified. | **Verify before posting.** Do not assume a body link is allowed; check the current rule, permitted flair/thread and participation eligibility. Put links in comments only if expressly permitted; don't use comments to evade a prohibition. |
| r/ClaudeAI | [Current rules URL](https://www.reddit.com/r/ClaudeAI/about/rules/) did not expose text. [Mod team's January 2026 Rule 7 announcement](https://www.reddit.com/r/ClaudeAI/comments/1qe5wtt/rule_7_is_getting_a_glowup_less_spam_more_how_the/) requires demonstrable Claude role, technical detail, free-to-try project, minimal promotion and no referral links/job seeking; a [recent removal notice](https://www.reddit.com/r/ClaudeAI/comments/1ypc9z6/removed/) confirms the Claude-specific qualification remains important. | **Skip unless genuinely eligible.** Actual Claude/Claude Code contribution or explicitly Claude-focused purpose is not established here; never fabricate it. If eligibility is factually demonstrated, recheck current rules and human-write a technical showcase, clearly describing the real Claude contribution. |
| r/LocalLLaMA | [Actual current rules, old Reddit view](https://old.reddit.com/r/LocalLLaMA/about/rules/): Rule 2 requires LLM relevance; Rule 3 disallows primarily/completely LLM-generated copy or code and bots posing as humans. Its exception allows non-native English speakers to translate/refine their own writing using LLMs with transparent disclosure. Rule 4 requires disclosed affiliation and suggests keeping self-promotion under 10% of contributions. | **Skip promotional copy; human-authored outline only.** mcp-lens has substantial AI-assisted development; do not represent it as primarily human-written code if that is not true. The translation exception concerns writing; it does not grant eligibility for AI-generated code. Obtain moderator confirmation if relevant and otherwise skip. Do not generate posts/comments for this community. |
| r/LLMDevs | [Current rules URL](https://www.reddit.com/r/LLMDevs/about/rules/) did not expose complete text. [Moderator rule update, August 2025](https://www.reddit.com/r/LLMDevs/comments/1mvuw5x/community_rule_update_clarifying_our/) allows free OSS projects without prior approval under the updated rule at that time; non-free/open-core projects need approval/disclaimer and commercial/disguised marketing is prohibited. | **Verify before posting**, even though the Apache-2.0 license appears compatible with the published update. Share substantive engineering details and disclose authorship, not advertising. Check the latest AI-content and participation rules, and ask mods if in doubt. |

For all Reddit communities, the account holder must inspect the actual
post composer and rules on publication day and keep a record of the
allowed channel/flair. Do not engineer karma or circumvent participation
requirements. A moderator bot notice provides useful evidence, but is not
a blanket statement of all current rules. Where complete rules remained
unavailable, posting stays conditional. No moderator was contacted.

## Launch and developer writing platforms

| Platform | Policy source and verified requirement | Responsible launch decision |
| --- | --- | --- |
| Hacker News / Show HN | [HN Guidelines](https://news.ycombinator.com/newsguidelines.html) prohibit AI-generated submission text, generated or AI-edited comments, automated posting and soliciting engagement. [Show HN Guidelines](https://news.ycombinator.com/showhn.html) require personally worked-on, non-trivial, usable project; avoid sign-up barriers and trivial release reposts. | **Human authors independently.** No generated or AI-edited title, text, first comment, follow-up or replies. Use a fact checklist only (not copy for pasting). Submit once after the usable release, remain available for technical discussion, and do not ask friends to vote/comment. |
| Product Hunt | [Launch promotion guide](https://help.producthunt.com/en/articles/17734384-5-how-to-promote-your-launch-and-what-to-avoid) and [sharing rules](https://help.producthunt.com/en/articles/2690626-how-do-i-share-my-post) allow sharing a launch link but prohibit soliciting/incentivizing votes, paid comments and coordinated voting. [Commenting guidelines](https://help.producthunt.com/en/articles/10030102-commenting-guidelines) emphasize substantive human feedback and prohibit AI-generated comments. | **Conditional, human action.** Own maker identity, usable published artifacts, candid description; one legitimate launch. Ask interested readers to try it and provide feedback, never upvote or rank it. Write the maker's first comment and all replies independently; use an outline only, not AI-generated copy. Review maker account, submission eligibility and current gallery requirements before launch; do not buy support. |
| DEV Community | [AI-assisted article guidelines](https://dev.to/guidelines-for-ai-assisted-articles-on-dev/) require AI assistance disclosure, author scrutiny and no AI-generated comments. [Code of conduct](https://dev.to/code-of-conduct) requires attribution and relevant content. [AI disclosure feature announcement](https://dev.to/devteam/introducing-ai-disclosure-on-dev-tools-for-nuance-clarity-and-better-feeds-34mk) describes a human/assisted/generated content selector; revised policy may follow. | **Conditional, human action.** Publish an educational technical article rather than advertisement; disclose assistance in copy and use the accurate selector: Fully Autonomous if primarily generated, AI-Assisted (Some AI) if substantially human-authored with meaningful AI aid, Hand Written (No AI) only if true. Cite primary sources and benchmark scope. No AI-generated comments. Verify latest policy and backlink/tag requirements in actual editor. |
| Hashnode | [Code of conduct](https://hashnode.com/code-of-conduct) permits reviewed AI-generated content with author accountability; requires original/attributed work and prohibits automated/bulk posting, engagement farming and self-promotion without contribution. [Terms](https://hashnode.com/terms) require reviewing/editing AI content before publishing and prohibit spam. | **Conditional, human action.** Publish substantive reviewed article, disclose AI assistance as a transparency practice, cite sources. If cross-publishing the DEV article, set the canonical URL to the actual original DEV publication after it exists and make ownership clear. No duplicated promotional feed flooding. |

## Social channels

| Platform | Policy source and verified requirement | Responsible launch decision |
| --- | --- | --- |
| X | [Authenticity policy](https://help.x.com/en/rules-and-policies/authenticity), [account behavior guidance](https://help.x.com/en/rules-and-policies/x-rules-and-best-practices) and [automation rules](https://help.x.com/en/rules-and-policies/x-automation) prohibit artificial amplification, irrelevant repeated links/mentions and unsolicited repetitive replies. | One genuine, relevant post or thread from the maintainer's account; no automated or mass replies/mentions. Accurate evidence, restrained relevant tags, accessibility text for assets, no fabricated traction. Human manually publishes. |
| Bluesky | [Community guidelines](https://bsky.social/about/support/community-guidelines) prohibit spam, repeated disruptive posting, deceptive accounts and manipulation of metrics/followers. | One tailored human-reviewed manual post; no engagement farming, mass tags/replies or invented affiliation. Provide concise description and accessible screenshot text. |
| LinkedIn | [Professional community policies](https://www.linkedin.com/legal/professional-community-policies) require real identity and accurate professional/achievement claims, prohibit spam and coordinated artificial engagement. [User Agreement](https://www.linkedin.com/legal/user-agreement) prohibits unauthorized automated posting, messages and engagement. | Human publishes a professional project/engineering story only after launch gate. No scraped contacts, unsolicited promotional invitations, impersonation or engagement agreements. Avoid calling the project a job, company or proven employer/customer adoption unless accurate. |
| Mastodon | Instance-specific rules apply. [mastodon.social public rules API](https://mastodon.social/api/v1/instance/rules), rule 1008, requires attribution and generative AI disclosure and disallows accounts that only post AI-generated material. Other instances may differ. | **Verify chosen instance before posting.** Human authentic, relevant post, disclose AI assistance on mastodon.social, credit assets and use alt text. Check instance-specific commercial/self-promotion, content-warning and character-limit guidance. No mass posting through multiple instances or accounts. |

## Newsletter/editorial outreach

A targeted editorial submission is not a permission slip for bulk email.
Use only a publication's current, expressly invited tips, submissions or
pitch channel; verify that it covers relevant open-source developer tools
and accepts direct submissions. If the publication does not accept them,
skip. A contact address on the internet does not authorize scraping,
persistent cold messages or inclusion on a subscriber list. Do not imply
the publication has agreed to feature the project; do not pay for an
undisclosed endorsement. Use a single genuine, personalized submission
only through its stated channel after the release gate, disclose
maintainer affiliation, and respect no response/opt-out. No follow-up
campaign.

Platform-specific examples: [Buttondown acceptable-use policy](https://buttondown.com/legal/acceptable-use-policy)
prohibits unsolicited email/newsletters and requires double opt-in;
[Substack content guidelines](https://substack.com/content) require
explicit opt-in for imported newsletter subscribers and prohibit spam in
comments, threads and email replies. These rules govern those platforms;
they are not a claim that every publication accepts pitches. Only maintain
an opt-in mailing list and provide appropriate unsubscribe controls if
running a newsletter. Verify publication-specific permissions and
applicable rules independently; all outreach remains human action.

## Repository and registry eligibility

- [Official reference server repository](https://github.com/modelcontextprotocol/servers):
  the README is devoted to a small set of steering-group-maintained
  reference implementations; third-party server listings have moved to
  the Registry. Its [CONTRIBUTING](https://github.com/modelcontextprotocol/servers/blob/main/CONTRIBUTING.md)
  explicitly reserves PRs for maintainers and does not accept new server
  implementations or listings. Its [additional resources](https://github.com/modelcontextprotocol/servers/blob/main/ADDITIONAL.md)
  are curated, not permission to send promotional PRs/issues. **Do not
  submit mcp-lens as an official reference server or use an issue to market it.**
- [MCP Registry terms](https://modelcontextprotocol.io/registry/terms-of-service)
  cover actual discoverable MCP servers, prohibit misleading affiliation,
  off-topic marketing and duplicate spam. mcp-lens is a configurable
  observability gateway rather than a fixed standalone tool server. Do
  not invent a server identity, package, runtime or endpoints for the
  Registry. Confirm the current registry's eligibility and a genuine
  runnable artifact before considering publication.
- Independent awesome lists are not official endorsement. Follow each
  repository's current contributing instructions, accepted categories,
  minimum quality/release requirements and maintainer permission; verify
  actual scope and duplicate listings. Prefer a gateway/observability or
  development-tool category, not a misleading server or enterprise
  security category. Skip any list that disallows the project or outside
  submissions. Do not use automated PR campaigns.

## Go/no-go before each channel

1. Verify the actual stable release, corresponding artifact checks and
   available installation route; screenshots and claims must match it.
2. Read the target's current rules and accepted format. Record the
   exact channel, account eligibility and permission if required.
3. Verify source/AI authorship restrictions (especially HN and LocalLLaMA).
   Review the published artifact yourself and never misstate client
   compatibility or security evidence.
4. Publish manually only where eligible, at a pace where genuine questions
   can be answered. If a post is removed, stop and respect moderator
   instructions; do not repeat it through another account or as a comment.
5. Record actual responses and actionable feedback without scraping
   individuals, pressuring participation or treating vanity metrics as
   project value.

No external-platform accounts were accessed, invitations accepted or moderator/editor contacted while researching rules. The single eligible GitHub awesome-list PR is recorded in [awesome-lists.md](awesome-lists.md).

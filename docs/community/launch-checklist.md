# Launch checklist (owner-operated)

The [current launch runbook](../launch/README.md) supersedes this earlier checklist; follow its channel-specific worksheets and evidence requirements. Earlier duplicate drafts are retained in the [archive](archive/README.md), not separate posting targets.

The source repository is public, but at preparation time there are no
release tags or published GitHub Releases. Do not treat this plan as
permission to publish claims or contact communities before verification.
The GitHub-native work is documented in [github-setup.md](github-setup.md).
The rest is human-operated because each platform has separate accounts,
submission rules and publication controls. Review current worksheets and drafts
against actual release evidence and obtain owner authorization before any public
post, editorial contact or submission; the archive is not a publishing queue.

## Release and community preflight (before Day 1)

- [ ] Merge the community kit PR after review; run the [release runbook](../release-runbook.md), check green CI on the exact SHA, verify the RC, all four binary checksums and native/container artifacts, then verify the actual immutable stable release. This checklist does not push a tag.
- [ ] Review non-high ZAP findings in the [main security job](https://github.com/ReyanshDixit/mcp-lens/actions/runs/51324516358/job/158555863675) (0 high, 1 medium, 5 low, 3 informational); disposition or document risks honestly. Do not advertise a clean security audit simply because the job passed.
- [ ] Ensure the quick start runs on the released source and all links and screenshots match. Use the synthetic fixture and existing [screen captures](../screenshots/README.md); never share actual identity or customer data.
- [ ] Update the pinned [pre-release announcement](https://github.com/ReyanshDixit/mcp-lens/discussions/24) with [stable announcement](discussions/announcement.md) only after the above gates. The [post-release poll](discussions/post-release-poll.md) can wait until users have tried the release.
- [ ] Check [platform rules](platform-rules.md) for every channel. Recheck live moderation instructions, account eligibility, AI-disclosure and topic restrictions. A skipped channel is not a failure. Do not ask friends to upvote, artificially inflate stars or reviews, or post identical content to multiple communities.
- [ ] Optional: upload social preview using [exact instructions](github-setup.md#human-action-required-complete-the-release-dependent-items). Record the [one external PR](https://github.com/punkpeye/awesome-mcp-devtools/pull/603) as pending review; do not open a second list PR this week or duplicate this one.

All times below are suggested availability windows, **not measured optimum
times or guarantees**. Timezone: weekday 8–11 AM Pacific = 9:30 PM–12:30
AM IST in PST (8:30–11:30 PM IST in PDT). Pick a day when you can respond
thoughtfully. Split the schedule across additional days if needed.

## Day 1: developer feedback and relevant social channels

- [ ] **Show HN** — [submit](https://news.ycombinator.com/submit) only if the project meets [Show HN](https://news.ycombinator.com/showhn.html) and [HN](https://news.ycombinator.com/newsguidelines.html) requirements. [current Show HN worksheet](../launch/hacker-news.md) is a fact worksheet, not paste copy: HN prohibits generated text. Write your own title, post and replies independently. Suggested weekday 8–10 AM PT; be available 4 hours. If ineligible, skip.
- [ ] **X** — [compose](https://x.com/compose/post), review the [current ten-post thread draft](../launch/x-thread.md), confirm release evidence and owner authorization, then attach the specified real images with alt text if publishing one thread. Suggested 9 AM PT/evening IST; reserve 45 minutes then check once later.
- [ ] **r/mcp** — [submit](https://www.reddit.com/r/mcp/submit), verify [current rules](https://www.reddit.com/r/mcp/about/rules/) and exact flair. If permitted, review the [current r/mcp worksheet](../launch/reddit-mcp.md), verify facts and obtain owner authorization before preparing the permitted submission; 8–11 AM PT; stay available 60–90 minutes. Otherwise skip.
- [ ] **MCP community Discord** — [official contributor policy](https://modelcontextprotocol.io/community/communication) prohibits marketing products/services; **do not post a launch there**. [discord-mcp-community.md](ready-to-post/discord-mcp-community.md) contains a permission inquiry only for a separately identified unofficial community whose rules allow one. Do not enter a fabricated showcase channel or DM members. If moderators explicitly permit a project announcement, use its actual showcase channel, disclose affiliation and answer questions for 30 minutes; otherwise skip.
- [ ] **Bluesky** — [compose](https://bsky.app/), copy [bluesky-post.md](ready-to-post/bluesky-post.md); attach the specified accessible image if available. Suggested 10 AM PT/evening IST; 30 minutes.
- [ ] **Mastodon** — use your own verified instance's compose page, e.g. [mastodon.social](https://mastodon.social/). Check instance-specific rules and AI disclosure; paste [mastodon-post.md](ready-to-post/mastodon-post.md) only where permitted. Suggested 10 AM PT, 30 minutes.

## Day 2: product launch, technical writing and editorial outreach

- [ ] **Product Hunt** — [submit](https://www.producthunt.com/posts/new) after account/eligibility checks. Review the [current launch fields](../launch/product-hunt.md) and confirm them against release evidence and owner authorization, upload the proposed assets only after capturing/confirming them, write the maker's first comment independently (AI-generated comments prohibited). Suggested weekday 12:01 AM PT / 1:31 PM IST during PST (12:31 PM IST during PDT), confirm current launch scheduling in the UI. Set aside 2 hours and check questions later in the day. Never ask for upvotes.
- [ ] **DEV** — [new article](https://dev.to/new), review the [current article draft](../launch/devto-article.md), run the source commands yourself, edit for accuracy and obtain owner authorization before publishing. Keep the AI disclosure in the text, use the truthful AI selector (Fully Autonomous if primarily generated; AI-Assisted only if substantively human-authored), change `published: false` to true only when ready. Suggested weekday 8–11 AM PT; stay available 60 minutes, answer in your own words.
- [ ] **Hashnode** — [open your blog dashboard](https://hashnode.com/), wait for the actual DEV canonical URL, then review the [current cross-post draft](../launch/hashnode-article.md), obtain owner authorization, retain disclosure and add the exact original published DEV URL as canonical. Suggested later that day or another day to avoid feed flooding; 45 minutes.
- [ ] **r/AI_Agents** — [submit](https://www.reddit.com/r/AI_Agents/submit), check [current rules](https://www.reddit.com/r/AI_Agents/about/rules/) and link/flair restrictions; if permitted, review the [current r/AI_Agents worksheet](../launch/reddit-aiagents.md), verify facts and obtain owner authorization before preparing the permitted submission; 8–11 AM PT, allow 60–90 minutes. Do not use comments to evade link restrictions.
- [ ] **r/LocalLLaMA** — [rules](https://old.reddit.com/r/LocalLLaMA/about/rules/), [current worksheet](../launch/reddit-localllama.md). Primarily AI-generated copy/code is restricted; recommend skip unless moderators confirm the project is eligible. Human writes independently if genuinely eligible; do not paste an AI-written post. Suggested 8–11 AM PT, 60–90 minutes.
- [ ] **r/ClaudeAI** and **r/LLMDevs** — read exact [channel decisions](platform-rules.md#mcp-communities-and-reddit); skip ClaudeAI absent genuine eligibility; LLMDevs only if current rules permit. No additional repetitive post drafted for these communities.
- [ ] **LinkedIn** — [feed composer](https://www.linkedin.com/feed/), review and paste [linkedin.md](ready-to-post/linkedin.md) from your account with a synthetic screenshot; weekday 9–11 AM IST or PT, reserve 30 minutes. Do not send promotional DMs or invitations.
- [ ] **Latent Space** — [official tips channel](https://latent.space/about/), review the [current Latent Space editorial draft](../launch/newsletter-pitches/latent-space.md) and seek owner authorization for one editorial email only if the published invitation still applies. Suggested weekday business hours PT; no chase emails, monitor a reply when available.
- [ ] **Ben's Bites** — [about and reader reply instructions](https://www.bensbites.com/about), [current Ben’s Bites editorial draft](../launch/newsletter-pitches/bens-bites.md). Use a genuine existing reader correspondence only if invited and relevant; do not subscribe just to blast a pitch. Weekday business hours; monitor response, no unsolicited follow-up.
- [ ] **TLDR AI** — [newsletter](https://tldr.tech/ai), [current TLDR AI editorial draft](../launch/newsletter-pitches/tldr-ai.md). No verified editorial submission route at drafting time. Verify a current invited editorial route, otherwise skip. Business hours in the publication's timezone; no bulk sends or sales inquiry.
- [ ] **Ahead of AI** — [publication](https://magazine.sebastianraschka.com/about), [current Ahead of AI editorial draft](../launch/newsletter-pitches/ahead-of-ai.md). No verified editorial submission route. Do not use general/business contact for an unsolicited pitch; verify invitation or skip. Weekday business hours; no follow-up campaign.

## After launch: listen rather than amplify

- [ ] Use [discussion playbook](discussion-playbook.md) to answer genuine questions; review actionable reports, not likes or star counts. Do not send generated replies to platforms that forbid them.
- [ ] When people have tried the release, publish the native [post-release poll](discussions/post-release-poll.md) through the owner GitHub UI. Ask for honest reasons, not recommendations as endorsements.
- [ ] Run `bash scripts/weekly-review.sh`; check the single awesome-list PR, honor maintenance feedback, and record only genuine outcomes. Do not merge external contributions yourself or request inclusion elsewhere to bypass a decision.

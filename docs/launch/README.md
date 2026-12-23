# mcp-lens: 48-hour launch plan

A solo-maintainer schedule for feedback and reproducible evaluation, not
a race for views. This supersedes the broader [community launch checklist](../community/launch-checklist.md)
for the first 48 hours of distribution. The project is self-hosted,
Apache-2.0, and can demonstrate its gateway locally with SQLite and a
single Rust gateway binary. Downstream tools are separate executables or
HTTP services; they may access networks or paid providers. The gateway
does not contain or run an LLM itself.

## LinkedIn warm-up

The separate [five-week LinkedIn strategy](linkedin/README.md) builds context before the 48-hour launch. Keep the LinkedIn release announcement for week five and only after the release and audience gates pass. Do not publish duplicate announcements.

## Release gate before hour zero

At preparation on 2026-12-23, the repository had no published tags or
GitHub Releases. Do not present the workspace version as a stable
release. No external post is scheduled or submitted by this PR.

- [ ] Merge the launch kit; follow the [release runbook](../release-runbook.md).
  Verify CI on the exact SHA, an immutable RC, all four native binaries and
  SHA256SUMS, and both GHCR architectures. Verify stable publication and
  installation before the launch clock starts.
- [ ] Review [ZAP non-high findings](https://github.com/ReyanshDixit/mcp-lens/actions/runs/51328713932/job/158570131065)
  (0 high, 1 medium, 5 low, 3 informational) and document dispositions.
  A successful pipeline is not a clean bill of security health.
- [ ] Repeat the [README source quick start](../../README.md#quick-start)
  on the release. The stock cost-stdio fixture's `tools/list` fallback
  is an empty object; it is a direct-call fixture, not proof that a
  discovery-first GUI can list tools. Use the separate launch demo
  with the named multi-server fixture for discovery and the real curl
  smoke for the stock example.
- [ ] Run the local [demo and recording guide](demo-video-script.md).
  The proposed 41 USD / 14 calls / three servers is a **synthetic**
  configured-rate exercise, not a real customer invoice, paid model
  session, loss incident or observed production spend. Never say
  "we lost $41 and couldn't attribute it." The demo is one workload
  across three independent protocol sessions, not a single MCP session.
- [ ] Use only the actual released build's screenshots, annotate synthetic
  data, review every claim and check links, account eligibility, current
  post rules, permitted flair/thread and AI-content restrictions.
- [ ] Update the [pinned GitHub pre-release discussion](https://github.com/ReyanshDixit/mcp-lens/discussions/24)
  with the [stable announcement draft](../community/discussions/announcement.md).
  Existing Q&A, ideas, recipes and native pricing poll are already
  live. Do not duplicate them. The post-release feedback poll can wait
  until people have genuinely tried the release.
- [ ] Verify the [external listing PR #603](https://github.com/punkpeye/awesome-mcp-devtools/pull/603)
  without contacting or pressuring its maintainers; it is not an accepted
  listing until independently merged. Do not start another list PR
  while it is open or within the seven-day budget.
- [ ] Read the [Reddit decision list](reddit-banlist.md) and
  [community policies](../community/platform-rules.md). Prefer
  silence over an ineligible post. HN and daily.dev reject generated
  content. For HN write independently; for daily.dev only use an eligible
  human-authored article. Some PH documentation discourages AI comments
  despite the newer FAQ permitting them; use a genuine maker response,
  review/disclose any assistance and follow the current rules.

## Time zone and publication budget

Start on a weekday (Tuesday through Thursday recommended) at
00:01 Pacific Time, after the preflight. In winter (PST) that is 13:31
IST; in PDT it is 12:31 IST. These are illustrative time slots, not
guaranteed optimal posting times.

Hour 0 is the Product Hunt launch slot. Times are Pacific, with each
row representing the next hour. Any slot can be skipped if eligibility,
energy or evidence is missing. Target **one** Reddit destination per
day at most, never identical cross-posts; for others, defer or skip.
Product Hunt and HN may both need active response time; if only one
is manageable, choose the venue where you can genuinely engage.
Do not sacrifice sleep or existing commitments to the schedule.

## Day 1 (hours 0–23)

| Hour / PT | Owner action and time budget |
| --- | --- |
| 00 / 00:01 | Open [Product Hunt](https://www.producthunt.com/posts/new); approved listing/media from [product-hunt.md](product-hunt.md). Maker first comment reviewed and in your own voice; 45 min. |
| 01 / 01:00 | Answer genuine PH questions, check gallery and install link (45 min); do not ask for votes. |
| 02 / 02:00 | Break; check for broken links only if needed (10 min). |
| 03 / 03:00 | No posting. Prepare your own HN text from [hacker-news.md](hacker-news.md) if eligible; 30 min maximum. |
| 04 / 04:00 | Break / existing commitments. |
| 05 / 05:00 | Reproduce one local call and verify screenshots / [demo-video-script.md](demo-video-script.md) (20 min). |
| 06 / 06:00 | Review and save [DEV article](devto-article.md) in [DEV editor](https://dev.to/new); confirm AI disclosure, factual snippets and canonical policy (30 min). |
| 07 / 07:00 | Publish DEV only after review; save its real URL for canonical cross-post. Respond for 30 min. |
| 08 / 08:00 | Optional [Show HN](https://news.ycombinator.com/submit) using independently human-authored title/body, not generated text. Stay available for 4 hours if submitted. |
| 09 / 09:00 | Publish one [X thread](x-thread.md) from [X composer](https://x.com/compose/post) if capacity allows (15 min); otherwise defer. Primary focus HN/PH responses. |
| 10 / 10:00 | HN/PH/DEV genuine technical questions (30–45 min); no automated replies. |
| 11 / 11:00 | Continue HN availability if submitted; optional short response to a real bug report (30 min). |
| 12 / 12:00 | Four-hour HN block ends; say when you are next available if needed, no guaranteed all-day promise. |
| 13 / 13:00 | End the active day; close notifications and rest. Move Reddit preflight to Day 2. |
| 14 / 14:00 | Sleep / rest; Bluesky is optional on Day 2. |
| 15 / 15:00 | No posting; sleep / existing commitments (next morning IST). |
| 16 / 16:00 | Sleep / rest. |
| 17 / 17:00 | Sleep / rest. |
| 18 / 18:00 | Sleep / rest. |
| 19 / 19:00 | Sleep / rest. |
| 20 / 20:00 | Sleep / rest. |
| 21 / 21:00 | Sleep / rest. |
| 22 / 22:00 | Sleep / rest. |
| 23 / 23:00 | Sleep / rest; no automated engagement. |

## Day 2 (hours 24–47)

| Hour / PT | Owner action and time budget |
| --- | --- |
| 24 / 00:00 | Wake when rested; review PH/DEV/HN replies and actionable issues (30 min). |
| 25 / 01:00 | Document genuine feedback in GitHub; use [discussion playbook](../community/discussion-playbook.md) (20 min). |
| 26 / 02:00 | Break; no posting. |
| 27 / 03:00 | Optional [Hashnode cross-post](hashnode-article.md) via [Hashnode dashboard](https://hashnode.com/), preserve AI disclosure and configure canonical to the real published DEV URL. If no original exists, defer (30 min). |
| 28 / 04:00 | Check [daily.dev worksheet](daily-dev-pitch.md). Do not submit the AI-drafted article; only share a genuinely independently written eligible article and avoid a duplicate in the feed. Otherwise skip. |
| 29 / 05:00 | No posting; existing commitments. |
| 30 / 06:00 | Prepare one approved Reddit destination using its file and current rules (15 min). No eligible community means skip. |
| 31 / 07:00 | Review [Latent Space pitch](newsletter-pitches/latent-space.md); one relevant editorial tip to the verified address if appropriate (10 min). |
| 32 / 08:00 | Optional one Reddit post or designated-thread comment: [r/mcp](reddit-mcp.md), [r/AI_Agents](reddit-aiagents.md), [r/LLMDevs](reddit-llmdevs.md), [r/RAG](reddit-rag.md), or eligible [r/MachineLearning](reddit-machinelearning.md) thread only. Check banlist; do not share more than one. |
| 33 / 09:00 | Stay available for honest Reddit comments for 45–60 min; optional [newsletter pitches](newsletter-pitches/) review only in remaining time. |
| 34 / 10:00 | [Mastodon post](bluesky-mastodon.md) if your chosen instance permits it, no promotional hashtags; 20 min. If Bluesky not posted on Day 1, choose one today rather than flooding both. |
| 35 / 11:00 | Answer technical questions from earlier posts (30 min). Do not solicit stars, likes or comments. |
| 36 / 12:00 | Optional one Ben's Bites reader reply if already invited and relevant, using [draft](newsletter-pitches/bens-bites.md); otherwise skip. |
| 37 / 13:00 | Review [TLDR AI](newsletter-pitches/tldr-ai.md), [Ahead of AI](newsletter-pitches/ahead-of-ai.md), and [Stratechery Talk](newsletter-pitches/stratechery-talk.md) invitation status. No verified route means **do not send**. |
| 38 / 14:00 | Optional record real synthetic demo using the beat sheet if not already captured; no need to publish in this window (30 min). |
| 39 / 15:00 | Record outcomes: reproducible installs, issues, feedback, and actual publication URLs. Stop distribution; do not chase vanity metrics. |
| 40 / 16:00 | Sleep / rest. |
| 41 / 17:00 | Sleep / rest. |
| 42 / 18:00 | Sleep / rest. |
| 43 / 19:00 | Sleep / rest. |
| 44 / 20:00 | Sleep / rest. |
| 45 / 21:00 | Sleep / rest. |
| 46 / 22:00 | Sleep / rest. |
| 47 / 23:00 | Sleep / rest; at end of 48 hours review after waking, no automatic extensions or repeat posts. |

Only add the [post-release poll](../community/discussions/post-release-poll.md)
when real users have actually had time to evaluate the released tool.
No need to generate activity just to fill a calendar slot.

## Do not do

- No vote buying, review manipulation, fake accounts, reciprocal
  engagement pods or manufactured testimonials.
- No automatic DMs, scraped contact lists, cold newsletter blasts,
  automated reposts or manufactured replies.
- No repeated self-promotion in a thread, disguised link placement,
  cross-post flood, or evading bans, flair or moderation.
- No tag, release, artifact, performance, customer, incident, security
  or compatibility claim without evidence. Do not claim the synthetic
  configured charge is an invoice or financial-grade ledger.
- No generated content where the platform prohibits it. Use the
  human-only worksheet or skip. Only the human posts.

## Missed platforms and why

| Considered | Inclusion or exclusion |
| --- | --- |
| Hacker News, Product Hunt, DEV, Hashnode | Included subject to release/eligibility and genuine participation; HN is a human-authoring worksheet, not AI submission. |
| daily.dev | Conditional only for a human-authored eligible DEV article; its actual rules exclude AI-generated/promotional submissions. |
| r/mcp, r/AI_Agents, r/LLMDevs, r/RAG | Conditional, current rules must be confirmed. Pick at most one for the plan, no launch if uncertain. |
| r/LocalLLaMA, r/ClaudeAI, r/MLOps, r/MachineLearning | Restricted or no verified eligibility: see [banlist](reddit-banlist.md). LocalLLaMA and MLOps prohibit generated content; Claude-specific contribution not established; MachineLearning designated discussion only if currently verified. |
| X, Bluesky, Mastodon | Included with owner account, review, no mass promotion; Mastodon chosen-instance rules and disclosure apply. |
| Latent Space, Ben's Bites, TLDR AI, Ahead of AI, Stratechery Talk | Editorial pitches only at a verified invited route; not a mailing blast. Unverified or ambiguous route must be skipped. |
| LinkedIn | Already has [approved-format draft](../community/ready-to-post/linkedin.md) from the community kit; deliberately outside the 48-hour budget unless substituted for an optional social slot. |
| MCP Contributor Discord, unofficial MCP Discord, Slack communities | Official contributor Discord forbids product marketing. No unofficial server/channel permission verified; only participate genuinely or ask through an invited moderator channel. No launch or unsolicited DMs. |
| Awesome lists, MCP Registry | One existing disclosed external PR only; do not spam new lists. Registry eligibility separate, do not fabricate a server identity. |
| YouTube / other video sites | The 60-second recording is a useful linkable asset, not a separate automated launch campaign. Publish manually only after review. |
| Indie Hackers, Lobsters, other catalogue or forum sites | Not verified for eligibility or rules; excluded until a relevant actual audience and current rules are established. |

If you know a platform not on this list, add it in a PR, with its actual
community rules, eligibility, audience fit and a non-spammy suggested
format. No platform is entitled to a post just because it exists.

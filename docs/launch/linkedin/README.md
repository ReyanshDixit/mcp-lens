# LinkedIn: five-post maintainer launch sequence

This is an editorial plan, not a publication or schedule. All posts are drafts for the maintainer's own account. The aim is useful conversations with engineers who operate MCP, not follower growth for its own sake. No account analytics were accessed. The assumed audience size is unverified.

## Start only when ready

- [ ] Merge this PR, review [the release gate](../README.md#release-gate-before-hour-zero), and decide whether to begin the warm-up. Do not publish any draft automatically.
- [ ] Establish a baseline using [personal creator analytics](https://www.linkedin.com/help/linkedin/answer/a703268): follower geography, median impressions and substantive replies on comparable recent posts.
- [ ] Reproduce the [synthetic demo](../demo-evidence.md); use only actual screenshots, labelled synthetic. No provider was charged $41. The experiment involved 14 calls, three independent MCP sessions, and a shared trace.
- [ ] Review each draft for the maintainer's own experience, accuracy, tone and AI assistance. LinkedIn [recommends disclosure when AI substantially contributes](https://www.linkedin.com/help/linkedin/answer/a1481496). The disclosure in these drafts should remain unless the owner genuinely rewrites them.
- [ ] Confirm availability to reply personally. Use the [posting checklist](post-checklist.md), [timing analysis](timing-analysis.md) and [hashtag research](hashtag-research.md).

The four weekly warm-ups precede the public launch announcement. Align week 5 with the [48-hour launch plan](../README.md) instead of repeating the same announcement across consecutive days. A source-only warm-up is fine after owner approval; the launch post is held until the stable release, native artifacts, verified checksums and container publication pass the release runbook. If the release is delayed, delay week 5. Do not represent a version number in Cargo.toml as a published release.

## Sequence

| Week | Draft | Story and purpose | Initial time (if audience unknown) | Evidence to collect |
| --- | --- | --- | --- | --- |
| 1 | [Problem](post-1-problem.md) | A real local, synthetic cost investigation | Wednesday 10:30 IST (slot A) | Substantive descriptions of the same problem |
| 2 | [Technical](post-2-technical.md) | How a call ID joins trace and cost | Wednesday 18:30 IST (slot B) | Technical questions, saves, link visits if available |
| 3 | [Story](post-3-story.md) | Lessons from actual design evolution | Wednesday 10:30 IST (A) | Replies that describe tradeoffs or deployment constraints |
| 4 | [Milestone](post-4-milestone.md) | Verified engineering checkpoint or real release milestone | Wednesday 18:30 IST (B) | Genuine trial interest, feedback on readiness |
| 5 | [Launch](post-5-launch.md) | Release, reproducible demo, one specific feedback ask | Better supported slot, Tue-Thu | Relevant trial feedback and attributable visits |

Move off holidays, exams or busy workdays; these are proposed relative weeks, not scheduled dates. If follower data strongly favors a region, use that region's two test slots instead (see timing analysis). The first two posts compare slots but differ in topic; weeks 3 and 4 repeat them. Do not infer a causal algorithm effect from four observations.

## Measure and decide

Record each post's format, slot, impressions, relevant replies (count unique people, omit your own replies), saves, and native link visits if exposed at 1h, 24h, and 7d. Compare like-for-like elapsed windows; mark unavailable metrics N/A. Meaningful replies per 1,000 impressions and attributable visits per impression matter more than raw reactions. One genuinely useful operator conversation beats many generic likes.

Proposed decision rule, not a benchmark: if after four posts there are fewer than two substantive responses from relevant readers and no credible evaluation interest, postpone the launch announcement, review content and audience fit, and spend time answering real engineering questions rather than increasing frequency. If replies surface an important correctness or security problem, investigate and resolve or disclose it before launch. If the audience is not ready, abandon the campaign for now rather than manufacturing engagement. Never manufacture a milestone.

## Do not do

- No engagement pods, vote or follower buying, automated DMs, automated comments, or unsolicited connection requests.
- No asking for likes or reposts. No generic mentions of influential people or organizations to borrow attention.
- No substantially identical post twice within a week. No follow-up post solely to compensate for low reach.
- No personal claims about an unverified timeline, customers, revenue, release status or stars.
- No pitching in unrelated threads and no copying this playbook's reply examples indiscriminately.

Other files: [vertical demo and carousel](video-script.md), [comment playbook](comment-playbook.md), [Open Graph checks](open-graph-check.md), and [posting checklist](post-checklist.md).

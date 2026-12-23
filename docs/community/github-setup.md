# GitHub community setup: verified state and owner commands

Checked 2026-12-23 on the public repository, main commit
`e5389b56c7152295fcf3d352c3543b22a5862957`. There were no Git tags or
GitHub Releases at the time of preparation. The code's workspace version
does not establish publication of v1.0.0.

## Completed GitHub-native work

GitHub CLI authentication was unavailable in the working environment.
The signed-in GitHub owner UI and the authorized GitHub repository
connection were used instead; no token was extracted from the browser.
Repository metadata was re-read from the GitHub API:

- Discussions enabled: true; existing default categories are Announcements,
  General, Q&A, Ideas, Show and tell, and Polls. No duplicate categories
  were created.
- Description: Self-hosted observability and cost attribution gateway for MCP tool calls
- Topics: ai-agents, cost-attribution, developer-tools, mcp,
  model-context-protocol, observability, opentelemetry, prometheus, rust,
  self-hosted, sqlite, tool-calling.
- Homepage: unset (no separate verified docs site).
- Social preview: no custom image; GitHub settings offered only upload.

The actual discussion index shows the pinned introduction and four
additional seed threads. Do not create duplicates.

| Discussion | Status |
| --- | --- |
| [Pre-release introduction #24](https://github.com/ReyanshDixit/mcp-lens/discussions/24) | Published by the owner account, globally pinned; explicitly not a stable release announcement |
| [Q&A opener #25](https://github.com/ReyanshDixit/mcp-lens/discussions/25) | Published |
| [Production ideas #26](https://github.com/ReyanshDixit/mcp-lens/discussions/26) | Published |
| [OIDC deployment recipes #27](https://github.com/ReyanshDixit/mcp-lens/discussions/27) | Published; recipes not claimed to be tested against live IdPs |
| [Pricing priorities poll #28](https://github.com/ReyanshDixit/mcp-lens/discussions/28) | Native poll with per-token, fixed per-call, per-duration and custom evaluator options; 0 votes at creation |
| [Stable release announcement draft](discussions/announcement.md) | Hold until verified stable release, then update/pin the existing pre-release announcement rather than duplicating it |
| [Post-release feedback poll](discussions/post-release-poll.md) | Hold until stable release is published and people have had a reasonable opportunity to try it |

One eligible awesome-list PR was opened, with explicit owner affiliation,
AI assistance and source-only status: [punkpeye/awesome-mcp-devtools #603](https://github.com/punkpeye/awesome-mcp-devtools/pull/603).
Verified open, unmerged, one README addition, zero deletions. This is a
submission, not acceptance or independent endorsement. See
[awesome-list audit](awesome-lists.md). No other list submission is permitted
within the seven-day submission budget or while this contribution is pending.

## Actual CLI output

```text
$ gh auth status
You are not logged into any GitHub hosts. To log in, run: gh auth login
exit=1

$ gh repo view ReyanshDixit/mcp-lens --json name,description,homepageUrl,repositoryTopics,hasDiscussionsEnabled
To get started with GitHub CLI, please run:  gh auth login
Alternatively, populate the GH_TOKEN environment variable with a GitHub API authentication token.
exit=4

$ gh discussion list --repo ReyanshDixit/mcp-lens
unknown command "discussion" for "gh"
exit=1
```

The unsupported command should not be reported as a successful discussion
list. The actual owner UI was used to list and verify the threads and native
poll. The GitHub CLI will require a local authenticated user session if
you want to run the equivalent read-only inspection:

```sh
gh auth login --hostname github.com --web --git-protocol https
gh auth status --hostname github.com
gh repo view ReyanshDixit/mcp-lens --json name,description,homepageUrl,repositoryTopics,hasDiscussionsEnabled
gh api graphql -f query='query { repository(owner:"ReyanshDixit",name:"mcp-lens") { discussionCategories(first:25) { nodes { id name slug } } discussions(first:25) { nodes { number title url category { name } } } } }'
```

The GraphQL queries list current categories and threads (not the
nonexistent built-in `gh discussion` command). Official docs:
[Discussions GraphQL API](https://docs.github.com/en/graphql/guides/using-the-graphql-api-for-discussions)
and [manage categories](https://docs.github.com/en/discussions/managing-discussions-for-your-community/managing-categories-for-discussions).
REST is appropriate for the repository flag, not a made-up REST
category-creation endpoint. If an owner needs to enable Discussions on
another copy, the actual setting command is:

```sh
gh api -X PATCH repos/ReyanshDixit/mcp-lens -F has_discussions=true
```

This is already complete here; do not rerun a write solely for verification.
Categories are managed at the Discussions index > Manage categories; choose
the category's name, icon, format (open discussion, Q&A, announcement,
poll) and description. Native poll creation requires the UI; a plain
GraphQL discussion does not establish poll choices.

## [HUMAN ACTION REQUIRED] Complete the release-dependent items

1. Follow [the release runbook](../release-runbook.md), including green RC
   and stable artifact verification. Do not publish a stable announcement
   because the workspace says v1.0.0.
2. Edit [the pinned thread](https://github.com/ReyanshDixit/mcp-lens/discussions/24)
   using the title and body of [the announcement draft](discussions/announcement.md),
   after confirming the release and links. Preserve the existing thread.
3. After people have had time to evaluate the stable build, open
   [New discussion](https://github.com/ReyanshDixit/mcp-lens/discussions/new/choose),
   choose Polls, use [the post-release poll](discussions/post-release-poll.md)
   and native poll fields. Do not vote for yourself or solicit votes.
4. Optional social preview (not uploaded): go to
   [repository Settings > General](https://github.com/ReyanshDixit/mcp-lens/settings),
   scroll to Social preview, choose Edit > Upload an image, and upload a
   1280 x 640 PNG. Recommended design: white background, black title
   "mcp-lens", short subtitle "Observability and cost attribution for MCP",
   and a cropped real synthetic dashboard screenshot with readable labels;
   use a simple border and whitespace, no invented badge, customer logo,
   stars or release claim. Verify the saved preview in Settings.

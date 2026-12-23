# Open Graph and LinkedIn preview

LinkedIn previews consume metadata in the rendered HTML response, not arbitrary text in README.md. GitHub generates repository-level Open Graph metadata; placing raw meta tags in a Markdown README is not the correct way to change it. The public repository has no separate project homepage configured as of the check.

## Actual public HTML observation (2026-12-23)

Fetched `https://github.com/ReyanshDixit/mcp-lens` with HTTP GET and `LinkedInBot/1.0` as User-Agent; no LinkedIn API calls or account access. HTTP 200, actual tags:

```text
og:title: GitHub - ReyanshDixit/mcp-lens: Self-hosted observability and cost attribution gateway for MCP tool calls
og:description: Self-hosted observability and cost attribution gateway for MCP tool calls - ReyanshDixit/mcp-lens
og:image: https://opengraph.githubassets.com/c52b250c6e2574182323542d66c0ed21e388c80a9368cfa2b266f8c9fa8d0226/ReyanshDixit/mcp-lens
og:image:width: 1200
og:image:height: 600
```

The returned PNG was fetched and visually inspected: it is GitHub's generic repository card with the owner's profile avatar, description, and repository counters, not a bespoke branded dashboard image. Therefore metadata is present but the desired custom social-preview artwork is not verified as configured; the observed image is generic. The URL and counters are dynamic and may change. Do not use them as proof of adoption.

Run the repeatable checker (curl and Python 3 required):

```sh
bash docs/og-preview-check.sh
bash docs/og-preview-check.sh https://github.com/ReyanshDixit/mcp-lens
```

The script reports HTTP status, effective URL, title, description, image and optional dimensions. It exits nonzero when HTTP retrieval fails or a required metadata field is missing. It is not a LinkedIn cache simulation, pixel render or guarantee that the crawler can retrieve the image. For a future landing page, pass its real public URL to the same script. No landing-page address has been invented.

## [HUMAN ACTION REQUIRED] customize and inspect

1. Capture a truthful crop of the local synthetic dashboard from the [recording guide](video-script.md). Create a 1280 x 640 PNG or JPG under 1 MB with the title "mcp-lens", subtitle "Self-hosted MCP observability and cost attribution", and a readable actual UI crop labelled "Synthetic demo". No profile data, fictional logos or invented usage numbers.
2. In the repository, open Settings > General > Social preview > Edit > Upload an image. Save the custom image only after owner review. [GitHub's instructions](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/customizing-your-repositorys-social-media-preview) specify size and accepted formats.
3. Rerun the checker and confirm the image is now the intended art.
4. Open [LinkedIn Post Inspector](https://linkedin.com/post-inspector/), paste the repository URL, select Inspect, and review the title, description, thumbnail and any crawl warnings. This is a human-only manual check; do not submit a LinkedIn post. [LinkedIn Help](https://www.linkedin.com/help/linkedin/answer/a6233775) explains that refreshing preview metadata affects new shares, not necessarily old posts.
5. For the two body-link posts, paste into the LinkedIn composer and preview mobile/desktop before publishing. Verify any subsequent real docs landing page separately.

Do not claim that the custom preview or LinkedIn's cached result has already been verified.

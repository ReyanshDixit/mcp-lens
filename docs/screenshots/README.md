# Dashboard screenshot comparison

These PNGs are real viewport screenshots of the running mcp-lens gateway,
not a recreated mockup. Every screenshot uses 1440 x 900 CSS pixels,
device scale factor 1, the same browser with UTC timezone and en-US locale.
The screenshot shows the top viewport; content below the fold and table
scrolling remain available in the actual page.

| Dashboard page | Before | After |
| --- | --- | --- |
| Summary | [Before](before-summary.png) | [After](after-summary.png) |
| Calls | [Before](before-calls.png) | [After](after-calls.png) |
| Call detail | [Before](before-call-detail.png) | [After](after-call-detail.png) |
| Servers | [Before](before-servers.png) | [After](after-servers.png) |
| Cost breakdown | [Before](before-cost.png) | [After](after-cost.png) |

## Deterministic fixture

The capture script starts the actual release gateway on a temporary
loopback listener with its own SQLite database. The gateway applies its
real migrations. The script seeds 50 deterministic synthetic cost events,
52 synthetic spans (including the selected call's root and child
hierarchy), and four servers, all within a fixed inclusive 24-hour range
from 2026-12-20 00:00:00 UTC to 2026-12-21 00:00:00 UTC. There are 39
successful calls, seven errors and four timeouts. The fixture uses fake
caller names and example.test email and HTTP addresses; no production or
personal records are involved. The archive server is disabled and no
external server is contacted by the fixture.

The summary, call list and cost breakdown use explicit epoch-millisecond
range parameters; the call list uses 20 rows per page. The detail page
uses deterministic tool-call ID
`00000000-0000-0000-0000-00000000041a`. The servers page shows the shared
configuration, which is not time-dependent. Before and after use identical
logical rows; the evidence files record their matching SHA-256.

## Reproduce

The script requires Python 3.11+, HTTPX and Playwright, and a compatible
Chromium installation. From the repository root:

```sh
python3 -m pip install httpx playwright
python3 -m playwright install chromium
python3 docs/screenshots/capture.py --binary /path/to/before-release-binary --label before
python3 docs/screenshots/capture.py --binary /path/to/after-release-binary --label after
```

If the Playwright-managed browser is unavailable, set
`CHROMIUM_EXECUTABLE` to an official local Chrome for Testing headless shell.
The actual captures used Chrome for Testing 151.0.7922.34 through
Playwright. The built-in Chromium wrapper lacked its executable, and the
Playwright CDN returned HTTP 403, so the official Chrome for Testing
storage archive was downloaded and successfully rendered locally.

The browser capture checks actual HTTP 200 responses, expected page
headings, Content-Security-Policy, no script elements, zero external
requests and zero page/console errors. For the updated summary it also
checks that both accessible SVG charts have the expected number of direct
rect children with positive rendered geometry. The updated pages are
checked at 390px viewport width without producing additional PNGs.

The accompanying [before evidence](before-evidence.json) and
[after evidence](after-evidence.json) record the precise binary digest,
fixture digest, routes, HTTP headers, and browser checks. The capture
script cleans up its temporary gateway and database after each run.

## Observed results

The baseline executable was built from clean main
`21bae85feadf5b88dc9e0647801b9db7ef95226d` before Task 6 changes. The after
screenshots use the final rebuilt Task 6 executable. Their SHA-256 values
are recorded in the evidence JSON. Both runs used the same logical fixture
digest `993981e6e62cba942db8fdf3fe82624cfecccac5d6c648803a3f73394e9c4870`.

All ten screenshot captures completed with HTTP 200, zero observed
console/page errors, no external requests, and graceful gateway exit code
0. Every PNG is exactly 1440 x 900. The CSP response header was unchanged:

```text
default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'
```

The visual comparison shows the simplified neutral cards, clearer table
and filter hierarchy, more prominent navigation state and legible status
badges. The summary now includes two compact SVG charts. The initial
after capture exposed a real SVG markup issue: the rectangles existed
in the DOM but were nested inside an unclosed line element, and their
bars did not visibly render. The SVG markup was corrected, the actual
gateway rebuilt, and all after images were recaptured. The browser
visibility check now confirms that each chart has 50 direct child
rectangles, all 50 rendered with nonzero dimensions and visible fill.
Both charts have role img and nonempty accessible titles/descriptions,
and their bottom edge is at approximately 844px, within the 900px
viewport. The calls bars are approximately 127.8px high; the cost bars
range from 1.9px to 127.8px, matching the synthetic increasing costs.

All five updated routes also had document scroll width equal to viewport
width (390px) in the responsive check. At that width both SVGs were
324px wide within their 358px containers. This validates the sampled
responsive layout, not every possible viewport, font or browser.

Independent live curl checks for both the default and explicit-range summary
are recorded in [live curl evidence](live-curl-evidence.json). Both returned
HTTP 200 with the same CSP; the historical fixture is outside the default
current-time range, while the explicit range rendered 50 bars per chart.

# MCP client compatibility matrix

mcp-lens accepts inbound **session-aware Streamable HTTP** MCP. It can
forward to stdio or Streamable HTTP downstreams. It does not itself expose
an inbound stdio server, provide native authorization discovery, or
guarantee support for post-2025-11-25 protocol changes. The client, transport,
protocol version, OS and effective ingress policy must all be recorded
when testing. A successful fixture test is not a vendor certification.

| MCP Client | MCP Server Transport | Tested (yes/no) | Version | Notes |
| --- | --- | --- | --- | --- |
| mcp-lens native fixture | stdio downstream; HTTP gateway inbound | Yes | rmcp 3.16.0 / MCP 2025-11-25 | Actual multi-server fixture initialization, list/call and isolated session tokens. |
| mcp-lens native fixture | Streamable HTTP downstream and inbound | Yes | rmcp 3.16.0 / MCP 2025-11-25 | Actual HTTP fixture initialization, list/call and per-server isolation. |
| Claude Desktop | stdio via optional reviewed stdio-to-HTTP adapter | No | Not tested | [HUMAN ACTION REQUIRED] Gateway has no direct inbound stdio. Follow the local adapter procedure below. |
| Claude Desktop | remote HTTP connector through authenticated HTTPS ingress | No | Not tested | [HUMAN ACTION REQUIRED] Follow the remote connector procedure below with explicitly approved ingress. |
| Cline | stdio via optional reviewed stdio-to-HTTP adapter | No | Not tested | [HUMAN ACTION REQUIRED] Follow the local adapter procedure below; direct inbound stdio is unsupported. |
| Cursor local agent | Streamable HTTP | No | Not tested | [HUMAN ACTION REQUIRED] Follow the local HTTP configuration below. |
| mcp-lens with DeepWiki public server | HTTPS Streamable HTTP downstream | Yes (transport only) | DeepWiki 4.0.2 / MCP 2025-11-25 | Actual initialize, tools/list and forwarding a downstream tool error; successful wiki retrieval not verified. See dated result below. |
| Other external public MCP servers | Depends on endpoint | No | Not tested | A reachable URL is not compatibility evidence. |

## Native platform verification

See the [native platform checks](stability-gates.md#native-platform-checks) for the CI matrix and explicitly excluded POSIX and Docker cases. A scheduled CI job is not evidence of a passing platform until it finishes. Windows source-build verification is separate from published release assets.

## Evidence for the built-in fixture

In `crates/mcp-lens-gateway/tests/multi_server.rs`,
`actual_binary_routes_isolated_servers_and_partial_failure` starts the
gateway with separate named stdio and HTTP fixtures, initializes using
protocol version `2025-11-25`, checks distinct session IDs, rejects
cross-path reuse, and verifies each tool list and call. Run the exact test:

```sh
cargo fetch --locked
cargo test --release --locked --frozen -p mcp-lens-gateway --test multi_server \
  actual_binary_routes_isolated_servers_and_partial_failure -- --exact
```

The test exercises the actual gateway binary, fixture subprocess and HTTP
fixture endpoint without third-party accounts. Record the current commit
and command output, not just the presence of test source. The stability
smoke harness also uses a fresh env-only stdio deployment:

```sh
cargo build --release --workspace --locked --frozen
bash scripts/run-stability-smokes.sh 1
```

## Public HTTP compatibility observation (2026-12-23)

The [official DeepWiki documentation](https://github.com/CognitionAI/deepwiki)
identifies its no-auth public Streamable HTTP endpoint:
`https://mcp.deepwiki.com/mcp`. A direct generic initialize request
returned HTTP 200, protocol version `2025-11-25` and serverInfo DeepWiki
4.0.2. The actual local gateway was then configured with this downstream.
The initial startup probe was down and a subsequent request recheck recovered.
An earlier client-side parser attempt failed on an empty SSE data line
despite the gateway logging HTTP 200 for the session start; the retry
correctly skipped empty lines. That parser error is not a confirmed gateway
failure.

| Gateway operation | Observed result |
| --- | --- |
| Initialize | HTTP 200; DeepWiki 4.0.2; negotiated `2025-11-25`. |
| Initialized notification | HTTP 202. |
| tools/list | HTTP 200; `ask_wiki_question`, `read_wiki_contents`, `read_wiki_structure`. |
| tools/call | HTTP 200 with downstream `isError: true` (`Repository not found`) for the read-only `read_wiki_structure` request concerning the public `modelcontextprotocol/specification` repository, which was not indexed. The returned error was forwarded; content retrieval success is not verified. |
| Final readiness | The public-docs route recovered from down to up. |
| Session DELETE and shutdown | HTTP 202 and gateway process exit 0. |

A subsequent optional read-only check using the public `facebook/react` repository did not reach the tool: the gateway returned HTTP 503 `downstream_unavailable` during initialization after the startup/recheck connection timed out. The gateway exited 0. This confirms that remote availability varies and is not evidence of successful wiki retrieval.

This is a partial application-compatibility result: actual session-aware
HTTP lifecycle, discovery and error forwarding succeeded, but the
downstream tool did not retrieve wiki content. It is not a claim that all
DeepWiki operations, versions or external MCP services work. No user data,
credentials, destructive operation, security scanner or failure-injection
probe was sent to the public endpoint.

## Local test fixture for manual clients

[HUMAN ACTION REQUIRED] In an isolated source checkout, build the current
release binary, then start a disposable environment-only gateway. The
following uses port 18080; choose an unused loopback port and update the
client URLs if necessary. It contains no live customer data and only
offers fixture operations.

```sh
cargo fetch --locked
cargo build --release --workspace --locked --frozen
REPO="$(pwd)"
WORK="$(mktemp -d)"
ARGS="$(python3 -c 'import json,sys; print(json.dumps(sys.argv[1:]))' \
  "$REPO/crates/mcp-lens-gateway/tests/fixtures/multi_server_stdio.py" \
  fixture echo "$WORK/hang")"
(
  cd "$WORK"
  env -i PATH="$PATH" \
    MCP_LENS_HOST=127.0.0.1 MCP_LENS_PORT=18080 \
    MCP_LENS_DB_PATH="$WORK/fixture.db" \
    MCP_LENS_DOWNSTREAM_COMMAND=python3 \
    MCP_LENS_DOWNSTREAM_ARGS="$ARGS" MCP_LENS_SERVER_NAME=fixture \
    OTEL_EXPORTER_OTLP_TRACES_ENDPOINT=http://127.0.0.1:1/v1/traces \
    "$REPO/target/release/mcp-lens-gateway"
)
```

In a second terminal verify `curl -fsS http://127.0.0.1:18080/healthz` and
`curl -fsS http://127.0.0.1:18080/readyz`, then open
`http://127.0.0.1:18080/`. The configured path is
`http://127.0.0.1:18080/mcp/fixture`. The fixture's `echo` tool returns
`fixture:echo`. Its `hang` tool intentionally does not respond; do not
invoke it for a simple compatibility check. Stop the gateway with Ctrl-C
when done and remove the disposable work directory after checking
observations. This local test intentionally does not require a reachable
external OTLP collector.

### Claude Desktop local stdio

[HUMAN ACTION REQUIRED] The desktop client can launch local stdio servers.
mcp-lens is an HTTP listener, not a stdio command. To test a desktop stdio
client with the gateway, separately review, install and pin a stdio-to-HTTP
adapter compatible with stateful Streamable HTTP. No adapter is shipped
or automatically installed by mcp-lens. An example is the open-source
`mcp-remote` adapter; consult its own configuration and security guidance.
Do not trust arbitrary package versions or run auto-install commands in
production. Assuming a reviewed installed adapter with that CLI, back up
Claude Desktop's MCP configuration and add a single named server through
Settings > Developer > Edit Config (or the local MCP settings in your
installed version):

```json
{
  "mcpServers": {
    "mcp-lens-fixture": {
      "command": "/absolute/path/to/reviewed/mcp-remote",
      "args": ["http://127.0.0.1:18080/mcp/fixture", "--allow-http", "--transport", "http-only"]
    }
  }
}
```

Replace the command with the actual absolute path to the reviewed
installation. The `--allow-http` example is for loopback testing only.
Restart the client, verify tool discovery and manually authorize a
call to `echo`. Inspect MCP logs in Settings if initialization fails.
Record the adapter and desktop versions, negotiated protocol version,
result and corresponding dashboard observation. If direct stdio alone is
required, mark that topology unsupported rather than passing it via an
adapter.

### Claude Desktop remote HTTP

[HUMAN ACTION REQUIRED] Remote custom connectors are connected from
Anthropic's infrastructure, even when configured in Claude Desktop. Local
`127.0.0.1` is not reachable from that service. Only use this variant
after provisioning a separately approved public HTTPS ingress with
authenticated, tightly restricted test fixture access. Do not expose the
plaintext gateway, a production downstream or operator credentials.

In the client's Connectors settings choose Add custom connector, enter
the authorized HTTPS MCP route (e.g. `https://mcp-test.example.com/mcp/fixture`
after substituting your owned hostname), and select the authentication
mode approved for that test endpoint. The gateway itself does not
implement MCP OAuth registration/discovery; any required token validation
or OAuth metadata must be provided by ingress. The browser-cookie recipes
do not by themselves prove cloud-connector compatibility. Use a dedicated
short-lived test credential via the client's protected credential flow,
not a real production API token in a JSON file. Connect, inspect tools and
manually invoke `echo`. Verify the same response and observations,
then revoke access and remove the test connector. Do not proceed if no
approved ingress is available.

### Cline local stdio

[HUMAN ACTION REQUIRED] Open Cline's MCP Servers > Configure (or open
the documented MCP settings JSON for your installed Cline). As for Claude
Desktop, use a reviewed local stdio-to-HTTP adapter, not
`mcp-lens-gateway` as a stdio subprocess. Merge the entry below into
the existing `mcpServers` object:

```json
{
  "mcpServers": {
    "mcp-lens-fixture": {
      "type": "stdio",
      "command": "/absolute/path/to/reviewed/mcp-remote",
      "args": ["http://127.0.0.1:18080/mcp/fixture", "--allow-http", "--transport", "http-only"],
      "disabled": false,
      "autoApprove": []
    }
  }
}
```

Restart/reload the MCP server, keep tool auto-approval off and manually
approve only the dummy `echo` tool. Record the client/adapter version,
protocol negotiation, response and dashboard observation. Cline also
supports direct Streamable HTTP; in versions supporting this, a separate
direct test can specify `"type": "streamableHttp"` and the fixture URL.
That direct test does not prove inbound stdio support.

### Cursor local HTTP

[HUMAN ACTION REQUIRED] Add a project-specific entry in
`.cursor/mcp.json` (or merge into the global `~/.cursor/mcp.json`)
for a local agent:

```json
{
  "mcpServers": {
    "mcp-lens-fixture": {
      "url": "http://127.0.0.1:18080/mcp/fixture"
    }
  }
}
```

Confirm the server is enabled in Cursor's MCP settings. Manually
approve the dummy tool call; observe `fixture:echo`. Verify the
dashboard shows the routed fixture tool and inspect client diagnostics
if negotiation fails. Do not send the local URL to a cloud agent or
enable a tunnel to expose the gateway just for this test.

## Acceptance record

For each manual client, record:

- Exact gateway commit, client and optional adapter version; OS, transport
  and test date.
- Successful initialize and negotiated version, with a session ID
  preserved across requests (redact session IDs from published logs).
- Tool list includes `echo`; manual call returns `fixture:echo`.
- One corresponding call observation, correct server and tool name,
  and trace/cost correlation (allow asynchronous local persistence).
- Any unexpected authentication prompts, fallback/deprecated transport,
  version mismatch, or unsupported discovery behavior. Mark failures,
  skips and unsupported topologies explicitly; never infer vendor support
  from the native fixtures alone.

References:
[Claude local MCP documentation](https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop),
[Claude remote MCP connector documentation](https://support.claude.com/en/articles/11175166-get-started-with-custom-connectors-using-remote-mcp),
[Cline MCP documentation](https://docs.cline.bot/mcp/mcp-overview),
[Cursor MCP guide](https://cursor.com/guides/coding-agent-mcp),
[mcp-remote adapter documentation](https://github.com/punkpeye/mcp-remote).

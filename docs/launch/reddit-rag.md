# r/RAG: unresolved posting rules

**HOLD: Do not publish this draft or its link.** The [official rules page](https://www.reddit.com/r/RAG/about/rules/) did not expose the current complete rules in the available public view, and the unauthenticated rules JSON returned HTTP 403 with a network-security block. Verify directly with the current subreddit rules, including any contribution ratio, Flair, AI policy, link restrictions, and designated thread. If this gateway is not sufficiently relevant to a retrieval-specific demonstration, skip. Confirm a public stable v1.0.0 and rerun the quick start first.

**Proposed flair:** Technical Discussion only if permitted and available. **Timing:** If cleared, use the designated thread or a weekday 8–11 a.m. Pacific. Only include the repo link if the rules permit.

**Proposed title:** Tracing a retrieval tool failure separately from answer quality

**Conditional body:**

I maintain mcp-lens, an Apache-2.0 gateway for observing MCP calls. This only applies to a RAG setup where retrieval is exposed as an MCP tool. It doesn't replace a vector store, reranker, or evaluation harness.

Consider one test case with two deliberately different outcomes. In the first, the retrieval service returns a JSON-RPC error or reaches its timeout. In the second, the tool succeeds but returns documents that are irrelevant to the question. Both may produce a weak answer. The first is an operational failure that should appear in the tool trace; the second needs a retrieval-quality check against the actual documents. A successful span can't tell you whether top-k relevance was good.

The gateway accepts Streamable HTTP from the client, routes to a stdio or HTTP downstream, and links a tool-call span to a cost event. SQLite keeps the gateway observations on infrastructure you operate. Costs reflect tool-supplied data or configured pricing; the gateway doesn't see model usage hidden inside the retrieval service.

If your stack already exposes retrieval via MCP, you can reproduce the comparison with a test tool that first returns an error and then returns an irrelevant document. Check transport outcomes in the trace and score relevance separately.

Disclosure: I maintain the project; this write-up was drafted with AI assistance.

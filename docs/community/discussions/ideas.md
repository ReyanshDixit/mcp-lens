<!-- Published in Ideas: https://github.com/ReyanshDixit/mcp-lens/discussions/26. Do not repost. -->
# What's missing before you'd deploy mcp-lens in production?

This is a request for practical deployment feedback while mcp-lens is still preparing its first stable release. The gateway is self-hosted and currently relies on an authenticated TLS reverse proxy; observations are best effort, and the session-aware MCP routing does not provide tenant isolation.

Which gap would stop you from deploying it: built-in authentication, durable observation delivery, stateless MCP support, multi-tenant isolation, or something else?

If you can, describe your deployment shape and what you would consider an acceptable first implementation. No need to share confidential architecture or customer data.

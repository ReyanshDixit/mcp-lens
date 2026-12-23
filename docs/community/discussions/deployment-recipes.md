<!-- Published in Show and tell: https://github.com/ReyanshDixit/mcp-lens/discussions/27. Do not repost. -->
# Deployment recipes: nginx + oauth2-proxy vs Caddy vs Traefik for OIDC-fronting mcp-lens — which do you use?

The repository includes three documented reverse-proxy patterns for TLS and OIDC integration: [nginx + oauth2-proxy](https://github.com/ReyanshDixit/mcp-lens/blob/main/docs/auth/nginx-oauth2-proxy.md), [Caddy](https://github.com/ReyanshDixit/mcp-lens/blob/main/docs/auth/caddy-oidc.md), and [Traefik](https://github.com/ReyanshDixit/mcp-lens/blob/main/docs/auth/traefik-forward-auth.md). These are deployment recipes, not a claim that live identity-provider setups were tested.

The proxy is the trust boundary. mcp-lens does not authenticate callers itself; identity headers and request metadata require appropriate ingress policy.

Which proxy pattern do you use, and what would you change in these recipes? If showing a setup, redact hostnames, tokens, certificates, and caller data.

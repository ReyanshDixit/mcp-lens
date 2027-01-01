# Caddy forward_auth with a Keycloak OIDC adapter

Caddy's `forward_auth` checks an authentication endpoint; it does not turn a
Keycloak login or token URL into an authorization endpoint. Use OAuth2 Proxy
as the OIDC relying party and forward-auth adapter, backed by Keycloak. The
[nginx recipe](nginx-oauth2-proxy.md#prerequisites) contains the exact
Keycloak client setup and [OAuth2 Proxy configuration](nginx-oauth2-proxy.md#oauth2-proxy)
shared by this recipe. Do not run nginx for this variant.

## Gateway and prerequisites

Use the same single-host topology and example DNS names as the nginx recipe.
Caddy 2 must be able to obtain and renew its HTTPS certificate for
`mcp.example.com` (public 80/443 for ACME HTTP/TLS validation, or configure your
own trusted certificate). Run OAuth2 Proxy privately at 127.0.0.1:4180 with
the shared configuration and a real downstream in mcp-lens. Merge:

```toml
[listener]
host = "127.0.0.1"
port = 8080
mcp_path = "/mcp"
allowed_hosts = ["mcp.example.com"]
allowed_origins = ["https://mcp.example.com"]
```

Allow the exact public browser origin, including its HTTPS scheme and effective
port. Forward the real incoming `Origin` header to the gateway unchanged; do not
strip or rewrite it to circumvent origin checks. Native MCP clients without an
Origin header remain supported. Authentication and CSRF protection still belong
at the ingress and authentication adapter.

## Caddyfile

```caddyfile
mcp.example.com {
    @login path /oauth2/*
    handle @login {
        route {
            request_header -X-Caller-Subject
            request_header -X-Caller-Email
            request_header -X-Caller-Role
            request_header -X-Auth-Request-Redirect
            request_header -X-Forwarded-Uri
            reverse_proxy 127.0.0.1:4180
        }
    }

    handle {
        route {
            request_header -X-Caller-Subject
            request_header -X-Caller-Email
            request_header -X-Caller-Role

            forward_auth 127.0.0.1:4180 {
                uri /oauth2/auth
                copy_headers X-Auth-Request-User>X-Caller-Subject X-Auth-Request-Email>X-Caller-Email
            }

            request_header X-Caller-Role mcp-operators
            reverse_proxy 127.0.0.1:8080 {
                header_up Host mcp.example.com
                header_up -Authorization
                header_up -Cookie
                flush_interval -1
                transport http {
                    response_header_timeout 60s
                }
            }
        }
    }
}
```

```sh
caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile
caddy reload --config /etc/caddy/Caddyfile --adapter caddyfile
```

The `route` blocks preserve the security-sensitive execution order. Incoming
identity headers are removed before authentication; only the successful
auth response can supply the mapped subject and email. The assigned role
represents the group policy enforced by OAuth2 Proxy, not an arbitrary
client-supplied role. Caddy's automatic HTTPS terminates TLS and its default
forwarded-header policy does not trust arbitrary external proxies. Keep that
default unless a separate trusted ingress is explicitly configured. The
upstream timeout must exceed the configured downstream response deadline;
SSE responses are flushed promptly and headers, including MCP session and
protocol headers, are preserved.

Sign in explicitly at `https://mcp.example.com/oauth2/start?rd=%2F`. Unauthenticated
gateway requests return the auth endpoint's denial, rather than a gateway
response. See the shared [acceptance tests and security boundary](nginx-oauth2-proxy.md#security-boundary-and-acceptance-tests).
The cookie-based authentication recipe is not MCP OAuth discovery or JWT
bearer validation. Apply the same secure secret storage, CSRF/origin controls,
operator-group restrictions and rate/body/concurrency limits.

## Security boundary

The backend HTTP connection is same-host loopback only; never expose port
8080 or 4180 publicly. Caddy and the OIDC adapter are the authentication
boundary. `X-Caller-Subject` maps the authenticated user value,
`X-Caller-Email` the verified email, and `X-Caller-Role` the locally assigned
operator-group label. These are attribution metadata in mcp-lens, not
authorization. The subject is not guaranteed to be the immutable OIDC sub.

mcp-lens prefers body `params._meta.identity` to these headers. Caddy's
forward_auth does not parse the JSON body and cannot guarantee attribution
for untrusted clients. Only use managed trusted MCP clients with this setup,
or add upstream protocol-aware rejection/replacement of that body identity
from verified claims before accepting untrusted requests. Authenticate every
MCP request and bind session tokens to principals at the upstream policy
layer if clients are not mutually trusted. Do not claim tenant isolation,
independently verified billing or authenticated audit identity.

References: [Caddy forward_auth](https://caddyserver.com/docs/caddyfile/directives/forward_auth),
[Caddy route](https://caddyserver.com/docs/caddyfile/directives/route),
[Caddy reverse_proxy](https://caddyserver.com/docs/caddyfile/directives/reverse_proxy).

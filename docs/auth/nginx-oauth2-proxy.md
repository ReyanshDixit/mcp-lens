# nginx with OAuth2 Proxy and Keycloak OIDC

This recipe authenticates an operator group through Keycloak using OAuth2 Proxy
as the OIDC relying party. nginx terminates TLS and performs an auth subrequest
before forwarding any mcp-lens path. All members of this group can access the
dashboard, metrics and configured MCP tools. Do not grant this group to clients
that should only invoke selected tools.

## Prerequisites

- One host running nginx with the `http_auth_request_module`, OAuth2 Proxy
  7.14-compatible configuration and mcp-lens. Install maintained patch releases
  and verify their configuration against the vendor's current documentation.
- DNS `mcp.example.com` pointing at nginx, a valid certificate and private key
  at `/etc/ssl/mcp/fullchain.pem` and `/etc/ssl/mcp/privkey.pem`.
- A reachable HTTPS Keycloak realm at
  `https://id.example.com/realms/engineering`. Replace both example domains.
- In Keycloak, create a confidential OpenID Connect client `mcp-lens` with
  Standard Flow enabled and exactly the redirect URI
  `https://mcp.example.com/oauth2/callback`. Require PKCE S256, disable
  unnecessary flows, and store the client secret outside version control.
  Configure a Group Membership mapper in the ID token (claim `groups`, full
  path disabled), verified email and the required scopes. Assign users to
  `mcp-operators` only if they can access every gateway route. Restrict client
  access in the IdP; do not issue credentials to unauthorized clients.

## Gateway

Merge these listener settings into your existing `mcp-lens.toml` (keep its
real downstream definitions and other settings):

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

Start mcp-lens using the normal configuration. Keep port 8080 and the auth
listener private; only nginx's 443 port is exposed. The example supports a
private same-host HTTP hop to the gateway, never arbitrary plaintext network
access. If deploying containers, isolate the private network and publish only
the TLS ingress.

## OAuth2 Proxy

Create `/etc/oauth2-proxy/oauth2-proxy.cfg`:

```toml
provider = "oidc"
oidc_issuer_url = "https://id.example.com/realms/engineering"
client_id = "mcp-lens"
client_secret_file = "/etc/oauth2-proxy/client.secret"
redirect_url = "https://mcp.example.com/oauth2/callback"
scope = "openid profile email"
oidc_groups_claim = "groups"
allowed_groups = ["mcp-operators"]
email_domains = ["*"]
code_challenge_method = "S256"
insecure_oidc_skip_nonce = false
insecure_oidc_allow_unverified_email = false

http_address = "127.0.0.1:4180"
reverse_proxy = true
trusted_proxy_ips = ["127.0.0.1/32"]
real_client_ip_header = "X-Forwarded-For"
whitelist_domains = ["mcp.example.com"]
upstreams = ["static://202"]
set_xauthrequest = true
pass_access_token = false
pass_authorization_header = false
set_authorization_header = false
pass_basic_auth = false
skip_jwt_bearer_tokens = false
cookie_name = "__Host-mcp_lens"
cookie_secret_file = "/etc/oauth2-proxy/cookie.secret"
cookie_secure = true
cookie_httponly = true
cookie_samesite = "lax"
cookie_path = "/"
cookie_expire = "30m"
cookie_refresh = "0"
```

Only the loopback reverse proxy can supply forwarded client-address headers.
The explicit redirect allowlist restricts post-login destinations to this host.
The wildcard email-domain setting permits verified email addresses from the
group-restricted realm; the group requirement is the authorization decision,
not the email domain. Restrict domains as appropriate. The client secret file
contains the actual Keycloak secret without a trailing newline. Generate the
cookie key as a raw 32-byte file accessible only by the service account:

```sh
umask 077
dd if=/dev/urandom of=/etc/oauth2-proxy/cookie.secret bs=32 count=1
oauth2-proxy --config=/etc/oauth2-proxy/oauth2-proxy.cfg --config-test
oauth2-proxy --config=/etc/oauth2-proxy/oauth2-proxy.cfg
```

Provision file ownership for the dedicated unprivileged service user and run
the process under a supervisor. For larger OIDC sessions, configure OAuth2
Proxy's Redis-backed session store to avoid oversized/split authentication
cookies. These examples deliberately disable cookie refresh; users must
reauthenticate when the short session expires.

## nginx

Install this server configuration under nginx's `http` context, replacing the
certificate paths and hostname as needed. Configure a rejecting default
virtual host on the public listener so unmatched Host/SNI values cannot select
this application. Redirect HTTP to HTTPS only if port 80 is open.

```nginx
server {
    listen 80;
    server_name mcp.example.com;
    return 308 https://mcp.example.com$request_uri;
}

server {
    listen 443 ssl;
    server_name mcp.example.com;
    ssl_certificate /etc/ssl/mcp/fullchain.pem;
    ssl_certificate_key /etc/ssl/mcp/privkey.pem;
    ssl_protocols TLSv1.2 TLSv1.3;
    client_max_body_size 1m;

    location = /oauth2/auth {
        internal;
        proxy_pass http://127.0.0.1:4180;
        proxy_pass_request_body off;
        proxy_set_header Content-Length "";
        proxy_set_header Host mcp.example.com;
        proxy_set_header X-Original-URL https://mcp.example.com$request_uri;
        proxy_set_header X-Forwarded-Host mcp.example.com;
        proxy_set_header X-Forwarded-Proto https;
        proxy_set_header X-Forwarded-For $remote_addr;
        proxy_set_header X-Forwarded-Uri $request_uri;
        proxy_set_header X-Auth-Request-Redirect "";
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Caller-Subject "";
        proxy_set_header X-Caller-Email "";
        proxy_set_header X-Caller-Role "";
    }

    location /oauth2/ {
        proxy_pass http://127.0.0.1:4180;
        proxy_set_header Host mcp.example.com;
        proxy_set_header X-Forwarded-Host mcp.example.com;
        proxy_set_header X-Forwarded-Proto https;
        proxy_set_header X-Forwarded-For $remote_addr;
        proxy_set_header X-Forwarded-Uri $request_uri;
        proxy_set_header X-Auth-Request-Redirect "";
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Caller-Subject "";
        proxy_set_header X-Caller-Email "";
        proxy_set_header X-Caller-Role "";
    }

    location / {
        auth_request /oauth2/auth;
        auth_request_set $caller_subject $upstream_http_x_auth_request_user;
        auth_request_set $caller_email $upstream_http_x_auth_request_email;

        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Connection "";
        proxy_set_header Host mcp.example.com;
        proxy_set_header X-Forwarded-Host mcp.example.com;
        proxy_set_header X-Forwarded-Proto https;
        proxy_set_header X-Forwarded-For $remote_addr;
        proxy_set_header X-Caller-Subject $caller_subject;
        proxy_set_header X-Caller-Email $caller_email;
        proxy_set_header X-Caller-Role mcp-operators;
        proxy_set_header Authorization "";
        proxy_set_header Cookie "";
        proxy_buffering off;
        proxy_request_buffering off;
        proxy_cache off;
        proxy_read_timeout 3600s;
    }
}
```

```sh
nginx -t
nginx -s reload
```

The subject is OAuth2 Proxy's authenticated user value (not necessarily the
OIDC `sub` claim), email is its verified email value, and role is the locally
assigned operator-group label. If immutable subjects are needed, verify the
IdP/adapter returns a stable issuer-qualified identifier; do not assume
usernames or email addresses are immutable. Missing identity values must never
be taken from the original client headers.

Sign in explicitly at
`https://mcp.example.com/oauth2/start?rd=%2F`. Requests to the gateway without a
valid cookie are denied, not sent to an HTML login redirect. This matters for
MCP clients. The recipe is session-cookie based and is suitable for managed
clients capable of obtaining and sending the session cookie. It is not
automatic MCP OAuth discovery or a token-only service-to-service recipe.
Before allowing bearer clients, configure and test a dedicated JWT-validating
adapter that enforces signature, issuer, audience, expiry and the same
authorization policy; do not merely pass arbitrary Authorization headers or
turn on a bearer bypass. For cookie-authenticated browser tool calls, enforce
CSRF/origin restrictions at ingress.

## Security boundary and acceptance tests

TLS ends at nginx. mcp-lens trusts `X-Caller-Subject`, `X-Caller-Email` and
`X-Caller-Role` as attribution metadata, not credentials. nginx overwrites
these from the authentication service or local policy. However, the gateway
prefers `params._meta.identity` in an MCP body over those headers. This
configuration does not inspect JSON. Only trusted clients may use the recipe
as-is for identity attribution. Before accepting adversarial MCP payloads
requiring verified attribution, an upstream protocol-aware policy must reject
or replace that body object from verified identity, including all supported
request shapes. Until then, never treat cost events as an authenticated audit
ledger or base access decisions on the identity fields. Authentication does
not provide tenant-, path- or per-tool authorization by itself.

Run the following from a client outside the gateway host:
```sh
curl -i https://mcp.example.com/
curl -i https://mcp.example.com/metrics
curl -i https://mcp.example.com/healthz
curl -i -X POST https://mcp.example.com/mcp \
  -H 'Content-Type: application/json' \
  -H 'Accept: application/json, text/event-stream' \
  -H 'X-Caller-Subject: forged' \
  --data '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"smoke","version":"1"}}}'
```

All must be denied without authentication, even with forged caller headers.
Repeat using a securely saved, authenticated cookie jar with `curl -b
/private/session.cookies` and your configured route (e.g. `/mcp/fs`). Complete
initialize, initialized notification, then tools/list and tools/call using
the returned `Mcp-Session-Id` and negotiated protocol version. Verify the
dashboard shows the authenticated values when no body identity was sent.
Check that forged header values are replaced, unauthorized group membership
is rejected, direct port 8080 access is blocked, unexpected hosts fail,
expired sessions and unavailable auth service fail closed, and SSE responses
stream without buffering. Treat session IDs as sensitive; authenticate every
request, keep clients from sharing session IDs, and use an upstream policy to
bind session IDs to authenticated principals if clients are not mutually
trusted. Keep metrics and dashboard access restricted to operators; use
private/local health checks for orchestration. Add ingress body, rate and
connection limits appropriate for your deployment.

References: [OAuth2 Proxy configuration](https://oauth2-proxy.github.io/oauth2-proxy/configuration/overview/),
[nginx integration](https://oauth2-proxy.github.io/oauth2-proxy/configuration/integrations/nginx/),
[nginx auth request](https://nginx.org/en/docs/http/ngx_http_auth_request_module.html).

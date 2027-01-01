# Traefik with ForwardAuth and Keycloak OIDC

Traefik 3 delegates authentication to OAuth2 Proxy, backed by Keycloak, and
terminates TLS. Native ForwardAuth copies auth response headers but does not
rename them into mcp-lens's caller header names. A private nginx mapping hop
does that explicitly without a third-party Traefik plugin. It must be
reachable only by the trusted ingress and local trusted processes, never
directly by remote clients.

## Gateway and prerequisites

Use the exact [OIDC client setup](nginx-oauth2-proxy.md#prerequisites) and
[OAuth2 Proxy config](nginx-oauth2-proxy.md#oauth2-proxy) shared with the nginx
recipe. Start the adapter on 127.0.0.1:4180. On this host, nginx only provides
the private header mapping listener at port 8081; it must not listen on
Traefik's public ports. Provision the TLS certificate/key and DNS as in the
nginx recipe.

Merge these settings into your existing gateway configuration:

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

## Static Traefik configuration

`/etc/traefik/traefik.yml`:

```yaml
entryPoints:
  web:
    address: ":80"
    http:
      redirections:
        entryPoint:
          to: websecure
          scheme: https
  websecure:
    address: ":443"
    transport:
      respondingTimeouts:
        readTimeout: 60s
        writeTimeout: 0s
        idleTimeout: 180s
providers:
  file:
    filename: /etc/traefik/dynamic.yml
    watch: true
api:
  dashboard: false
```

## Dynamic Traefik configuration

`/etc/traefik/dynamic.yml`:

```yaml
tls:
  certificates:
    - certFile: /etc/ssl/mcp/fullchain.pem
      keyFile: /etc/ssl/mcp/privkey.pem
  options:
    default:
      minVersion: VersionTLS12
      sniStrict: true
http:
  routers:
    login:
      rule: "Host(`mcp.example.com`) && PathPrefix(`/oauth2/`)"
      priority: 100
      entryPoints: [websecure]
      middlewares: [strip-identity]
      service: oauth2
      tls: {}
    gateway:
      rule: "Host(`mcp.example.com`)"
      priority: 10
      entryPoints: [websecure]
      middlewares: [strip-identity, authenticate]
      service: mcp-lens
      tls: {}
  middlewares:
    strip-identity:
      headers:
        customRequestHeaders:
          X-Caller-Subject: ""
          X-Caller-Email: ""
          X-Caller-Role: ""
          X-Auth-Request-User: ""
          X-Auth-Request-Email: ""
          X-Auth-Request-Groups: ""
          X-Auth-Request-Redirect: ""
          X-Forwarded-Uri: ""
    authenticate:
      forwardAuth:
        address: "http://127.0.0.1:4180/oauth2/auth"
        trustForwardHeader: false
        authRequestHeaders: [Cookie, Authorization]
        authResponseHeaders: [X-Auth-Request-User, X-Auth-Request-Email]
        forwardBody: false
  services:
    oauth2:
      loadBalancer:
        servers:
          - url: "http://127.0.0.1:4180"
    mcp-lens:
      loadBalancer:
        passHostHeader: true
        responseForwarding:
          flushInterval: "-1ms"
        servers:
          - url: "http://127.0.0.1:8081"
```

Only the login flow avoids ForwardAuth; it is served by OAuth2 Proxy, not
mcp-lens. The gateway router applies stripping before authentication. An
auth denial or unavailable adapter does not forward the original MCP request.
No public Traefik API/dashboard is enabled. Never enable insecure forwarded
header trust; review the supported Traefik version's forwarded-header
sanitization and trusted ingress IP settings if adding another proxy.

## Private nginx header mapping listener

Under the nginx `http` context, configure only:

```nginx
server {
    listen 127.0.0.1:8081;
    server_name mcp.example.com;
    client_max_body_size 1m;

    location / {
        if ($http_x_auth_request_user = "") {
            return 403;
        }
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Connection "";
        proxy_set_header Host mcp.example.com;
        proxy_set_header X-Caller-Subject $http_x_auth_request_user;
        proxy_set_header X-Caller-Email $http_x_auth_request_email;
        proxy_set_header X-Caller-Role mcp-operators;
        proxy_set_header X-Auth-Request-User "";
        proxy_set_header X-Auth-Request-Email "";
        proxy_set_header Authorization "";
        proxy_set_header Cookie "";
        proxy_buffering off;
        proxy_request_buffering off;
        proxy_cache off;
        proxy_read_timeout 3600s;
    }
}
```

Remove nginx's distribution default public listeners before starting this
mapping-only instance. Run:

```sh
nginx -t
nginx -s reload
traefik --configFile=/etc/traefik/traefik.yml
```

Use a dedicated supervised service and inspect startup diagnostics for both
static and dynamic configuration errors. The stream flush setting and nginx
buffering settings preserve SSE; MCP session/version headers are forwarded
unchanged. Infinite write timeout is used for streaming, so enforce
connection/rate/stream lifetime limits and monitor resource usage at ingress.
The auth call does not read the MCP request body.

Sign in via `https://mcp.example.com/oauth2/start?rd=%2F` and follow the
[shared acceptance tests](nginx-oauth2-proxy.md#security-boundary-and-acceptance-tests).
Also verify attempts to reach 4180, 8081 and 8080 directly from an external
host fail. Verify auth-generated identity replaces spoofed `X-Auth-Request-*`
and `X-Caller-*` request headers and that no identity-free request reaches
the backend. The recipe uses managed browser-session cookies, not MCP OAuth
discovery or automatic bearer-token authentication.

## Security boundary

TLS terminates at Traefik; the mapping hop and gateway are private loopback
HTTP. The auth response's user and verified email map to
`X-Caller-Subject` and `X-Caller-Email`; `X-Caller-Role` is set to the
locally authorized group. mcp-lens trusts these fields as metadata. The
authenticated subject value may be a username rather than an immutable
OIDC sub. Traefik, OAuth2 Proxy and the private mapping hop together form
the authentication boundary; any untrusted process able to reach the mapping
listener could forge its expected header. Isolate these services accordingly.
Never use the gateway as the auth boundary.

Body `params._meta.identity` overrides these headers. Neither ForwardAuth nor
the mapping hop inspects JSON. For verified attribution with untrusted MCP
clients, enforce protocol-aware body identity rejection or replacement before
the gateway. Apply upstream per-tool/path policy as required, cookie
CSRF/origin protections, and principal-to-session binding if clients are not
mutually trusted. Without that, do not treat observations as verified
identity, tenant authorization or a billing-grade ledger.

References: [Traefik ForwardAuth](https://doc.traefik.io/traefik/reference/routing-configuration/http/middlewares/forwardauth/),
[Traefik Headers middleware](https://doc.traefik.io/traefik/reference/routing-configuration/http/middlewares/headers/),
[Traefik services](https://doc.traefik.io/traefik/reference/routing-configuration/http/load-balancing/service/).

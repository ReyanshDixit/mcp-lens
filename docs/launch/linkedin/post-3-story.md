# Post 3: lessons from building MCP observability

**Status: draft. [HUMAN ACTION REQUIRED]** Verify the personal reflections, ownership and history before publication. The public repository was created December 22, 2026; no evidence establishes eight months of work or eight months of production use. Do not use the proposed "8 months" headline without genuine supporting history. The source history and initial single-server design are verifiable. Adapt the first-person reflections in your own words. No link or promotional CTA in this story.

## Copy

What I learned building MCP observability: the simplest deployment is not always the simplest architecture.

The first design assumed one downstream MCP server. That made it easier to understand the broker and trace propagation, but it was too restrictive for agents that combine several specialized tools.

The next design gave each server its own route and session manager. It avoided renaming tools and kept server-specific failures isolated at the routing boundary. That makes deployment configuration explicit rather than hiding a routing decision in tool names.

Another choice was keeping the gateway as one Rust binary. SQLite gives a local deployment somewhere to retain observations without requiring a separate storage service. The dashboard runs on the same listener. There is no required sidecar or hosted control plane.

The hardest lesson is that observability and accounting have different guarantees. Integer arithmetic can make cost calculations exact for the supplied inputs. It cannot make a guessed price accurate, or make an asynchronous event durable when the process crashes.

The architecture is deliberately conservative about what it promises: transparent visibility into supported MCP calls, not visibility inside every downstream service.

Making those boundaries explicit in the documentation matters as much as building the dashboard.

AI-assisted draft; reviewed by the maintainer.

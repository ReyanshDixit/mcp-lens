CREATE TABLE tenants (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
INSERT INTO tenants (id, name, created_at) VALUES ('default', 'default', 0);

CREATE TABLE cost_events (
    id TEXT PRIMARY KEY NOT NULL,
    tenant_id TEXT NOT NULL REFERENCES tenants(id),
    tool_call_id TEXT NOT NULL UNIQUE,
    trace_id TEXT NOT NULL,
    span_id TEXT NOT NULL,
    server_name TEXT NOT NULL,
    tool_name TEXT NOT NULL,
    caller_subject TEXT NOT NULL,
    caller_email TEXT,
    caller_role TEXT,
    pricing_model_json TEXT,
    cost_source TEXT NOT NULL CHECK (cost_source IN ('annotation', 'pricing_model')),
    cost_micro_cents INTEGER NOT NULL CHECK (cost_micro_cents >= 0),
    latency_ms INTEGER NOT NULL CHECK (latency_ms >= 0),
    status TEXT NOT NULL CHECK (status IN ('ok', 'error', 'timeout')),
    timestamp INTEGER NOT NULL
);
CREATE INDEX cost_events_tenant_timestamp ON cost_events(tenant_id, timestamp DESC);
CREATE INDEX cost_events_server_tool ON cost_events(server_name, tool_name);
CREATE INDEX cost_events_trace_span ON cost_events(trace_id, span_id);
CREATE INDEX cost_events_retention ON cost_events(timestamp, id);

CREATE TABLE spans (
    tenant_id TEXT NOT NULL REFERENCES tenants(id),
    trace_id TEXT NOT NULL,
    span_id TEXT NOT NULL,
    parent_span_id TEXT NOT NULL,
    name TEXT NOT NULL,
    start_timestamp INTEGER NOT NULL,
    end_timestamp INTEGER NOT NULL,
    status TEXT NOT NULL,
    attributes_json TEXT NOT NULL,
    PRIMARY KEY (trace_id, span_id)
);
CREATE INDEX spans_tenant_timestamp ON spans(tenant_id, end_timestamp DESC);
CREATE INDEX spans_retention ON spans(end_timestamp);

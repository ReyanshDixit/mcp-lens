CREATE TABLE pricing_models (
    id TEXT PRIMARY KEY NOT NULL,
    server_name TEXT NOT NULL,
    tool_name TEXT,
    model_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE (server_name, tool_name)
);
CREATE UNIQUE INDEX pricing_models_server_default ON pricing_models(server_name) WHERE tool_name IS NULL;

CREATE TABLE server_config (
    name TEXT PRIMARY KEY NOT NULL,
    transport TEXT NOT NULL CHECK (transport IN ('stdio', 'http')),
    command TEXT,
    args_json TEXT,
    url TEXT,
    pricing_model_id TEXT REFERENCES pricing_models(id),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1))
);

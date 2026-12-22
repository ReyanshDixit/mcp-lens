CREATE TABLE IF NOT EXISTS request_spans (
    id INTEGER PRIMARY KEY,
    method TEXT NOT NULL,
    status INTEGER NOT NULL CHECK(status BETWEEN 100 AND 599),
    duration_micros INTEGER NOT NULL CHECK(duration_micros >= 0),
    cost_microusd INTEGER CHECK(cost_microusd >= 0),
    recorded_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

ALTER TABLE cost_events ADD COLUMN task_id TEXT;
CREATE INDEX cost_events_task ON cost_events(tenant_id, caller_subject, task_id, timestamp) WHERE task_id IS NOT NULL;

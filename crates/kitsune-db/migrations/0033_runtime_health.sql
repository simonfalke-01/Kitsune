ALTER TABLE instances
    ADD COLUMN runtime_health_due_at timestamptz,
    ADD COLUMN runtime_health_missed boolean NOT NULL DEFAULT false;

CREATE INDEX instances_runtime_health_idx
    ON instances (event_id, runtime_agent_id, orchestrator, runtime_health_due_at NULLS FIRST, id)
    WHERE release_id IS NOT NULL AND state IN ('ready','unhealthy');

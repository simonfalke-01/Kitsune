ALTER TABLE runtime_agents ADD COLUMN accepts_placements boolean NOT NULL DEFAULT true;

CREATE INDEX instances_runtime_agent_active_idx ON instances (event_id, runtime_agent_id)
    WHERE release_id IS NOT NULL AND state IN ('provisioning','ready','unhealthy','stopping');

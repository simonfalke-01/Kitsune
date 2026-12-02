ALTER TABLE instances
    ADD COLUMN release_id uuid REFERENCES managed_challenge_releases(id) DEFERRABLE INITIALLY DEFERRED,
    ADD COLUMN pool_id text,
    ADD COLUMN runtime_agent_id uuid,
    ADD COLUMN runtime_claim_token uuid,
    ADD COLUMN runtime_claim_until timestamptz,
    ADD COLUMN runtime_failure text,
    ADD CONSTRAINT instances_managed_release CHECK ((release_id IS NULL) = (pool_id IS NULL)),
    ADD CONSTRAINT instances_runtime_claim CHECK (
        (runtime_claim_token IS NULL) = (runtime_claim_until IS NULL)
        AND (runtime_claim_token IS NULL OR runtime_agent_id IS NOT NULL)
    );

CREATE INDEX instances_managed_pool_idx
    ON instances (event_id, pool_id, state, created_at) WHERE release_id IS NOT NULL;

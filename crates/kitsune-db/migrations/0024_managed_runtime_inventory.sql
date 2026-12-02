CREATE INDEX instances_managed_challenge_idx
    ON instances (event_id, challenge_id, id DESC) WHERE release_id IS NOT NULL;

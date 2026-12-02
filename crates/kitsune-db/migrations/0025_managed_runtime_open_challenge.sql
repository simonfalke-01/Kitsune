CREATE INDEX instances_managed_open_challenge_idx
    ON instances (event_id, challenge_id) INCLUDE (state, expires_at)
    WHERE release_id IS NOT NULL AND state IN ('requested','provisioning','ready','unhealthy','stopping');

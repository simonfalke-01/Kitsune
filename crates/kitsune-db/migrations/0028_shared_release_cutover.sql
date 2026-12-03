ALTER TABLE instances
    ADD COLUMN shared_serving boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT instances_shared_serving_state CHECK (
        NOT shared_serving OR (shared AND state IN ('ready','unhealthy'))
    );

UPDATE instances SET shared_serving = true WHERE shared AND state IN ('ready','unhealthy');

DROP INDEX instances_active_competitor_idx;
CREATE UNIQUE INDEX instances_active_competitor_idx
    ON instances (event_id, challenge_id, user_id, team_id) NULLS NOT DISTINCT
    WHERE NOT shared AND state IN ('requested','provisioning','ready','unhealthy','stopping');

CREATE UNIQUE INDEX instances_shared_active_release_idx
    ON instances (event_id, challenge_id, release_id)
    WHERE shared AND state IN ('requested','provisioning','ready','unhealthy','stopping');

CREATE UNIQUE INDEX instances_shared_serving_idx
    ON instances (event_id, challenge_id) WHERE shared_serving;

CREATE TABLE shared_runtime_pauses (
    challenge_id uuid PRIMARY KEY REFERENCES challenges (id) ON DELETE CASCADE
);

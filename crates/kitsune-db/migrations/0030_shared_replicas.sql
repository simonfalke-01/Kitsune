ALTER TABLE instances ADD COLUMN shared_replica smallint;
UPDATE instances SET shared_replica = 1 WHERE shared;
ALTER TABLE instances ADD CONSTRAINT instances_shared_replica CHECK (
    shared = (shared_replica IS NOT NULL) AND (shared_replica IS NULL OR shared_replica BETWEEN 1 AND 16)
);

CREATE TABLE shared_runtime_routes (
    challenge_id uuid PRIMARY KEY REFERENCES challenges (id) ON DELETE CASCADE,
    release_id uuid NOT NULL REFERENCES managed_challenge_releases (id) ON DELETE CASCADE
);
INSERT INTO shared_runtime_routes (challenge_id, release_id)
SELECT challenge_id, release_id FROM instances WHERE shared_serving;

DROP INDEX instances_shared_serving_idx;
DROP INDEX instances_shared_active_release_idx;
ALTER TABLE instances DROP COLUMN shared_serving;
CREATE UNIQUE INDEX instances_shared_active_replica_idx
    ON instances (event_id, challenge_id, release_id, shared_replica)
    WHERE shared AND state IN ('requested','provisioning','ready','unhealthy','stopping');
CREATE INDEX instances_shared_replica_history_idx
    ON instances (event_id, challenge_id, release_id, shared_replica, id DESC) WHERE shared;

CREATE TABLE shared_runtime_targets (
    challenge_id uuid PRIMARY KEY REFERENCES challenges (id) ON DELETE CASCADE,
    replicas smallint NOT NULL CHECK (replicas BETWEEN 1 AND 16)
);

CREATE FUNCTION next_shared_replica(challenge_key uuid, release_key uuid, retry_failed boolean)
RETURNS TABLE (replica smallint) LANGUAGE sql STABLE AS $$
    SELECT slot.replica::smallint
    FROM challenges c
    LEFT JOIN shared_runtime_targets target ON target.challenge_id = c.id
    CROSS JOIN LATERAL generate_series(1, COALESCE(target.replicas, 1)) slot(replica)
    LEFT JOIN LATERAL (
        SELECT i.state FROM instances i
        WHERE i.event_id = c.event_id AND i.challenge_id = c.id AND i.release_id = release_key
          AND i.shared AND i.shared_replica = slot.replica
        ORDER BY i.id DESC LIMIT 1
    ) previous ON true
    WHERE c.id = challenge_key
      AND (COALESCE(previous.state, 'deleted') = 'deleted' OR (retry_failed AND previous.state = 'failed'))
      AND (SELECT count(*) FROM instances i
           WHERE i.event_id = c.event_id AND i.challenge_id = c.id AND i.release_id = release_key
             AND i.shared AND i.state IN ('requested','provisioning','ready','unhealthy')) < COALESCE(target.replicas, 1)
    ORDER BY (previous.state IS DISTINCT FROM 'failed'), slot.replica LIMIT 1;
$$;

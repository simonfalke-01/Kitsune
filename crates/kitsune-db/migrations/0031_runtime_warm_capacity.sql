ALTER TABLE runtime_pool_limits
    ADD COLUMN warm_capacity bigint CHECK (warm_capacity BETWEEN 0 AND max_active);

ALTER TABLE instances
    ADD COLUMN runtime_warm boolean NOT NULL DEFAULT false,
    DROP CONSTRAINT instances_workload_owner,
    ADD CONSTRAINT instances_workload_owner CHECK (
        (NOT shared AND NOT runtime_warm AND num_nonnulls(user_id, team_id) = 1)
        OR (shared AND NOT runtime_warm AND num_nonnulls(user_id, team_id) = 0
            AND challenge_id IS NOT NULL AND release_id IS NOT NULL AND flag_digest IS NULL)
        OR (runtime_warm AND NOT shared AND num_nonnulls(user_id, team_id) = 0
            AND challenge_id IS NOT NULL AND release_id IS NOT NULL)
    );

DROP INDEX instances_active_competitor_idx;
CREATE UNIQUE INDEX instances_active_competitor_idx
    ON instances (event_id, challenge_id, user_id, team_id) NULLS NOT DISTINCT
    WHERE NOT shared AND NOT runtime_warm AND state IN ('requested','provisioning','ready','unhealthy','stopping');
CREATE INDEX instances_warm_pool_idx ON instances (event_id, pool_id, release_id, state, id) WHERE runtime_warm;

CREATE VIEW runtime_release_pools AS
SELECT r.id AS release_id, r.event_id, pool.id, pool.provider, pool.enabled,
       LEAST(pool.max_active, limits.max_active) AS max_active,
       LEAST(pool.max_queued, limits.max_queued) AS max_queued,
       LEAST(COALESCE(limits.warm_capacity, pool.warm_capacity, 0), pool.max_active, limits.max_active) AS warm_capacity
FROM managed_challenge_releases r
CROSS JOIN LATERAL jsonb_to_recordset(r.artifact->'pools')
    pool(id text, provider text, enabled boolean, max_active bigint, max_queued bigint, warm_capacity bigint)
LEFT JOIN runtime_pool_limits limits ON limits.event_id = r.event_id AND limits.pool_id = pool.id;

CREATE VIEW runtime_pool_occupancy AS
SELECT event_id, pool_id,
       count(*) FILTER (WHERE state <> 'requested') AS reserved,
       count(*) FILTER (WHERE state = 'requested') AS queued,
       count(*) FILTER (WHERE runtime_warm AND state = 'ready') AS warm_ready,
       count(*) FILTER (WHERE runtime_warm AND state = 'provisioning') AS warm_starting
FROM instances
WHERE release_id IS NOT NULL AND state IN ('requested','provisioning','ready','unhealthy','stopping')
GROUP BY event_id, pool_id;

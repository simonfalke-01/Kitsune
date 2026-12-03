ALTER TABLE instances
    DROP CONSTRAINT instances_check,
    DROP CONSTRAINT instances_exactly_one_owner,
    ADD COLUMN shared boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT instances_workload_owner CHECK (
        (NOT shared AND num_nonnulls(user_id, team_id) = 1)
        OR (shared AND num_nonnulls(user_id, team_id) = 0
            AND challenge_id IS NOT NULL AND release_id IS NOT NULL AND flag_digest IS NULL)
    );

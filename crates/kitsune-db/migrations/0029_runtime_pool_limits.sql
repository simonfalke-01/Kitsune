CREATE TABLE runtime_pool_limits (
    event_id uuid NOT NULL REFERENCES events (id) ON DELETE CASCADE,
    pool_id text NOT NULL CHECK (pool_id ~ '^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$'),
    max_active bigint NOT NULL CHECK (max_active BETWEEN 0 AND 4294967295),
    max_queued bigint NOT NULL CHECK (max_queued BETWEEN 0 AND 4294967295),
    PRIMARY KEY (event_id, pool_id)
);

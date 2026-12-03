CREATE TABLE runtime_pool_autoscale (
    event_id uuid NOT NULL REFERENCES events (id) ON DELETE CASCADE,
    pool_id text NOT NULL CHECK (pool_id ~ '^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$'),
    min_slots bigint NOT NULL CHECK (min_slots BETWEEN 0 AND 4294967295),
    max_slots bigint NOT NULL CHECK (max_slots BETWEEN 1 AND 4294967295),
    CHECK (min_slots <= max_slots),
    PRIMARY KEY (event_id, pool_id)
);

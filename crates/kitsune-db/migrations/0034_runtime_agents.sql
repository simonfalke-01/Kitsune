CREATE TABLE runtime_agents (
    event_id uuid NOT NULL REFERENCES events(id) ON DELETE CASCADE,
    id uuid NOT NULL,
    provider text NOT NULL CHECK (provider IN ('docker','podman','kubernetes','nomad')),
    name text CHECK (char_length(name) BETWEEN 1 AND 64),
    provider_reachable boolean NOT NULL,
    last_seen_at timestamptz NOT NULL,
    PRIMARY KEY (event_id,id)
);

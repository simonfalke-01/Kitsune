CREATE TABLE runtime_log_requests (
    id uuid PRIMARY KEY,
    instance_id uuid NOT NULL UNIQUE REFERENCES instances(id) ON DELETE CASCADE,
    expires_at timestamptz NOT NULL,
    lease uuid,
    lease_until timestamptz,
    completed boolean NOT NULL DEFAULT false,
    output text CHECK (octet_length(output) <= 32768),
    truncated boolean NOT NULL DEFAULT false,
    CHECK ((lease IS NULL) = (lease_until IS NULL)),
    CHECK (completed OR (output IS NULL AND NOT truncated))
);

CREATE INDEX runtime_log_requests_expiry_idx ON runtime_log_requests (expires_at);

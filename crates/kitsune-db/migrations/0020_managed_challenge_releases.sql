CREATE TABLE managed_challenge_releases (
    id uuid PRIMARY KEY,
    event_id uuid NOT NULL REFERENCES events(id) ON DELETE CASCADE,
    challenge_source_id text NOT NULL CHECK (challenge_source_id ~ '^[a-z0-9][a-z0-9-]{0,62}$'),
    source_commit text NOT NULL CHECK (source_commit ~ '^[0-9a-f]{40}([0-9a-f]{24})?$'),
    artifact_sha256 text NOT NULL CHECK (artifact_sha256 ~ '^[0-9a-f]{64}$'),
    artifact jsonb NOT NULL CHECK (jsonb_typeof(artifact) = 'object'),
    previous_id uuid,
    published_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (event_id, challenge_source_id, source_commit),
    UNIQUE (event_id, challenge_source_id, id),
    FOREIGN KEY (event_id, challenge_source_id, previous_id)
        REFERENCES managed_challenge_releases(event_id, challenge_source_id, id)
);

CREATE UNIQUE INDEX managed_challenge_releases_next_idx
    ON managed_challenge_releases(event_id, challenge_source_id, previous_id) NULLS NOT DISTINCT;

CREATE FUNCTION kitsune_reject_release_update()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'managed challenge releases are immutable' USING ERRCODE = '55000';
END;
$$;

CREATE TRIGGER managed_challenge_releases_reject_update
BEFORE UPDATE ON managed_challenge_releases
FOR EACH ROW
EXECUTE FUNCTION kitsune_reject_release_update();

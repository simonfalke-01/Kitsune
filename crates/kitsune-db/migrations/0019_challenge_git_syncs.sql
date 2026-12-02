CREATE TABLE challenge_git_syncs (
    id uuid PRIMARY KEY,
    event_id uuid NOT NULL REFERENCES events(id) ON DELETE CASCADE,
    repository_id bigint NOT NULL CHECK (repository_id > 0),
    branch text NOT NULL,
    source_commit text NOT NULL CHECK (source_commit ~ '^[0-9a-f]{40}([0-9a-f]{24})?$'),
    previous_commit text CHECK (previous_commit IS NULL OR previous_commit ~ '^[0-9a-f]{40}([0-9a-f]{24})?$'),
    queued_at timestamptz NOT NULL DEFAULT now(),
    available_at timestamptz NOT NULL DEFAULT now(),
    claim_token uuid,
    claimed_until timestamptz,
    attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    finished_at timestamptz,
    result jsonb,
    UNIQUE (event_id, repository_id, branch, source_commit),
    CHECK ((claim_token IS NULL) = (claimed_until IS NULL)),
    CHECK ((finished_at IS NULL) = (result IS NULL)),
    CHECK (finished_at IS NULL OR claim_token IS NULL)
);

CREATE INDEX challenge_git_syncs_history_idx
    ON challenge_git_syncs(event_id, queued_at DESC, id DESC);
CREATE INDEX challenge_git_syncs_pending_idx
    ON challenge_git_syncs(available_at, id) WHERE finished_at IS NULL;

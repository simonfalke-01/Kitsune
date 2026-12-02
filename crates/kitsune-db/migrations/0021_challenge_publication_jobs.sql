CREATE TABLE challenge_publication_jobs (
    id uuid PRIMARY KEY,
    sync_id uuid NOT NULL REFERENCES challenge_git_syncs(id) ON DELETE CASCADE,
    challenge_source_id text NOT NULL CHECK (challenge_source_id ~ '^[a-z0-9][a-z0-9-]{0,62}$'),
    attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    claim_token uuid,
    claimed_by uuid,
    claimed_until timestamptz,
    finished_at timestamptz,
    release_id uuid REFERENCES managed_challenge_releases(id) ON DELETE CASCADE,
    failure text CHECK (failure IN ('stale', 'preview_failed', 'publication_rejected', 'interrupted')),
    UNIQUE (sync_id, challenge_source_id),
    CHECK ((claim_token IS NULL) = (claimed_by IS NULL)),
    CHECK ((claim_token IS NULL) = (claimed_until IS NULL)),
    CHECK ((finished_at IS NULL) = (release_id IS NULL AND failure IS NULL)),
    CHECK (release_id IS NULL OR failure IS NULL),
    CHECK (finished_at IS NULL OR claim_token IS NULL)
);

CREATE INDEX challenge_publication_jobs_pending_idx ON challenge_publication_jobs(sync_id, id)
    WHERE finished_at IS NULL;

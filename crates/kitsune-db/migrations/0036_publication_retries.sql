ALTER TABLE challenge_publication_jobs
    ADD COLUMN retry_of uuid UNIQUE REFERENCES challenge_publication_jobs(id) ON DELETE CASCADE,
    ADD COLUMN queued_at timestamptz;

UPDATE challenge_publication_jobs job
SET queued_at = sync.queued_at
FROM challenge_git_syncs sync
WHERE sync.id = job.sync_id;

ALTER TABLE challenge_publication_jobs
    ALTER COLUMN queued_at SET NOT NULL,
    ALTER COLUMN queued_at SET DEFAULT now(),
    DROP CONSTRAINT challenge_publication_jobs_sync_id_challenge_source_id_key;

CREATE UNIQUE INDEX challenge_publication_jobs_original_idx
    ON challenge_publication_jobs(sync_id, challenge_source_id) WHERE retry_of IS NULL;

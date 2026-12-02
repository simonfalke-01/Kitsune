ALTER TABLE challenge_publication_jobs DROP CONSTRAINT challenge_publication_jobs_failure_check;
ALTER TABLE challenge_publication_jobs ADD CONSTRAINT challenge_publication_jobs_failure_check
    CHECK (failure IN ('stale', 'build_failed', 'preview_failed', 'publication_rejected', 'interrupted'));

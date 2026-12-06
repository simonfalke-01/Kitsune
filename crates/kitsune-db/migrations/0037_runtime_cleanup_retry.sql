ALTER TABLE instances ADD COLUMN runtime_cleanup_retry_at timestamptz;

ALTER TABLE instances ADD CONSTRAINT runtime_cleanup_retry_requires_stopping CHECK (
    runtime_cleanup_retry_at IS NULL OR (state = 'stopping' AND runtime_agent_id IS NOT NULL)
);

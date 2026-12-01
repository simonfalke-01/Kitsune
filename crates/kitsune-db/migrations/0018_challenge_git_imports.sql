CREATE TABLE challenge_git_imports (
    event_id uuid NOT NULL REFERENCES events(id) ON DELETE CASCADE,
    source_id text NOT NULL,
    challenge_id uuid NOT NULL UNIQUE REFERENCES challenges(id) ON DELETE CASCADE,
    source_commit text NOT NULL,
    manifest_path text NOT NULL,
    PRIMARY KEY (event_id, source_id)
);

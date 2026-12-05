CREATE INDEX score_entries_challenge_standings_idx ON score_entries (event_id, (reason->'solve'->>'challenge_id'), occurred_at, sequence)
    WHERE reason ? 'solve';
CREATE INDEX score_entries_reversal_reference_idx ON score_entries (event_id, (reason->'reversal'->>'entry_sequence'))
    WHERE reason ? 'reversal';

CREATE VIEW challenge_standing_entries AS
SELECT se.event_id,se.reason->'solve'->>'challenge_id' AS challenge_id,
       se.sequence,se.user_id,se.team_id,se.occurred_at,se.hidden_by_freeze
FROM score_entries se
WHERE se.reason ? 'solve' AND NOT EXISTS (
    SELECT 1 FROM score_entries reversal
    WHERE reversal.event_id = se.event_id AND reversal.reason ? 'reversal'
      AND reversal.reason->'reversal'->>'entry_sequence' = se.sequence::text
);

DROP INDEX ux_harness_sessions_conversation_harness;
DELETE FROM harness_sessions
WHERE id NOT IN (
    SELECT MAX(id) FROM harness_sessions GROUP BY conversation_id
);
CREATE UNIQUE INDEX ux_harness_sessions_conversation_id
    ON harness_sessions (conversation_id);
ALTER TABLE harness_sessions
    DROP COLUMN last_seen_exchange_count;

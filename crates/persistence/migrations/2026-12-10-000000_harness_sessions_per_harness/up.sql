-- A conversation can keep one CLI session for each agent it has run: switching away from an agent
-- and back reopens that agent's own earlier session instead of starting over. The record also
-- remembers how many of the conversation's exchanges the agent has seen, so a resumed run is
-- given only the turns it missed.
ALTER TABLE harness_sessions
    ADD COLUMN last_seen_exchange_count INTEGER NOT NULL DEFAULT 0;

DROP INDEX ux_harness_sessions_conversation_id;

CREATE UNIQUE INDEX ux_harness_sessions_conversation_harness
    ON harness_sessions (conversation_id, harness);

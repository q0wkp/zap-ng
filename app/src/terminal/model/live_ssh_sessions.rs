use warp_core::SessionId;
use warp_terminal::model::BlockId;

/// A remote shell reached through an `ssh` command whose block the remote shell's `InitShell`
/// has finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveSshSession {
    /// The session of the remote shell.
    pub session_id: SessionId,
    /// The block of the `ssh` command that opened the remote shell.
    pub block_id: BlockId,
    /// The session of the shell that ran the `ssh` command.
    pub spawning_session_id: Option<SessionId>,
    /// Whether an agent requested the `ssh` command.
    pub is_agent_started: bool,
}

/// The remote SSH sessions that are still open although their `ssh` command blocks read as
/// finished, outermost first.
#[derive(Debug, Default)]
pub struct LiveSshSessions {
    sessions: Vec<LiveSshSession>,
    ended_agent_session_count: usize,
}

impl LiveSshSessions {
    pub(super) fn begin(&mut self, session: LiveSshSession) {
        self.end(session.session_id);
        self.sessions.push(session);
    }

    /// Ends the given session and the sessions opened from inside it.
    pub(super) fn end(&mut self, session_id: SessionId) {
        self.end_from(|session| session.session_id == session_id);
    }

    /// Ends the sessions opened by the shell with the given session, which is running commands
    /// again and so has outlived them. This covers remote shells that exit without an `ExitShell`
    /// hook.
    pub(super) fn end_spawned_by(&mut self, session_id: SessionId) {
        self.end_from(|session| session.spawning_session_id == Some(session_id));
    }

    fn end_from(&mut self, is_outermost_ended: impl Fn(&LiveSshSession) -> bool) {
        let Some(index) = self.sessions.iter().position(is_outermost_ended) else {
            return;
        };
        self.ended_agent_session_count += self
            .sessions
            .drain(index..)
            .filter(|session| session.is_agent_started)
            .count();
    }

    pub fn is_live(&self, session_id: SessionId) -> bool {
        self.sessions
            .iter()
            .any(|session| session.session_id == session_id)
    }

    /// The session of the innermost remote shell that is still open.
    pub fn innermost(&self) -> Option<SessionId> {
        self.sessions.last().map(|session| session.session_id)
    }

    /// The session of the shell the `ssh` that opened the session `session_id` was run in.
    pub fn spawning_session_of(&self, session_id: SessionId) -> Option<SessionId> {
        self.sessions
            .iter()
            .find(|session| session.session_id == session_id)?
            .spawning_session_id
    }

    /// Returns whether the given block is the `ssh` command block of a session that is still open.
    pub fn is_live_block(&self, block_id: &BlockId) -> bool {
        self.sessions
            .iter()
            .any(|session| session.block_id == *block_id)
    }

    /// Returns the innermost open session whose `ssh` command an agent requested.
    pub fn innermost_agent_started(&self) -> Option<&LiveSshSession> {
        self.sessions
            .iter()
            .rev()
            .find(|session| session.is_agent_started)
    }

    /// The number of agent-started sessions that have ended, so a reader can tell whether one
    /// ended since it last looked.
    pub fn ended_agent_session_count(&self) -> usize {
        self.ended_agent_session_count
    }
}

#[cfg(test)]
#[path = "live_ssh_sessions_tests.rs"]
mod tests;

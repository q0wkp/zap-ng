// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! One SSH session in a tab, from the moment its ssh is started to what becomes of the tab
//! when it ends: what is typed by itself, what the tab is told to do, and what it shows once
//! the session is over. The tab reports what happens (output, input, ssh's end, a key) and
//! does what it is told in return.

use std::time::Duration;

use instant::Instant;

use super::command::after_login_line;
use super::login_script::LoginScripts;
use super::prompts::{ChangedHostKey, authentication_was_rejected, parse_changed_host_key};
use super::session_end::{InputTail, SessionEndAction, connection_was_lost, on_ssh_exit};
use super::settings::{
    ForwardType, ForwardedPort, LoginScript, ResolvedSettings, SessionEndBehavior,
};

/// How long after the connection opened the remote shell's prompt is waited for, to type
/// the line that follows login.
const AFTER_LOGIN_WITHIN: Duration = Duration::from_secs(30);
/// How much of ssh's output is kept while it connects, to read its refusals from.
const CONNECTING_OUTPUT_KEPT: usize = 16 * 1024;
/// How much is kept once the session is open: enough to see a prompt at its end.
const OPEN_OUTPUT_KEPT: usize = 512;
/// How long to wait before each attempt to connect again after the connection was lost:
/// the first soon, then longer, and from the last on always that long.
const RECONNECT_DELAYS: [Duration; 6] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(15),
    Duration::from_secs(30),
];

/// The wait before the `attempt`th attempt (from 1) to connect again.
pub fn reconnect_delay(attempt: u32) -> Duration {
    let index = (attempt.max(1) - 1) as usize;
    RECONNECT_DELAYS[index.min(RECONNECT_DELAYS.len() - 1)]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    /// ssh was started and has not logged in yet.
    Connecting,
    Open,
    /// ssh has ended, or failed to connect.
    Closed,
}

/// What the tab is to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionEffect {
    /// Type this into the session.
    Type(String),
    /// End the tab's ssh from this side, by its process: nothing is typed into the session,
    /// where a program would read it.
    EndSsh,
    /// Clear the terminal of what was printed while connecting.
    ClearTerminal,
    /// Start ssh again.
    Reconnect,
    /// The connection was lost: start ssh again after `delay`, as attempt `attempt`, unless
    /// the user stops it meanwhile. The tab asks [`Session::reconnect_due`] when the time
    /// is up.
    ReconnectAfter {
        attempt: u32,
        delay: Duration,
    },
    CloseTab,
    /// ssh refused the host because its key changed: ask the user whether to accept the
    /// new one.
    AskChangedHostKey(ChangedHostKey),
}

/// What a profile's settings say about its sessions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionSetup {
    pub scripts: Vec<LoginScript>,
    /// The line typed once the remote shell is ready.
    pub after_login: Option<String>,
    pub behavior: SessionEndBehavior,
    pub clear_on_connect: bool,
    /// ssh runs without a remote terminal, so ctrl-c reaches ssh itself and ends it with the
    /// status of a lost connection.
    pub interrupt_ends_ssh: bool,
}

impl SessionSetup {
    pub fn of(settings: &ResolvedSettings) -> Self {
        Self {
            scripts: settings.scripts.clone(),
            after_login: after_login_line(settings),
            behavior: settings.behavior_on_session_end,
            clear_on_connect: settings.clear_service_messages_on_connect,
            interrupt_ends_ssh: false,
        }
    }
}

/// How a session ended, for what the tab says about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionEnd {
    /// The session had been open: it was closed, not refused.
    pub was_open: bool,
    /// The server took none of what was offered to log in with.
    pub rejected: bool,
    pub changed_host_key: Option<ChangedHostKey>,
}

pub struct Session {
    setup: SessionSetup,
    state: SessionState,
    /// ssh's command line was submitted and has not ended.
    running: bool,
    was_open: bool,
    scripts: LoginScripts,
    after_login: Option<String>,
    opened_at: Option<Instant>,
    output: Vec<u8>,
    input: InputTail,
    disconnected_by_hand: bool,
    reconnect_wanted: bool,
    offers_reconnect: bool,
    end: Option<SessionEnd>,
    /// The attempt to connect again after the connection was lost, while they go on; it
    /// lasts across attempts until one opens or the user stops them.
    retry: Option<u32>,
}

impl Session {
    pub fn new(setup: SessionSetup) -> Self {
        // The scripts that wait for nothing are part of the line typed after login, so only
        // those that wait for output are kept here: nothing is typed twice.
        let (scripts, _typed_after_login) = LoginScripts::start(&setup.scripts);
        Self {
            after_login: setup.after_login.clone(),
            setup,
            state: SessionState::Connecting,
            running: false,
            was_open: false,
            scripts,
            opened_at: None,
            output: Vec::new(),
            input: InputTail::default(),
            disconnected_by_hand: false,
            reconnect_wanted: false,
            offers_reconnect: false,
            end: None,
            retry: None,
        }
    }

    /// Starts over for another connection attempt, with the settings as they are now.
    /// Attempts to connect again after a lost connection go on.
    pub fn restart_with(&mut self, setup: SessionSetup) {
        let retry = self.retry;
        *self = Self::new(setup);
        self.retry = retry;
    }

    /// Starts over with the settings of the attempt before.
    pub fn restart(&mut self) {
        self.restart_with(self.setup.clone());
    }

    pub fn state(&self) -> SessionState {
        self.state
    }

    /// The line that is still to be typed once the remote shell's prompt shows.
    pub fn untyped_after_login(&self) -> Option<&str> {
        self.after_login.as_deref()
    }

    /// Whether ssh is running, connected or not yet.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Whether the next key connects again.
    pub fn offers_reconnect(&self) -> bool {
        self.offers_reconnect
    }

    /// The attempt to connect again after the connection was lost, while they go on.
    pub fn retry(&self) -> Option<u32> {
        self.retry
    }

    /// How the last attempt ended; `None` while it goes on.
    pub fn end(&self) -> Option<&SessionEnd> {
        self.end.as_ref()
    }

    /// ssh's command line was submitted. An attempt the user disconnected before that is
    /// ended now that there is something to end.
    pub fn command_started(&mut self) -> Vec<SessionEffect> {
        if self.state == SessionState::Closed {
            self.restart();
        }
        let disconnected_before = self.disconnected_by_hand && !self.running;
        self.running = true;
        if disconnected_before {
            vec![SessionEffect::EndSsh]
        } else {
            Vec::new()
        }
    }

    /// The connection is there: ssh has logged in. `looks_like_prompt` tells whether output
    /// ends in a shell's prompt.
    pub fn opened(
        &mut self,
        now: Instant,
        looks_like_prompt: impl Fn(&[u8]) -> bool,
    ) -> Vec<SessionEffect> {
        if !self.running || self.state != SessionState::Connecting {
            return Vec::new();
        }
        self.state = SessionState::Open;
        self.was_open = true;
        self.retry = None;
        self.opened_at = Some(now);
        let mut effects = Vec::new();
        if self.setup.clear_on_connect {
            effects.push(SessionEffect::ClearTerminal);
        }
        // The prompt may have arrived just before the connection was seen to be open.
        effects.extend(self.type_after_login(now, &looks_like_prompt));
        self.keep_output(OPEN_OUTPUT_KEPT);
        effects
    }

    fn keep_output(&mut self, limit: usize) {
        if self.output.len() > limit {
            let excess = self.output.len() - limit;
            self.output.drain(..excess);
        }
    }

    fn type_after_login(
        &mut self,
        now: Instant,
        looks_like_prompt: &impl Fn(&[u8]) -> bool,
    ) -> Option<SessionEffect> {
        let opened_at = self.opened_at?;
        self.after_login.as_ref()?;
        if now.duration_since(opened_at) > AFTER_LOGIN_WITHIN {
            // No prompt was recognised in time: typing later could land in a program.
            self.after_login = None;
            return None;
        }
        if !looks_like_prompt(&self.output) {
            return None;
        }
        self.after_login
            .take()
            .map(|line| SessionEffect::Type(format!("{line}\n")))
    }

    /// A piece of what the tab printed while ssh runs.
    pub fn output(
        &mut self,
        bytes: &[u8],
        now: Instant,
        looks_like_prompt: impl Fn(&[u8]) -> bool,
    ) -> Vec<SessionEffect> {
        if !self.running {
            return Vec::new();
        }
        self.output.extend_from_slice(bytes);
        self.keep_output(match self.state {
            SessionState::Open => OPEN_OUTPUT_KEPT,
            _ => CONNECTING_OUTPUT_KEPT,
        });
        let mut effects: Vec<SessionEffect> = Vec::new();
        if !self.scripts.is_done() {
            effects.extend(
                self.scripts
                    .feed(&String::from_utf8_lossy(bytes))
                    .into_iter()
                    .map(SessionEffect::Type),
            );
        }
        if self.state == SessionState::Open {
            effects.extend(self.type_after_login(now, &looks_like_prompt));
        }
        effects
    }

    /// What was sent into the session: keys, a command line with its return, ctrl-d.
    pub fn input(&mut self, text: &str) {
        if self.running {
            self.input.push(text);
        }
    }

    /// The user's command to disconnect, or to stop connecting again after a lost
    /// connection: the tab stays at its local shell, whatever the profile says. An ssh that
    /// runs is ended, also when it has just opened, and nothing more is typed into it. What
    /// would connect again is called off: a Reconnect that waits for ssh to end, the
    /// attempts after a lost connection, and the offer of the next key.
    pub fn disconnect(&mut self) -> Vec<SessionEffect> {
        self.reconnect_wanted = false;
        self.retry = None;
        self.offers_reconnect = false;
        if self.state == SessionState::Closed {
            return Vec::new();
        }
        self.disconnected_by_hand = true;
        self.after_login = None;
        self.scripts = LoginScripts::start(&[]).0;
        if self.running {
            vec![SessionEffect::EndSsh]
        } else {
            // Its command line is about to be submitted: `command_started` ends it.
            Vec::new()
        }
    }

    /// Whether the user ended the last connection, or stopped its attempt.
    pub fn disconnected_by_hand(&self) -> bool {
        self.disconnected_by_hand
    }

    /// Whether ssh is still to be ended by a command of the user's before it has logged in.
    /// The local shell may not have started it yet, so it is looked for until it is there.
    pub fn ends_before_login(&self) -> bool {
        self.running
            && self.state == SessionState::Connecting
            && (self.disconnected_by_hand || self.reconnect_wanted)
    }

    /// The wait before attempt `attempt` is over: start it, unless the attempts were
    /// stopped or another has started since.
    pub fn reconnect_due(&mut self, attempt: u32) -> Vec<SessionEffect> {
        if self.retry == Some(attempt) && !self.running && self.state == SessionState::Closed {
            vec![SessionEffect::Reconnect]
        } else {
            Vec::new()
        }
    }

    /// Goes on trying after a failed attempt, or starts trying after a lost connection.
    fn retry_later(&mut self) -> Vec<SessionEffect> {
        let attempt = self.retry.map_or(1, |attempt| attempt + 1);
        self.retry = Some(attempt);
        vec![SessionEffect::ReconnectAfter {
            attempt,
            delay: reconnect_delay(attempt),
        }]
    }

    /// The user's command to reconnect: a running session is ended first and started again
    /// once it has.
    pub fn request_reconnect(&mut self) -> Vec<SessionEffect> {
        if self.running {
            self.reconnect_wanted = true;
            vec![SessionEffect::EndSsh]
        } else {
            self.offers_reconnect = false;
            vec![SessionEffect::Reconnect]
        }
    }

    /// ssh has ended, with `exit_status` when the tab knows it.
    pub fn ssh_exited(&mut self, exit_status: Option<i32>) -> Vec<SessionEffect> {
        if !self.running {
            return Vec::new();
        }
        self.running = false;
        self.state = SessionState::Closed;
        // What ssh says while it connects is its own; later the same words may come from
        // any program in the session.
        let (rejected, changed_host_key) = if self.was_open {
            (false, None)
        } else {
            let text = String::from_utf8_lossy(&self.output);
            (
                authentication_was_rejected(&text),
                parse_changed_host_key(&text),
            )
        };
        self.end = Some(SessionEnd {
            was_open: self.was_open,
            rejected,
            changed_host_key: changed_host_key.clone(),
        });
        if std::mem::take(&mut self.reconnect_wanted) {
            return vec![SessionEffect::Reconnect];
        }
        if self.disconnected_by_hand {
            // The user is done with this host: nothing connects again, and no question about
            // it is asked.
            return Vec::new();
        }
        let mut effects = Vec::new();
        if self.retry.is_some() {
            // An attempt to connect again failed. Interrupted by the user, or refused in a
            // way another attempt would not change, the attempts stop.
            if self.input.ended_with_interrupt() {
                self.retry = None;
            } else if rejected || changed_host_key.is_some() {
                self.retry = None;
                self.offers_reconnect = true;
            } else {
                return self.retry_later();
            }
        } else {
            match on_ssh_exit(
                self.was_open,
                self.setup.behavior,
                self.input.ended_on_purpose(),
                // ssh stopped by the user's ctrl-c says what a lost connection says.
                connection_was_lost(exit_status)
                    && !(self.setup.interrupt_ends_ssh && self.input.ended_with_interrupt()),
            ) {
                SessionEndAction::CloseTab => effects.push(SessionEffect::CloseTab),
                SessionEndAction::Reconnect => return self.retry_later(),
                SessionEndAction::OfferReconnect => self.offers_reconnect = true,
            }
        }
        effects.extend(changed_host_key.map(SessionEffect::AskChangedHostKey));
        effects
    }

    /// A key was pressed in the tab: while it offers to connect again, or waits for the next
    /// attempt, it connects at once.
    pub fn key_pressed(&mut self) -> Vec<SessionEffect> {
        let waits_for_retry = self.retry.is_some() && !self.running;
        if (std::mem::take(&mut self.offers_reconnect) || waits_for_retry)
            && self.state == SessionState::Closed
        {
            vec![SessionEffect::Reconnect]
        } else {
            Vec::new()
        }
    }
}

/// A field of the form for a new forward that does not hold a port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForwardField {
    Port,
    TargetPort,
}

/// The form for a port to forward, as its fields hold it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForwardFields {
    pub kind: ForwardType,
    pub host: String,
    pub port: String,
    pub target_address: String,
    pub target_port: String,
    pub description: String,
}

impl From<&ForwardedPort> for ForwardFields {
    fn from(forward: &ForwardedPort) -> Self {
        Self {
            kind: forward.kind,
            host: forward.host.clone(),
            port: forward.port.to_string(),
            target_address: forward.target_address.clone(),
            target_port: forward.target_port.to_string(),
            description: forward.description.clone(),
        }
    }
}

impl Default for ForwardFields {
    fn default() -> Self {
        Self::from(&ForwardedPort::default())
    }
}

impl ForwardFields {
    /// The fields that do not hold a port. A dynamic forward has no target.
    pub fn errors(&self) -> Vec<ForwardField> {
        let mut errors = Vec::new();
        if self.port.trim().parse::<u16>().is_err() {
            errors.push(ForwardField::Port);
        }
        if self.kind != ForwardType::Dynamic && self.target_port.trim().parse::<u16>().is_err() {
            errors.push(ForwardField::TargetPort);
        }
        errors
    }

    /// The forward the form describes; `None` while one of its ports is not a port.
    pub fn forward(&self) -> Option<ForwardedPort> {
        if !self.errors().is_empty() {
            return None;
        }
        let dynamic = self.kind == ForwardType::Dynamic;
        Some(ForwardedPort {
            kind: self.kind,
            host: self.host.trim().to_string(),
            port: self.port.trim().parse().ok()?,
            target_address: if dynamic {
                String::new()
            } else {
                self.target_address.trim().to_string()
            },
            target_port: if dynamic {
                0
            } else {
                self.target_port.trim().parse().ok()?
            },
            description: self.description.trim().to_string(),
        })
    }
}

/// Whether two forwards are the same to ssh: their descriptions do not count.
fn same_forward(a: &ForwardedPort, b: &ForwardedPort) -> bool {
    let key = |forward: &ForwardedPort| {
        (
            forward.kind,
            forward.host.clone(),
            forward.port,
            forward.target_address.clone(),
            forward.target_port,
        )
    };
    key(a) == key(b)
}

/// The ports a live connection forwards: those its profile names, and what was added and
/// removed since.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Forwards {
    active: Vec<ForwardedPort>,
}

impl Forwards {
    pub fn new(configured: &[ForwardedPort]) -> Self {
        let mut forwards = Self::default();
        for forward in configured {
            forwards.add(forward.clone());
        }
        forwards
    }

    pub fn active(&self) -> &[ForwardedPort] {
        &self.active
    }

    pub fn contains(&self, forward: &ForwardedPort) -> bool {
        self.active
            .iter()
            .any(|active| same_forward(active, forward))
    }

    /// Lists `forward`; `false` when the connection forwards it already.
    pub fn add(&mut self, forward: ForwardedPort) -> bool {
        if self.contains(&forward) {
            return false;
        }
        self.active.push(forward);
        true
    }

    /// Takes `forward` off the list; `false` when it was not on it.
    pub fn remove(&mut self, forward: &ForwardedPort) -> bool {
        let before = self.active.len();
        self.active.retain(|active| !same_forward(active, forward));
        self.active.len() != before
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;

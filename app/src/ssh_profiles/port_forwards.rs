// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The program's own port forwards: each an ssh that only forwards (`ssh -N`), run in the
//! background by ZapNG and belonging to no terminal. This model starts and stops them, reads
//! what their ssh prints to tell where they stand, connects a dropped one again, and keeps
//! the list in a file so that the port forwarding panel still shows them, stopped, after
//! the program restarts.

use std::collections::VecDeque;
use std::io::BufRead;
use std::path::PathBuf;
use std::process::Stdio;

use command::blocking::Command;
use warpui::r#async::Timer;
use warpui::{AppContext, Entity, EntityId, ModelContext, SingletonEntity};
use zap_ng_ssh_manager::profiles::{
    APP_FORWARDS_FILE_NAME, AfterExit, AppForward, AppForwardsFile, ForwardHost, ForwardLine,
    ForwardStatus, ForwardedPort, Launch, Profile, after_exit, classify_forward_line,
    forward_command, load_app_forwards, reconnect_delay, save_app_forwards,
};

use super::connection::{command_options, login_as};
use super::{SshAskpass, SshProfiles, SshSessions};

/// How many lines of ssh's output each forward keeps.
const LOG_LINES: usize = 2000;

/// What the thread that watches a forward's ssh reports.
enum Output {
    Line(String),
    Exited(Option<i32>),
}

/// One running ssh of a forward.
struct Run {
    pid: u32,
    /// The token of its questions in ZapNG's dialogs, if it has one.
    askpass_token: Option<String>,
}

impl Run {
    /// Asks the ssh to end, and takes back what it asks: its askpass process outlives it, and
    /// holds the output whose end tells that the run is over.
    fn end(&self, ctx: &mut ModelContext<PortForwards>) {
        terminate(self.pid);
        if let Some(token) = &self.askpass_token {
            SshAskpass::handle(ctx).update(ctx, |askpass, ctx| askpass.end_launch(token, ctx));
        }
    }
}

/// One of the program's forwards and where it stands.
pub struct Entry {
    pub forward: AppForward,
    pub status: ForwardStatus,
    /// What its ssh printed, oldest first, across its runs.
    pub log: VecDeque<String>,
    /// The terminal the command that started it was typed in, if it was.
    pub origin: Option<EntityId>,
    /// The last thing ssh said in this run that was no debug output.
    last_message: Option<String>,
    /// What ssh said when a forward could not be set up, in this run.
    forward_failure: Option<String>,
    run: Option<Run>,
    stop_requested: bool,
    /// Counts the runs, so that what an earlier one reports, or a wait for one, is ignored.
    generation: u64,
}

impl Entry {
    fn new(forward: AppForward, origin: Option<EntityId>) -> Self {
        Self {
            forward,
            status: ForwardStatus::Stopped,
            log: VecDeque::new(),
            origin,
            last_message: None,
            forward_failure: None,
            run: None,
            stop_requested: false,
            generation: 0,
        }
    }

    pub fn id(&self) -> &str {
        &self.forward.id
    }

    fn push_log(&mut self, line: String) {
        if self.log.len() == LOG_LINES {
            self.log.pop_front();
        }
        self.log.push_back(line);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortForwardsEvent {
    /// The forward with this id was added, changed or removed.
    Changed(String),
}

pub struct PortForwards {
    /// Where the list is kept; `None` keeps it in memory only (tests).
    path: Option<PathBuf>,
    entries: Vec<Entry>,
}

impl Entity for PortForwards {
    type Event = PortForwardsEvent;
}

impl SingletonEntity for PortForwards {}

impl PortForwards {
    /// The forwards kept in the configuration directory, all stopped.
    pub fn new(_ctx: &mut ModelContext<Self>) -> Self {
        let path = warp_core::paths::config_local_dir().join(APP_FORWARDS_FILE_NAME);
        let file = load_app_forwards(&path).unwrap_or_else(|error| {
            log::warn!("port forwards: {}", error.for_log());
            AppForwardsFile::default()
        });
        Self {
            path: Some(path),
            entries: file
                .forwards
                .into_iter()
                .map(|forward| Entry::new(forward, None))
                .collect(),
        }
    }

    /// No forwards, kept nowhere.
    pub fn in_memory(_ctx: &mut ModelContext<Self>) -> Self {
        Self {
            path: None,
            entries: Vec::new(),
        }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id() == id)
    }

    fn entry_mut(&mut self, id: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|entry| entry.id() == id)
    }

    /// The host the forward connects to, as the user knows it: the profile's name, or the
    /// destination of the typed command.
    pub fn host_name(forward: &AppForward, ctx: &AppContext) -> String {
        match &forward.host {
            ForwardHost::Profile { id } => SshProfiles::as_ref(ctx)
                .find(id)
                .map(|profile| profile.name.clone())
                .unwrap_or_else(|| crate::t!("port-forwards-profile-gone")),
            ForwardHost::Command { destination, .. } => destination.clone(),
        }
    }

    /// A short name for the forward: its ports and where they lead.
    pub fn title(forward: &AppForward, ctx: &AppContext) -> String {
        forward.title(&Self::host_name(forward, ctx))
    }

    /// Adds `forward`, started at once. `origin` is the terminal its command was typed in.
    pub fn add(
        &mut self,
        forward: AppForward,
        origin: Option<EntityId>,
        ctx: &mut ModelContext<Self>,
    ) -> String {
        let id = forward.id.clone();
        self.entries.push(Entry::new(forward, origin));
        self.save();
        self.start(&id, ctx);
        id
    }

    /// Makes a new forward of the program's to the host of `profile` that carries `ports`.
    pub fn add_for_profile(
        &mut self,
        profile: &Profile,
        ports: Vec<ForwardedPort>,
        ctx: &mut ModelContext<Self>,
    ) -> String {
        let forward = AppForward {
            id: uuid::Uuid::new_v4().to_string(),
            host: host_of_profile(profile),
            ports,
        };
        self.add(forward, None, ctx)
    }

    /// Takes `port` off the connection of the terminal `terminal` and forwards it as one of
    /// the program's, which closing the terminal does not end.
    pub fn keep_terminal_forward(
        &mut self,
        terminal: EntityId,
        port: ForwardedPort,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(profile) = SshSessions::as_ref(ctx).profile(terminal, ctx) else {
            return;
        };
        let forward = AppForward {
            id: uuid::Uuid::new_v4().to_string(),
            host: host_of_profile(&profile),
            ports: vec![port.clone()],
        };
        let id = forward.id.clone();
        self.entries.push(Entry::new(forward, None));
        self.save();
        SshSessions::handle(ctx).update(ctx, |sessions, ctx| {
            sessions.remove_forward(terminal, port, ctx);
        });
        ctx.emit(PortForwardsEvent::Changed(id.clone()));
        // The terminal's connection lets the port go in the background: the new one
        // listens once it has.
        let _ = ctx.spawn(
            async move { Timer::after(std::time::Duration::from_millis(800)).await },
            move |me, _, ctx| me.start(&id, ctx),
        );
    }

    /// Starts the forward `id`, unless its ssh runs.
    pub fn start(&mut self, id: &str, ctx: &mut ModelContext<Self>) {
        let Some(entry) = self.entry_mut(id) else {
            return;
        };
        if entry.run.is_some() {
            return;
        }
        entry.status = ForwardStatus::Connecting;
        self.launch(id, ctx);
    }

    /// Stops the forward `id`. It stays listed, stopped.
    pub fn stop(&mut self, id: &str, ctx: &mut ModelContext<Self>) {
        let Some(entry) = self.entry_mut(id) else {
            return;
        };
        entry.generation += 1;
        match &entry.run {
            Some(run) => {
                entry.stop_requested = true;
                run.end(ctx);
            }
            None => entry.status = ForwardStatus::Stopped,
        }
        ctx.emit(PortForwardsEvent::Changed(id.to_string()));
    }

    /// Stops the forward `id` and starts it again.
    pub fn restart(&mut self, id: &str, ctx: &mut ModelContext<Self>) {
        let Some(entry) = self.entry_mut(id) else {
            return;
        };
        match &entry.run {
            Some(run) => {
                // Started again once this run has ended.
                entry.generation += 1;
                entry.stop_requested = false;
                entry.status = ForwardStatus::Connecting;
                run.end(ctx);
            }
            None => self.start(id, ctx),
        }
        ctx.emit(PortForwardsEvent::Changed(id.to_string()));
    }

    /// Stops the forward `id` and takes it off the list.
    pub fn remove(&mut self, id: &str, ctx: &mut ModelContext<Self>) {
        let Some(index) = self.entries.iter().position(|entry| entry.id() == id) else {
            return;
        };
        let entry = self.entries.remove(index);
        if let Some(run) = entry.run {
            run.end(ctx);
        }
        self.save();
        ctx.emit(PortForwardsEvent::Changed(id.to_string()));
    }

    /// Stops every forward, as the program quits.
    pub fn stop_all_for_quit(&mut self) {
        for entry in &mut self.entries {
            entry.generation += 1;
            if let Some(run) = entry.run.take() {
                terminate(run.pid);
            }
        }
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let file = AppForwardsFile {
            forwards: self
                .entries
                .iter()
                .map(|entry| entry.forward.clone())
                .collect(),
        };
        if let Err(error) = save_app_forwards(path, &file) {
            log::warn!("port forwards: {}", error.for_log());
        }
    }

    /// The ssh of the forward `id`: its arguments, its environment, and the token of its
    /// questions in ZapNG's dialogs.
    fn command(
        &self,
        forward: &AppForward,
        ctx: &mut ModelContext<Self>,
    ) -> Result<(Vec<String>, super::session::SshEnvironment, Option<String>), String> {
        let (command, launch) = {
            let profiles = SshProfiles::as_ref(ctx);
            let document = profiles.document();
            let profile = forward
                .profile(document, profiles.builtins())
                .ok_or_else(|| crate::t!("port-forwards-profile-gone"))?;
            let resolved = document.resolve(&profile);
            // A typed destination says its user itself, as ssh's configuration reads it.
            let user = if profile.openssh_alias.is_some() {
                None
            } else {
                login_as(&resolved, None)
            };
            let mut options = command_options(document, &resolved, user.as_deref());
            options.control_path = None;
            let command = forward_command(
                document,
                profiles.builtins(),
                &resolved,
                user.clone(),
                &options,
                &forward.ports,
            )
            .map_err(|error| error.to_string())?;
            let mut launch = Launch::new(document, &resolved, user.as_deref().unwrap_or_default());
            launch.ssh_args = command.args.clone();
            (command, launch)
        };
        let mut env =
            SshAskpass::handle(ctx).update(ctx, |askpass, _| askpass.start_launch(launch));
        let token = env
            .iter()
            .find(|(name, _)| name == zap_ng_ssh_manager::profiles::askpass::TOKEN_ENV)
            .map(|(_, token)| token.clone());
        let mut args = command.args;
        if env.is_empty() {
            // Without the dialogs nobody can answer: ssh is to fail where it would ask.
            args.splice(0..0, ["-o".to_string(), "BatchMode=yes".to_string()]);
        }
        env.extend(command.env);
        Ok((args, env, token))
    }

    /// Runs the forward `id`'s ssh, keeping the status it has (connecting, or connecting
    /// again).
    fn launch(&mut self, id: &str, ctx: &mut ModelContext<Self>) {
        let Some(forward) = self.entry(id).map(|entry| entry.forward.clone()) else {
            return;
        };
        let command = self.command(&forward, ctx);
        let Some(entry) = self.entry_mut(id) else {
            return;
        };
        entry.generation += 1;
        entry.stop_requested = false;
        entry.last_message = None;
        entry.forward_failure = None;
        let generation = entry.generation;
        let (args, env, token) = match command {
            Ok(command) => command,
            Err(error) => {
                entry.push_log(error.clone());
                entry.status = ForwardStatus::Failed { error };
                ctx.emit(PortForwardsEvent::Changed(id.to_string()));
                return;
            }
        };
        entry.push_log(format!("$ ssh {}", shell_words::join(&args)));
        let spawned = Command::new("ssh")
            .args(&args)
            .envs(env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match spawned {
            Ok(child) => child,
            Err(error) => {
                let error = error.to_string();
                entry.push_log(error.clone());
                entry.status = ForwardStatus::Failed { error };
                ctx.emit(PortForwardsEvent::Changed(id.to_string()));
                return;
            }
        };
        entry.run = Some(Run {
            pid: child.id(),
            askpass_token: token,
        });
        ctx.emit(PortForwardsEvent::Changed(id.to_string()));

        let (sender, receiver) = async_channel::unbounded();
        let stderr = child.stderr.take();
        std::thread::spawn(move || {
            if let Some(stderr) = stderr {
                for line in std::io::BufReader::new(stderr).lines() {
                    let Ok(line) = line else { break };
                    #[expect(
                        clippy::disallowed_methods,
                        reason = "The native SSH reader sends its output synchronously."
                    )]
                    if sender.send_blocking(Output::Line(line)).is_err() {
                        break;
                    }
                }
            }
            let code = child.wait().ok().and_then(|status| status.code());
            #[expect(
                clippy::disallowed_methods,
                reason = "The native SSH reader sends its exit status before exiting."
            )]
            let _ = sender.send_blocking(Output::Exited(code));
        });
        let id = id.to_string();
        ctx.spawn_stream_local(
            receiver,
            move |me, output, ctx| me.on_output(&id, generation, output, ctx),
            |_, _| {},
        );
    }

    fn on_output(
        &mut self,
        id: &str,
        generation: u64,
        output: Output,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(entry) = self.entry_mut(id) else {
            return;
        };
        match output {
            Output::Line(line) => {
                let line = line.trim_end_matches('\r').to_string();
                match classify_forward_line(&line) {
                    ForwardLine::Established => {
                        if entry.generation == generation && entry.status.is_active() {
                            entry.status = ForwardStatus::Up;
                        }
                    }
                    ForwardLine::ForwardFailed(message) => {
                        // The first says why ("Address already in use"); those after it
                        // only that the forward was given up.
                        if entry.forward_failure.is_none() {
                            entry.forward_failure = Some(message.clone());
                        }
                        entry.last_message = Some(message);
                    }
                    ForwardLine::Message(message) => entry.last_message = Some(message),
                    ForwardLine::Debug => {}
                }
                entry.push_log(line);
            }
            Output::Exited(code) => {
                let askpass_token = entry.run.take().and_then(|run| run.askpass_token);
                entry.push_log(match code {
                    Some(code) => crate::t!("port-forwards-log-exited", code = code.to_string()),
                    None => crate::t!("port-forwards-log-killed"),
                });
                if let Some(token) = askpass_token {
                    SshAskpass::handle(ctx)
                        .update(ctx, |askpass, ctx| askpass.end_launch(&token, ctx));
                }
                self.after_run(id, generation, ctx);
            }
        }
        ctx.emit(PortForwardsEvent::Changed(id.to_string()));
    }

    /// Decides, once the run `generation` of the forward `id` has ended, what comes next.
    fn after_run(&mut self, id: &str, generation: u64, ctx: &mut ModelContext<Self>) {
        let Some(entry) = self.entry_mut(id) else {
            return;
        };
        if entry.generation != generation {
            // Stopped or restarted meanwhile.
            if entry.stop_requested || !entry.status.is_active() {
                entry.status = ForwardStatus::Stopped;
                entry.stop_requested = false;
            } else {
                self.launch(id, ctx);
            }
            return;
        }
        let next = after_exit(
            &entry.status,
            entry.stop_requested,
            entry.forward_failure.as_deref(),
            entry.last_message.as_deref(),
        );
        entry.stop_requested = false;
        match next {
            AfterExit::Stop => entry.status = ForwardStatus::Stopped,
            AfterExit::Fail(error) => entry.status = ForwardStatus::Failed { error },
            AfterExit::Reconnect(attempt) => {
                let delay = reconnect_delay(attempt);
                entry.status = ForwardStatus::Reconnecting { attempt, delay };
                let id = id.to_string();
                let _ = ctx.spawn(
                    async move { Timer::after(delay).await },
                    move |me, _, ctx| {
                        let waiting = me.entry(&id).is_some_and(|entry| {
                            entry.generation == generation
                                && entry.run.is_none()
                                && matches!(entry.status, ForwardStatus::Reconnecting { .. })
                        });
                        if waiting {
                            me.launch(&id, ctx);
                        }
                    },
                );
            }
        }
    }
}

/// How a forward reaches the host of `profile`: by its id when it is stored, otherwise as a
/// typed command does, by its options and destination.
fn host_of_profile(profile: &Profile) -> ForwardHost {
    if !profile.id.is_empty() && !profile.is_template {
        return ForwardHost::Profile {
            id: profile.id.clone(),
        };
    }
    if let Some(alias) = &profile.openssh_alias {
        return ForwardHost::Command {
            options: profile.ssh_options.clone(),
            destination: alias.clone(),
        };
    }
    // A quick connection: its host, user and port.
    let settings = &profile.settings;
    let mut options = Vec::new();
    if let Some(port) = settings.port.filter(|port| *port != 22) {
        options.extend(["-p".to_string(), port.to_string()]);
    }
    if let Some(user) = settings.user.as_ref().filter(|user| !user.is_empty()) {
        options.extend(["-l".to_string(), user.clone()]);
    }
    ForwardHost::Command {
        options,
        destination: settings.host.clone().unwrap_or_default(),
    }
}

/// Asks the ssh `pid` to end.
fn terminate(pid: u32) {
    // SAFETY: kill only sends a signal.
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGTERM);
    }
}

#[cfg(test)]
#[path = "port_forwards_tests.rs"]
mod tests;

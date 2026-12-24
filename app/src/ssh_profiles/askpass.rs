// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The application's end of ssh's questions. ssh, started for a profile, runs ZapNG's binary as
//! its askpass program; that process sends the question to the socket this model listens on.
//! A question the keychain can answer is answered at once; the others wait here until a view
//! shows them and the user answers.
//!
//! A question goes away unanswered when the askpass process that brought it ends: ssh ends it
//! once a security key was touched, and it ends with a terminal that is closed.
//!
//! A host whose key is no longer the one known gets no question from ssh: ssh refuses to
//! connect. Whoever reads that refusal hands it to [`SshAskpass::ask_changed_host_key`]; the
//! user's choice comes back as [`SshAskpassEvent::ChangedHostKeyAnswered`], after the known
//! key was removed when the new one was accepted, so that the host can be connected to again.

use std::io::Write;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use uuid::Uuid;
use warpui::{Entity, ModelContext, SingletonEntity};
use zap_ng_ssh_manager::KeychainSecretStore;
use zap_ng_ssh_manager::profiles::askpass::{AskpassReply, AskpassRequest, SOCKET_ENV, TOKEN_ENV};
use zap_ng_ssh_manager::profiles::{
    ChangedHostKey, ChangedHostKeyChoice, KnownKey, Launch, OneTimeHostKey, Outcome, PromptChoice,
    Question, Questions, SshPrompt, asks_about_accepted_key, forget_changed_host_key,
    last_known_key, prompt_answer, user_known_hosts_files,
};

use super::askpass_directory::{self, SocketDirectory};

/// How long ssh is given to record a host key accepted for one connection, and how often
/// the known hosts files are looked at meanwhile. ssh writes the key right after it reads
/// the answer, so the first looks find it.
const HOST_KEY_RECORDED_WITHIN: Duration = Duration::from_secs(15);
const HOST_KEY_LOOK_EVERY: Duration = Duration::from_millis(50);

/// What the threads that serve the askpass processes report. Each process has a number of its
/// own.
enum Incoming {
    /// A question, with where its reply goes.
    Asked {
        process: u64,
        request: AskpassRequest,
        reply: mpsc::Sender<AskpassReply>,
    },
    /// The process ended.
    Gone { process: u64 },
}

/// A question waiting for the user.
struct Pending {
    question: Question,
    reply: mpsc::Sender<AskpassReply>,
    /// The askpass process that brought it; `None` for a test's.
    process: Option<u64>,
}

/// A host whose key changed, waiting for the user to say what to do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedHostKeyQuestion {
    /// Names the question in the event that carries its answer.
    pub id: u64,
    pub changed: ChangedHostKey,
    /// The name of the profile that was being connected to.
    pub profile_name: String,
    /// The key known for the host until now; `None` when the file ssh named could not be
    /// read or holds no key on that line any more.
    pub last_known: Option<KnownKey>,
}

/// An answered question about a changed host key, with what removing the known key came
/// to, on its way back from the thread that removed it.
type ForgottenKey = (
    ChangedHostKeyQuestion,
    ChangedHostKeyChoice,
    Result<(), String>,
);

pub struct SshAskpass {
    questions: Questions<KeychainSecretStore>,
    /// The questions waiting for the user, oldest first.
    pending: Vec<Pending>,
    /// The hosts whose key changed, waiting for the user, oldest first.
    changed_host_keys: Vec<ChangedHostKeyQuestion>,
    next_changed_host_key_id: u64,
    /// The changed keys the user accepted, each with the answer to give when ssh asks about
    /// that key on the connection made next. An entry is used once.
    accepted_host_keys: Vec<(ChangedHostKey, PromptChoice)>,
    /// The socket, in a directory only this user can enter. `None` when it could not be made
    /// and once the application quits: ssh then asks in the terminal, as it does without
    /// ZapNG.
    socket: Option<PathBuf>,
    /// The socket's directory, removed when the application quits.
    directory: Option<SocketDirectory>,
}

#[derive(Clone, Debug)]
pub enum SshAskpassEvent {
    /// A question was added to those waiting for the user, or one of them was answered.
    PendingChanged,
    /// The user said what to do about a host whose key changed.
    ChangedHostKeyAnswered {
        /// What [`SshAskpass::ask_changed_host_key`] returned for the question.
        id: u64,
        changed: ChangedHostKey,
        profile_name: String,
        choice: ChangedHostKeyChoice,
        /// Why the known key could not be removed, when the new one was accepted and it
        /// could not: ssh would refuse the host again. `None` otherwise: after an accepting
        /// choice the host can be connected to again, and ssh's question about the new key
        /// is then answered as the user chose, without asking a second time.
        error: Option<String>,
    },
}

impl Entity for SshAskpass {
    type Event = SshAskpassEvent;
}

impl SingletonEntity for SshAskpass {}

/// Reads one question from `stream`, hands it over and writes back the reply. Reports, too,
/// when the process at the other end is gone, answered or not.
fn serve(mut stream: UnixStream, incoming: &async_channel::Sender<Incoming>) {
    static NEXT_PROCESS: AtomicU64 = AtomicU64::new(1);

    let Some(request) = AskpassRequest::read_from(&stream) else {
        return;
    };
    let process = NEXT_PROCESS.fetch_add(1, Ordering::Relaxed);
    let (reply_tx, reply_rx) = mpsc::channel();
    #[expect(
        clippy::disallowed_methods,
        reason = "The native askpass handler waits synchronously for the receiver."
    )]
    let asked = incoming.send_blocking(Incoming::Asked {
        process,
        request,
        reply: reply_tx,
    });
    if asked.is_err() {
        return;
    }
    if let Ok(stream) = stream.try_clone() {
        let incoming = incoming.clone();
        let _ = std::thread::Builder::new()
            .name("ssh-askpass-watch".into())
            .spawn(move || watch_for_end(stream, process, &incoming));
    }
    // A sender dropped without a reply is a refusal.
    let reply = reply_rx.recv().unwrap_or(AskpassReply::Cancelled);
    let _ = stream.write_all(&reply.encode());
    // The reply ends here, also while the thread above still holds the stream.
    let _ = stream.shutdown(Shutdown::Write);
}

/// Waits until the askpass process `process` closes its end of `stream`, which it does only by
/// ending, and reports it.
fn watch_for_end(mut stream: UnixStream, process: u64, incoming: &async_channel::Sender<Incoming>) {
    // It sends nothing after its question.
    let _ = std::io::copy(&mut stream, &mut std::io::sink());
    #[expect(
        clippy::disallowed_methods,
        reason = "The native askpass handler reports the end before exiting."
    )]
    let _ = incoming.send_blocking(Incoming::Gone { process });
}

impl SshAskpass {
    pub fn new(ctx: &mut ModelContext<Self>) -> Self {
        let mut model = Self {
            questions: Questions::new(KeychainSecretStore),
            pending: Vec::new(),
            changed_host_keys: Vec::new(),
            next_changed_host_key_id: 1,
            accepted_host_keys: Vec::new(),
            socket: None,
            directory: None,
        };
        // What a ZapNG that ended without quitting left behind goes first.
        askpass_directory::remove_stale();
        let (directory, listener) = match SocketDirectory::create() {
            Ok(created) => created,
            Err(error) => {
                log::warn!("ssh profiles: could not listen for ssh's questions: {error}");
                return model;
            }
        };
        let path = directory.socket();
        #[cfg(feature = "integration_tests")]
        if let Some(directory) = path.parent() {
            crate::integration_testing::leftovers::record_directory(directory);
        }
        let (incoming_tx, incoming_rx) = async_channel::unbounded::<Incoming>();
        let spawned = std::thread::Builder::new()
            .name("ssh-askpass".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let incoming = incoming_tx.clone();
                    // Each question waits for its answer on a thread of its own, so that one
                    // left unanswered holds up no other.
                    let _ = std::thread::Builder::new()
                        .name("ssh-askpass-question".into())
                        .spawn(move || serve(stream, &incoming));
                }
            });
        if let Err(error) = spawned {
            log::warn!("ssh profiles: could not start the askpass listener: {error}");
            return model;
        }
        let _ = ctx.spawn_stream_local(incoming_rx, Self::on_incoming, |_, _| {});
        model.socket = Some(path);
        model.directory = Some(directory);
        model
    }

    /// Removes the socket and its directory: the application quits, and it ends without
    /// dropping this model. ssh started after this asks in the terminal.
    pub fn remove_socket_for_quit(&mut self) {
        self.socket = None;
        if let Some(directory) = self.directory.take()
            && let Err(error) = directory.remove()
        {
            log::warn!("ssh profiles: could not remove the askpass socket's directory: {error}");
        }
    }

    fn on_incoming(&mut self, incoming: Incoming, ctx: &mut ModelContext<Self>) {
        match incoming {
            Incoming::Asked {
                process,
                request,
                reply,
            } => match self.questions.receive(&request) {
                Outcome::Reply(answer) => {
                    let _ = reply.send(answer);
                }
                Outcome::Ask(question) => self.ask(
                    Pending {
                        question,
                        reply,
                        process: Some(process),
                    },
                    ctx,
                ),
            },
            Incoming::Gone { process } => {
                self.withdraw(|pending| pending.process == Some(process), ctx);
            }
        }
    }

    /// Takes back the waiting questions `is_over` picks: nobody waits for their answers.
    fn withdraw(&mut self, is_over: impl Fn(&Pending) -> bool, ctx: &mut ModelContext<Self>) {
        let before = self.pending.len();
        self.pending.retain(|pending| !is_over(pending));
        if self.pending.len() != before {
            ctx.emit(SshAskpassEvent::PendingChanged);
        }
    }

    /// Puts the question of `pending` to the user, unless it asks about a changed key the user
    /// has just accepted: that one is answered as they chose then.
    fn ask(&mut self, pending: Pending, ctx: &mut ModelContext<Self>) {
        let id = pending.question.id;
        let accepted = self
            .accepted_host_keys
            .iter()
            .position(|(changed, _)| asks_about_accepted_key(changed, &pending.question.prompt));
        self.pending.push(pending);
        match accepted {
            Some(index) => {
                let (_, choice) = self.accepted_host_keys.remove(index);
                self.choose(id, &choice, false, ctx);
            }
            None => ctx.emit(SshAskpassEvent::PendingChanged),
        }
    }

    /// Asks the user what to do about a host whose key is no longer the one known, as read
    /// from ssh's refusal to connect to it. Returns the id that the answer's event carries.
    pub fn ask_changed_host_key(
        &mut self,
        changed: ChangedHostKey,
        profile_name: String,
        ctx: &mut ModelContext<Self>,
    ) -> u64 {
        let id = self.next_changed_host_key_id;
        self.next_changed_host_key_id += 1;
        let last_known = last_known_key(&changed);
        self.changed_host_keys.push(ChangedHostKeyQuestion {
            id,
            changed,
            profile_name,
            last_known,
        });
        ctx.emit(SshAskpassEvent::PendingChanged);
        id
    }

    /// The changed host key the user is to decide about next.
    pub fn first_changed_host_key(&self) -> Option<&ChangedHostKeyQuestion> {
        self.changed_host_keys.first()
    }

    /// Whether the changed host key `id` still waits for its answer.
    pub fn is_changed_host_key_pending(&self, id: u64) -> bool {
        self.changed_host_keys
            .iter()
            .any(|question| question.id == id)
    }

    /// Answers the waiting changed host key `id`. Accepting the new key removes the known
    /// one first; the event follows when that is done.
    pub fn choose_changed_host_key(
        &mut self,
        id: u64,
        choice: ChangedHostKeyChoice,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(index) = self
            .changed_host_keys
            .iter()
            .position(|question| question.id == id)
        else {
            return;
        };
        let question = self.changed_host_keys.remove(index);
        ctx.emit(SshAskpassEvent::PendingChanged);
        if !choice.forgets_known_key() {
            self.on_changed_host_key_settled((question, choice, Ok(())), ctx);
            return;
        }
        // Removing the key runs ssh-keygen and rewrites a file: off this thread.
        let (settled_tx, settled_rx) = async_channel::bounded::<ForgottenKey>(1);
        let work = {
            let question = question.clone();
            move || {
                let removed =
                    forget_changed_host_key(&question.changed, question.last_known.as_ref());
                #[expect(
                    clippy::disallowed_methods,
                    reason = "The native askpass worker sends its result before exiting."
                )]
                let _ = settled_tx.send_blocking((question, choice, removed));
            }
        };
        match std::thread::Builder::new()
            .name("ssh-host-key-changed".into())
            .spawn(work)
        {
            Ok(_) => {
                let _ = ctx.spawn_stream_local(
                    settled_rx,
                    Self::on_changed_host_key_settled,
                    |_, _| {},
                );
            }
            Err(error) => {
                self.on_changed_host_key_settled((question, choice, Err(error.to_string())), ctx);
            }
        }
    }

    fn on_changed_host_key_settled(
        &mut self,
        (question, choice, removed): ForgottenKey,
        ctx: &mut ModelContext<Self>,
    ) {
        if removed.is_err() {
            // What ssh-keygen says names the host.
            log::warn!("ssh profiles: could not remove a host's known key");
        } else if let Some(answer) = choice.answer_for_new_key() {
            self.accepted_host_keys
                .push((question.changed.clone(), answer));
        }
        ctx.emit(SshAskpassEvent::ChangedHostKeyAnswered {
            id: question.id,
            changed: question.changed,
            profile_name: question.profile_name,
            choice,
            error: removed.err(),
        });
    }

    /// Announces a connection attempt and returns the variables to start its ssh with, so
    /// that ssh puts its questions to this model. Empty when there is no socket.
    pub fn start_launch(&mut self, launch: Launch) -> Vec<(String, String)> {
        let (Some(socket), Ok(program)) = (&self.socket, std::env::current_exe()) else {
            return Vec::new();
        };
        let token = Uuid::new_v4().to_string();
        self.questions.register(&token, launch);
        vec![
            (
                "SSH_ASKPASS".to_string(),
                program.to_string_lossy().to_string(),
            ),
            ("SSH_ASKPASS_REQUIRE".to_string(), "force".to_string()),
            (SOCKET_ENV.to_string(), socket.to_string_lossy().to_string()),
            (TOKEN_ENV.to_string(), token),
        ]
    }

    /// Starts the questions of the connection attempt `token` over for another attempt in
    /// the same tab, whose ssh carries the same token.
    pub fn restart_launch(&mut self, token: &str, launch: Launch) {
        self.questions.register(token, launch);
    }

    /// The ssh that carried `token` is gone, or was told to end: what it still asks goes away
    /// with it.
    pub fn end_launch(&mut self, token: &str, ctx: &mut ModelContext<Self>) {
        self.questions.unregister(token);
        self.withdraw(|pending| pending.question.token == token, ctx);
    }

    /// The question the user is to answer next.
    pub fn first_pending(&self) -> Option<&Question> {
        self.pending.first().map(|pending| &pending.question)
    }

    /// Whether the question `id` still waits for its answer.
    pub fn is_pending(&self, id: u64) -> bool {
        self.pending.iter().any(|pending| pending.question.id == id)
    }

    /// Answers the waiting question `id` with what the user chose in its dialog;
    /// `remember_ticked` is the state of the dialog's "Remember" box.
    pub fn choose(
        &mut self,
        id: u64,
        choice: &PromptChoice,
        remember_ticked: bool,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(pending) = self
            .pending
            .iter()
            .find(|pending| pending.question.id == id)
        else {
            return;
        };
        let answer = prompt_answer(&pending.question, choice, remember_ticked);
        if answer.forget_host_key {
            self.accept_host_key_once(id, ctx);
        } else {
            self.answer(id, answer.reply, answer.remember, ctx);
        }
    }

    /// Accepts the host key the waiting question `id` asks about for this connection
    /// only: ssh is told `yes`, and what it then records is removed again.
    fn accept_host_key_once(&mut self, id: u64, ctx: &mut ModelContext<Self>) {
        let Some(index) = self
            .pending
            .iter()
            .position(|pending| pending.question.id == id)
        else {
            return;
        };
        let Pending {
            question, reply, ..
        } = self.pending.remove(index);
        let fingerprint = match &question.prompt {
            SshPrompt::HostKey { fingerprint, .. } => fingerprint.clone(),
            _ => String::new(),
        };
        let ssh_args = self
            .questions
            .launch(&question.token)
            .map(|launch| launch.ssh_args.clone())
            .filter(|args| !args.is_empty());
        // Asking ssh for its files and waiting for it to write take time: off this thread.
        // The files are read before ssh gets its answer, so that what it adds can be told
        // from what was there.
        let work = move || {
            let files = user_known_hosts_files(ssh_args.as_deref());
            let once = OneTimeHostKey::watch(files, &fingerprint);
            let _ = reply.send(AskpassReply::Answer("yes".to_string()));
            if !once.forget_within(HOST_KEY_RECORDED_WITHIN, HOST_KEY_LOOK_EVERY) {
                log::warn!(
                    "ssh profiles: found no host key to remove after accepting one just once"
                );
            }
        };
        if let Err(error) = std::thread::Builder::new()
            .name("ssh-host-key-once".into())
            .spawn(work)
        {
            // The reply went with the closure: ssh takes the question as declined, which
            // keeps the key out as well.
            log::warn!("ssh profiles: could not accept a host key just once: {error}");
        }
        ctx.emit(SshAskpassEvent::PendingChanged);
    }

    /// Puts `question` among those waiting for the user, as ssh's askpass process does.
    #[cfg(any(test, feature = "integration_tests"))]
    pub fn ask_for_test(
        &mut self,
        question: Question,
        ctx: &mut ModelContext<Self>,
    ) -> mpsc::Receiver<AskpassReply> {
        let (reply, answer) = mpsc::channel();
        self.ask(
            Pending {
                question,
                reply,
                process: None,
            },
            ctx,
        );
        answer
    }

    /// Answers the waiting question `id`: `Some` with the user's answer, saved when
    /// `remember` says so, or `None` when the user declined.
    pub fn answer(
        &mut self,
        id: u64,
        answer: Option<String>,
        remember: bool,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(index) = self
            .pending
            .iter()
            .position(|pending| pending.question.id == id)
        else {
            return;
        };
        let Pending {
            question, reply, ..
        } = self.pending.remove(index);
        let reply_with = match answer {
            Some(answer) => {
                if remember {
                    self.questions.remember(&question, &answer);
                }
                AskpassReply::Answer(answer)
            }
            None => AskpassReply::Cancelled,
        };
        let _ = reply.send(reply_with);
        ctx.emit(SshAskpassEvent::PendingChanged);
    }
}

#[cfg(test)]
#[path = "askpass_tests.rs"]
mod tests;

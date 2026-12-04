// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The application's end of ssh's questions. ssh, started for a profile, runs ZapNG's binary as
//! its askpass program; that process sends the question to the socket this model listens on.
//! A question the keychain can answer is answered at once; the others wait here until a view
//! shows them and the user answers.

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use uuid::Uuid;
use warpui::{Entity, ModelContext, SingletonEntity};
use zap_ng_ssh_manager::KeychainSecretStore;
use zap_ng_ssh_manager::profiles::askpass::{AskpassReply, AskpassRequest, SOCKET_ENV, TOKEN_ENV};
use zap_ng_ssh_manager::profiles::{
    Launch, OneTimeHostKey, Outcome, PromptChoice, Question, Questions, SshPrompt, prompt_answer,
    user_known_hosts_files,
};

/// How long ssh is given to record a host key accepted for one connection, and how often
/// the known hosts files are looked at meanwhile. ssh writes the key right after it reads
/// the answer, so the first looks find it.
const HOST_KEY_RECORDED_WITHIN: Duration = Duration::from_secs(15);
const HOST_KEY_LOOK_EVERY: Duration = Duration::from_millis(50);

/// A question on its way from the askpass process, with where its reply goes.
type Incoming = (AskpassRequest, mpsc::Sender<AskpassReply>);

pub struct SshAskpass {
    questions: Questions<KeychainSecretStore>,
    /// The questions waiting for the user, oldest first.
    pending: Vec<(Question, mpsc::Sender<AskpassReply>)>,
    /// The socket, in a directory only this user can enter. `None` when it could not be made:
    /// ssh then asks in the terminal, as it does without ZapNG.
    socket: Option<PathBuf>,
    _directory: Option<tempfile::TempDir>,
}

#[derive(Clone, Debug)]
pub enum SshAskpassEvent {
    /// A question was added to those waiting for the user, or one of them was answered.
    PendingChanged,
}

impl Entity for SshAskpass {
    type Event = SshAskpassEvent;
}

impl SingletonEntity for SshAskpass {}

/// Reads one question from `stream`, hands it over and writes back the reply.
fn serve(mut stream: UnixStream, incoming: &async_channel::Sender<Incoming>) {
    let mut bytes = Vec::new();
    if stream.read_to_end(&mut bytes).is_err() {
        return;
    }
    let Some(request) = AskpassRequest::decode(&bytes) else {
        return;
    };
    let (reply_tx, reply_rx) = mpsc::channel();
    if incoming.send_blocking((request, reply_tx)).is_err() {
        return;
    }
    // A sender dropped without a reply is a refusal.
    let reply = reply_rx.recv().unwrap_or(AskpassReply::Cancelled);
    let _ = stream.write_all(&reply.encode());
}

impl SshAskpass {
    pub fn new(ctx: &mut ModelContext<Self>) -> Self {
        let mut model = Self {
            questions: Questions::new(KeychainSecretStore),
            pending: Vec::new(),
            socket: None,
            _directory: None,
        };
        let directory = match tempfile::Builder::new().prefix("zap-ng-askpass-").tempdir() {
            Ok(directory) => directory,
            Err(error) => {
                log::warn!("ssh profiles: no directory for the askpass socket: {error}");
                return model;
            }
        };
        let path = directory.path().join("askpass.sock");
        let listener = match UnixListener::bind(&path) {
            Ok(listener) => listener,
            Err(error) => {
                log::warn!("ssh profiles: could not listen for ssh's questions: {error}");
                return model;
            }
        };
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
        model._directory = Some(directory);
        model
    }

    fn on_incoming(&mut self, (request, reply): Incoming, ctx: &mut ModelContext<Self>) {
        match self.questions.receive(&request) {
            Outcome::Reply(answer) => {
                let _ = reply.send(answer);
            }
            Outcome::Ask(question) => {
                self.pending.push((question, reply));
                ctx.emit(SshAskpassEvent::PendingChanged);
            }
        }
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

    /// The question the user is to answer next.
    pub fn first_pending(&self) -> Option<&Question> {
        self.pending.first().map(|(question, _)| question)
    }

    /// Whether the question `id` still waits for its answer.
    pub fn is_pending(&self, id: u64) -> bool {
        self.pending.iter().any(|(question, _)| question.id == id)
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
        let Some((question, _)) = self.pending.iter().find(|(question, _)| question.id == id)
        else {
            return;
        };
        let answer = prompt_answer(question, choice, remember_ticked);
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
            .position(|(question, _)| question.id == id)
        else {
            return;
        };
        let (question, reply) = self.pending.remove(index);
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
    #[cfg(test)]
    pub fn ask_for_test(
        &mut self,
        question: Question,
        ctx: &mut ModelContext<Self>,
    ) -> mpsc::Receiver<AskpassReply> {
        let (reply, answer) = mpsc::channel();
        self.pending.push((question, reply));
        ctx.emit(SshAskpassEvent::PendingChanged);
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
            .position(|(question, _)| question.id == id)
        else {
            return;
        };
        let (question, reply) = self.pending.remove(index);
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

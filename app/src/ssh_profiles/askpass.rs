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

use uuid::Uuid;
use warpui::{Entity, ModelContext, SingletonEntity};
use zap_ng_ssh_manager::KeychainSecretStore;
use zap_ng_ssh_manager::profiles::askpass::{AskpassReply, AskpassRequest, SOCKET_ENV, TOKEN_ENV};
use zap_ng_ssh_manager::profiles::{Launch, Outcome, Question, Questions};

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

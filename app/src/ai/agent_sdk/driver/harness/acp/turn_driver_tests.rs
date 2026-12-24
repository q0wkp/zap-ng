use std::pin::Pin;
use std::task::{Context, Poll};

use event_listener::Event;
use futures::channel::{mpsc, oneshot};
use futures::executor::block_on;
use futures::future::join;
use futures::io::{AsyncBufReadExt as _, AsyncRead, AsyncWrite, AsyncWriteExt as _, BufReader};
use serde_json::{Value, json};
use warp_multi_agent_api::Message;
use warp_multi_agent_api::client_action::Action;
use warp_multi_agent_api::message::Message as MessageKind;
use warp_multi_agent_api::response_event::StreamInit;
use warpui::r#async::executor::Background;

use super::super::connection::AgentRequestHandler;
use super::super::mcp_projection::KnownMcpServers;
use super::*;
use crate::ai::agent::AIAgentAttachment;
use crate::ai::blocklist::{
    ExternalAsker, ExternalFileChange, ExternalOptionKind, ExternalSubject,
};

const SESSION: &str = "sess_1";

/// One direction of an in-memory pipe.
fn pipe() -> (PipeWriter, PipeReader) {
    let (tx, rx) = mpsc::unbounded();
    (
        PipeWriter(tx, Arc::default()),
        PipeReader {
            rx,
            pending: Vec::new(),
        },
    )
}

#[derive(Default)]
struct ManualTimers {
    timers: Mutex<Vec<ManualTimer>>,
    fired: Mutex<Vec<Duration>>,
    changed: Event,
}

struct ManualTimer {
    after: Duration,
    release: Option<oneshot::Sender<()>>,
}
impl ManualTimers {
    fn factory(self: &Arc<Self>) -> Arc<dyn Fn(Duration) -> Deadline + Send + Sync> {
        let timers = self.clone();
        Arc::new(move |after| {
            let (tx, rx) = oneshot::channel();
            timers.timers.lock().push(ManualTimer {
                after,
                release: Some(tx),
            });
            timers.changed.notify(usize::MAX);
            let timers = timers.clone();
            Box::pin(
                async move {
                    let _ = rx.await;
                    timers.fired.lock().push(after);
                    timers.changed.notify(usize::MAX);
                }
                .fuse(),
            )
        })
    }

    async fn take(&self, after: Duration) -> oneshot::Sender<()> {
        loop {
            let changed = self.changed.listen();
            if let Some(gate) = self.timers.lock().iter_mut().find_map(|timer| {
                if timer.after == after {
                    timer.release.take()
                } else {
                    None
                }
            }) {
                return gate;
            }
            changed.await;
        }
    }

    fn requested(&self) -> Vec<Duration> {
        self.timers.lock().iter().map(|timer| timer.after).collect()
    }

    async fn wait_fired(&self, after: Duration) {
        loop {
            let changed = self.changed.listen();
            if self.fired.lock().contains(&after) {
                return;
            }
            changed.await;
        }
    }
}

type FlushGate = Arc<Mutex<Option<oneshot::Receiver<()>>>>;

struct PipeWriter(mpsc::UnboundedSender<Vec<u8>>, FlushGate);

impl AsyncWrite for PipeWriter {
    fn poll_write(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        self.0
            .unbounded_send(buf.to_vec())
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let mut gate = self.1.lock();
        if let Some(release) = gate.as_mut() {
            if release.poll_unpin(cx).is_pending() {
                return Poll::Pending;
            }
            *gate = None;
        }
        Poll::Ready(Ok(()))
    }

    fn poll_close(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        self.0.close_channel();
        Poll::Ready(Ok(()))
    }
}

struct PipeReader {
    rx: mpsc::UnboundedReceiver<Vec<u8>>,
    pending: Vec<u8>,
}

impl AsyncRead for PipeReader {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut [u8],
    ) -> Poll<std::io::Result<usize>> {
        if self.pending.is_empty() {
            match self.rx.poll_next_unpin(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(None) => return Poll::Ready(Ok(0)),
                Poll::Ready(Some(bytes)) => self.pending = bytes,
            }
        }
        let n = buf.len().min(self.pending.len());
        buf[..n].copy_from_slice(&self.pending[..n]);
        self.pending.drain(..n);
        Poll::Ready(Ok(n))
    }
}

/// The agent's end of the wire: reads what the client wrote and writes raw lines back.
struct FakeAgent {
    from_client: BufReader<PipeReader>,
    to_client: PipeWriter,
    /// Runs the connection's read loop; dropping it would cancel the loop.
    _executor: Arc<Background>,
}

impl FakeAgent {
    async fn read_barrier(&mut self) {
        self.send(json!({
            "jsonrpc": "2.0", "id": "read-barrier", "method": "test/read_barrier", "params": {}
        }))
        .await;
        let answer = self.next_message().await;
        assert_eq!(answer["id"], "read-barrier", "{answer}");
        assert_eq!(answer["error"]["code"], -32601);
    }
    async fn next_message(&mut self) -> Value {
        let mut line = String::new();
        self.from_client.read_line(&mut line).await.unwrap();
        serde_json::from_str(&line).expect("client must write one JSON object per line")
    }

    /// Reads the next `session/prompt` request, failing on anything else.
    async fn next_prompt(&mut self) -> Value {
        let message = self.next_message().await;
        assert_eq!(message["method"], "session/prompt", "got {message}");
        message
    }

    /// Reads the next message and checks it is the `session/cancel` notification.
    async fn expect_cancel(&mut self) {
        let message = self.next_message().await;
        assert_eq!(message["method"], "session/cancel", "got {message}");
        assert!(message.get("id").is_none(), "cancel is a notification");
        assert_eq!(message["params"]["sessionId"], SESSION);
    }

    /// Reads the next `_session/steering` request, failing on anything else.
    async fn next_steer(&mut self) -> Value {
        let message = self.next_message().await;
        assert_eq!(message["method"], "_session/steering", "got {message}");
        assert!(message.get("id").is_some(), "steering is a request");
        assert_eq!(message["params"]["sessionId"], SESSION);
        assert_eq!(
            message["params"]["_meta"]["steering"]["idleBehavior"], "promptRequired",
            "the agent is asked not to start a turn of its own"
        );
        message
    }

    async fn answer_steer(&mut self, steer: &Value, outcome: &str) {
        self.send(json!({
            "jsonrpc": "2.0",
            "id": steer["id"],
            "result": { "outcome": outcome },
        }))
        .await;
    }

    async fn send(&mut self, message: Value) {
        let mut encoded = serde_json::to_string(&message).unwrap();
        encoded.push('\n');
        self.to_client.write_all(encoded.as_bytes()).await.unwrap();
    }

    async fn send_chunk(&mut self, text: &str) {
        self.send(json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": SESSION,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": { "type": "text", "text": text },
                },
            },
        }))
        .await;
    }

    async fn respond(&mut self, prompt: &Value, stop_reason: &str) {
        self.send(json!({
            "jsonrpc": "2.0",
            "id": prompt["id"],
            "result": { "stopReason": stop_reason },
        }))
        .await;
    }

    /// Answers `prompt` with the JSON-RPC `error`.
    async fn fail(&mut self, prompt: &Value, error: Value) {
        self.send(json!({
            "jsonrpc": "2.0",
            "id": prompt["id"],
            "error": error,
        }))
        .await;
    }
}

/// The text of a prompt request, as the agent would concatenate its text blocks.
fn prompt_text(prompt: &Value) -> String {
    prompt["params"]["prompt"]
        .as_array()
        .expect("prompt blocks")
        .iter()
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join("")
}

#[derive(Debug, Clone, PartialEq)]
enum HostEvent {
    BeginTurn {
        stream: ResponseStreamId,
    },
    /// User queries and agent output texts applied to `stream`.
    Texts {
        stream: ResponseStreamId,
        texts: Vec<String>,
    },
    Finished {
        stream: ResponseStreamId,
        reason: &'static str,
        settling: bool,
    },
    Cancelled {
        stream: ResponseStreamId,
        by: TurnCancellation,
        settling: bool,
    },
    MarkedCancelled {
        settling: bool,
    },
    /// The user is asked for a permission.
    Asked {
        call: String,
        request: ExternalPermissionRequest,
    },
    /// A call of a finished stream was changed.
    Amended {
        message: Box<Message>,
    },
    InterruptedTerminal,
    Stopped,
}

/// Records what the turn driver asks of the driver, along with the settling flag at the
/// moments the driver's idle exit would consult it.
struct RecordingHost {
    events: Mutex<Vec<HostEvent>>,
    streams_opened: Mutex<usize>,
    state: Arc<TurnState>,
    changed: Event,
    begin_gate: Mutex<Option<oneshot::Receiver<()>>>,
    apply_gate: Mutex<Option<oneshot::Receiver<()>>>,
    /// The next `apply_actions` fails, as when the conversation has gone.
    fail_next_apply: Mutex<bool>,
    /// The user's side of every question asked, in order.
    askers: Mutex<Vec<ExternalAsker>>,
}

impl RecordingHost {
    fn new(state: Arc<TurnState>) -> Self {
        Self {
            events: Mutex::default(),
            streams_opened: Mutex::new(0),
            state,
            changed: Event::new(),
            begin_gate: Mutex::default(),
            apply_gate: Mutex::default(),
            fail_next_apply: Mutex::new(false),
            askers: Mutex::default(),
        }
    }

    fn events(&self) -> Vec<HostEvent> {
        self.events.lock().clone()
    }

    fn record(&self, event: HostEvent) {
        self.events.lock().push(event);
        self.changed.notify(usize::MAX);
    }

    async fn wait_for(&self, predicate: impl Fn(&[HostEvent]) -> bool) {
        loop {
            let changed = self.changed.listen();
            if predicate(&self.events()) {
                return;
            }
            changed.await;
        }
    }

    fn gate_next_begin(&self) -> oneshot::Sender<()> {
        let (tx, rx) = oneshot::channel();
        assert!(self.begin_gate.lock().replace(rx).is_none());
        tx
    }

    fn gate_next_apply(&self) -> oneshot::Sender<()> {
        let (tx, rx) = oneshot::channel();
        assert!(self.apply_gate.lock().replace(rx).is_none());
        tx
    }

    fn fail_next_apply(&self) {
        *self.fail_next_apply.lock() = true;
    }

    async fn wait_for_finished(&self, count: usize) {
        self.wait_for(|events| {
            events
                .iter()
                .filter(|event| matches!(event, HostEvent::Finished { .. }))
                .count()
                == count
        })
        .await;
    }

    /// What the user was asked about, in order.
    fn asked(&self) -> Vec<String> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                HostEvent::Asked { request, .. } => match request.subject {
                    ExternalSubject::Command(command) => Some(command),
                    other => Some(format!("{other:?}")),
                },
                _ => None,
            })
            .collect()
    }

    /// Waits for the `count`th question and takes the user's side of the latest.
    async fn take_asker(&self, count: usize) -> ExternalAsker {
        self.wait_for(|_| self.asked().len() == count).await;
        self.askers.lock().pop().unwrap()
    }

    fn streams(&self) -> Vec<ResponseStreamId> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                HostEvent::BeginTurn { stream, .. } => Some(stream),
                _ => None,
            })
            .collect()
    }

    /// Every text applied to `stream`, in order.
    fn texts_on(&self, stream: &ResponseStreamId) -> Vec<String> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                HostEvent::Texts {
                    stream: on, texts, ..
                } if &on == stream => Some(texts),
                _ => None,
            })
            .flatten()
            .collect()
    }
}

fn message_texts(actions: &[ClientAction]) -> Vec<String> {
    let mut texts = Vec::new();
    for action in actions {
        match &action.action {
            Some(Action::AddMessagesToTask(add)) => {
                for message in &add.messages {
                    match &message.message {
                        Some(MessageKind::UserQuery(query)) => texts.push(query.query.clone()),
                        Some(MessageKind::AgentOutput(output)) => texts.push(output.text.clone()),
                        _ => {}
                    }
                }
            }
            Some(Action::AppendToMessageContent(append)) => {
                if let Some(MessageKind::AgentOutput(output)) = append
                    .message
                    .as_ref()
                    .and_then(|message| message.message.as_ref())
                {
                    texts.push(output.text.clone());
                }
            }
            _ => {}
        }
    }
    texts
}

#[async_trait]
impl TurnHost for RecordingHost {
    async fn begin_turn(&self) -> Result<ExternalHarnessTurn> {
        let n = {
            let mut opened = self.streams_opened.lock();
            *opened += 1;
            *opened
        };
        let request_id = format!("req-{n}");
        let stream_id = ResponseStreamId::for_shared_session(&StreamInit {
            conversation_id: "conversation".to_owned(),
            request_id: request_id.clone(),
            run_id: String::new(),
        });
        self.record(HostEvent::BeginTurn {
            stream: stream_id.clone(),
        });
        let gate = self.begin_gate.lock().take();
        if let Some(gate) = gate {
            gate.await.unwrap();
        }
        Ok(ExternalHarnessTurn {
            stream_id,
            request_id,
            conversation_id: ai_types::AIConversationId::new(),
            root_task_id: "root-task".to_owned(),
            needs_create_task: false,
        })
    }

    async fn apply_actions(
        &self,
        stream_id: &ResponseStreamId,
        actions: Vec<ClientAction>,
    ) -> Result<()> {
        if std::mem::take(&mut *self.fail_next_apply.lock()) {
            return Err(anyhow!("the conversation is gone"));
        }
        let texts = message_texts(&actions);
        if !texts.is_empty() {
            self.record(HostEvent::Texts {
                stream: stream_id.clone(),
                texts,
            });
        }
        let gate = self.apply_gate.lock().take();
        if let Some(gate) = gate {
            gate.await.unwrap();
        }
        Ok(())
    }

    async fn amend_tool_call(&self, _: ai_types::AIConversationId, message: Message) -> Result<()> {
        self.record(HostEvent::Amended {
            message: Box::new(message),
        });
        Ok(())
    }

    async fn finish_turn(
        &self,
        stream_id: ResponseStreamId,
        finished: StreamFinished,
    ) -> Result<()> {
        let reason = match finished.reason {
            Some(stream_finished::Reason::Done(_)) => "done",
            Some(stream_finished::Reason::InternalError(_)) => "internal_error",
            _ => "other",
        };
        self.record(HostEvent::Finished {
            stream: stream_id,
            reason,
            settling: self.state.is_settling(),
        });
        Ok(())
    }

    async fn cancel_turn(&self, stream_id: ResponseStreamId, by: TurnCancellation) {
        self.record(HostEvent::Cancelled {
            stream: stream_id,
            by,
            settling: self.state.is_settling(),
        });
    }

    async fn ask_permission(
        &self,
        _: AIConversationId,
        _: String,
        tool_call_id: String,
        request: ExternalPermissionRequest,
    ) -> Result<ExternalQuestion> {
        let (question, asker) = ExternalQuestion::new();
        self.askers.lock().push(asker);
        self.record(HostEvent::Asked {
            call: tool_call_id,
            request,
        });
        Ok(question)
    }

    async fn mark_conversation_cancelled(&self) {
        self.record(HostEvent::MarkedCancelled {
            settling: self.state.is_settling(),
        });
    }

    async fn interrupt_terminal(&self) {
        self.record(HostEvent::InterruptedTerminal);
    }

    async fn turn_driver_stopped(&self) {
        self.record(HostEvent::Stopped);
    }
}

struct Fixture {
    agent: FakeAgent,
    follow_ups: async_channel::Sender<ExternalHarnessPrompt>,
    cancels: async_channel::Sender<ExternalHarnessCancel>,
    host: Arc<RecordingHost>,
    state: Arc<TurnState>,
    connection: Arc<AcpConnection>,
    flush_gate: FlushGate,
}

impl Fixture {
    /// Delivers a follow-up without waiting for the driver to take it, for tests that hold the
    /// driver in a gate first.
    async fn send_follow_up_now(&self, text: &str) {
        self.follow_ups
            .send(ExternalHarnessPrompt {
                text: text.to_owned(),
                attachments: Vec::new(),
            })
            .await
            .unwrap();
    }

    /// Delivers a follow-up and waits until the driver has taken it off the channel, so a test
    /// can reason about what the driver did with it.
    async fn send_follow_up(&self, text: &str) {
        self.send_follow_up_now(text).await;
        while !self.follow_ups.is_empty() {
            futures_lite::future::yield_now().await;
        }
    }

    async fn send_interrupt(&self) {
        self.cancels.send(ExternalHarnessCancel).await.unwrap();
    }

    /// Closes the controller's sinks, which ends the turn driver once it is between turns.
    fn unbind(self) -> (Arc<RecordingHost>, Arc<TurnState>) {
        let Fixture { host, state, .. } = self;
        (host, state)
    }
}

fn rejecting_handler() -> AgentRequestHandler {
    Arc::new(|method, _, _| futures::future::ready(Err(RpcError::method_not_found(method))).boxed())
}

/// A handler that never answers permission requests, so they stay pending until the turn
/// driver answers them itself.
fn parking_permission_handler() -> AgentRequestHandler {
    Arc::new(|method, _, _| match method {
        "session/request_permission" => futures::future::pending().boxed(),
        other => futures::future::ready(Err(RpcError::method_not_found(other))).boxed(),
    })
}

fn start(
    handler: AgentRequestHandler,
    cancel_deadline: Duration,
) -> (TurnDriver, AcpTurnMapper, Fixture) {
    let (client_writer, agent_reader) = pipe();
    let flush_gate = client_writer.1.clone();
    let (agent_writer, client_reader) = pipe();
    let executor = Arc::new(Background::new(1, |_| "acp-turn-driver-test".to_string()));
    let (connection, notifications) =
        AcpConnection::new(client_reader, client_writer, handler, &executor);
    let connection = Arc::new(connection);
    let state = Arc::new(TurnState::default());
    let host = Arc::new(RecordingHost::new(state.clone()));
    let (follow_up_tx, follow_up_rx) = async_channel::unbounded();
    let (cancel_tx, cancel_rx) = async_channel::unbounded();
    let turn = block_on(host.begin_turn()).unwrap();
    let mapper = AcpTurnMapper::new(
        "task-1".to_owned(),
        turn.request_id.clone(),
        KnownMcpServers::default(),
    );
    let driver = TurnDriver {
        connection: connection.clone(),
        notifications,
        follow_ups: Some(follow_up_rx),
        cancels: Some(cancel_rx),
        questions: None,
        unwritten_answers: UnwrittenAnswers::default(),
        host: host.clone(),
        state: state.clone(),
        harness: Harness::Unknown,
        turn,
        session_id: SESSION.to_owned(),
        suppressed_startup_message: None,
        prompt_text: "initial prompt".to_owned(),
        attachments: Arc::new(AttachmentResolver::new()),
        queued: VecDeque::new(),
        cancel_deadline,
        steer_settle_deadline: STEER_SETTLE_DEADLINE,
        timer_factory: Arc::new(|_| no_deadline()),
        steering_supported: false,
        steering: None,
        awaiting_steer: VecDeque::new(),
        late_steers: Mutex::new(FuturesUnordered::new()),
    };
    let fixture = Fixture {
        agent: FakeAgent {
            from_client: BufReader::new(agent_reader),
            to_client: agent_writer,
            _executor: executor,
        },
        follow_ups: follow_up_tx,
        cancels: cancel_tx,
        host,
        state,
        connection,
        flush_gate,
    };
    (driver, mapper, fixture)
}

fn start_default() -> (TurnDriver, AcpTurnMapper, Fixture) {
    start(rejecting_handler(), STEER_CANCEL_DEADLINE)
}

fn start_manual() -> (TurnDriver, AcpTurnMapper, Fixture, Arc<ManualTimers>) {
    let (mut driver, mapper, fixture) = start_default();
    let timers = Arc::new(ManualTimers::default());
    driver.timer_factory = timers.factory();
    (driver, mapper, fixture, timers)
}

/// A driver talking to an agent that advertised `_session/steering`.
fn start_steering() -> (TurnDriver, AcpTurnMapper, Fixture) {
    let (mut driver, mapper, fixture) = start_default();
    driver.steering_supported = true;
    (driver, mapper, fixture)
}

/// Turns that have ended, whether their stream finished or they were cancelled.
fn ended_count(events: &[HostEvent]) -> usize {
    events
        .iter()
        .filter(|event| {
            matches!(
                event,
                HostEvent::Finished { .. } | HostEvent::Cancelled { .. }
            )
        })
        .count()
}

#[test]
fn a_follow_up_mid_turn_is_steered_into_the_turn_when_the_agent_supports_it() {
    let (driver, mut mapper, mut fixture) = start_steering();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.agent.send_chunk("working").await;

        fixture.send_follow_up("steer").await;
        let steer = fixture.agent.next_steer().await;
        assert_eq!(
            prompt_text(&steer),
            "steer",
            "no interruption note on a steer"
        );
        fixture.agent.answer_steer(&steer, "injected").await;
        fixture
            .host
            .wait_for(|events| {
                events.iter().any(
                    |event| matches!(event, HostEvent::Texts { texts, .. } if texts.contains(&"steer".to_owned())),
                )
            })
            .await;
        fixture.agent.send_chunk("changing course").await;
        fixture.agent.respond(&first, "end_turn").await;
        fixture
            .host
            .wait_for(|events| matches!(events.last(), Some(HostEvent::Finished { .. })))
            .await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));

    let streams = host.streams();
    assert_eq!(
        streams.len(),
        1,
        "the turn keeps running: {:?}",
        host.events()
    );
    assert_eq!(
        host.texts_on(&streams[0]),
        vec!["working", "steer", "changing course"],
        "the steered prompt is echoed where it joined the turn"
    );
    let events = host.events();
    assert!(
        !events.iter().any(|event| matches!(
            event,
            HostEvent::MarkedCancelled { .. } | HostEvent::Cancelled { .. }
        )),
        "{events:?}"
    );
    assert_eq!(
        &events[events.len() - 2..],
        &[
            HostEvent::Finished {
                stream: streams[0].clone(),
                reason: "done",
                settling: false,
            },
            HostEvent::Stopped,
        ]
    );
    assert!(!state.is_settling());
}

#[test]
fn pi_extension_notifications_are_not_shown_as_agent_output() {
    let (mut driver, mut mapper, mut fixture) = start_default();
    driver.harness = Harness::Pi;
    let script = async {
        let prompt = fixture.agent.next_prompt().await;
        fixture
            .agent
            .send(json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": SESSION,
                    "update": {
                        "sessionUpdate": "agent_message_chunk",
                        "content": { "type": "text", "text": "MCP: 1 servers connected (74 tools)" },
                        "_meta": { "piAcp": { "notify": { "level": "info" } } },
                    },
                },
            }))
            .await;
        fixture.agent.send_chunk("model output").await;
        fixture.agent.respond(&prompt, "end_turn").await;
        fixture.host.wait_for_finished(1).await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));
    assert_eq!(host.texts_on(&host.streams()[0]), vec!["model output"]);
}

#[test]
fn follow_ups_that_arrive_during_one_steer_are_steered_in_order() {
    let (driver, mut mapper, mut fixture) = start_steering();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("a").await;
        let steer_a = fixture.agent.next_steer().await;
        assert_eq!(prompt_text(&steer_a), "a");
        fixture.send_follow_up("b").await;
        fixture.agent.answer_steer(&steer_a, "injected").await;
        let steer_b = fixture.agent.next_steer().await;
        assert_eq!(
            prompt_text(&steer_b),
            "b",
            "the next steer waits for the first's answer"
        );
        fixture.agent.answer_steer(&steer_b, "injected").await;
        fixture
            .host
            .wait_for(|events| {
                events.iter().any(
                    |event| matches!(event, HostEvent::Texts { texts, .. } if texts.contains(&"b".to_owned())),
                )
            })
            .await;
        fixture.agent.respond(&first, "end_turn").await;
        fixture
            .host
            .wait_for(|events| matches!(events.last(), Some(HostEvent::Finished { .. })))
            .await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));

    let streams = host.streams();
    assert_eq!(streams.len(), 1);
    assert_eq!(host.texts_on(&streams[0]), vec!["a", "b"]);
}

#[test]
fn a_steer_the_agent_does_not_take_falls_back_to_cancelling_the_turn_in_arrival_order() {
    let (driver, mut mapper, mut fixture) = start_steering();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("a").await;
        let steer = fixture.agent.next_steer().await;
        fixture.send_follow_up("b").await;
        // Arrives while the steer is outstanding, so it is held behind it.
        fixture.send_follow_up("c").await;
        fixture.agent.answer_steer(&steer, "failed").await;
        fixture.agent.expect_cancel().await;
        fixture.agent.respond(&first, "cancelled").await;

        let second = fixture.agent.next_prompt().await;
        assert_eq!(
            second["params"]["prompt"],
            json!([
                {"type": "text", "text": format!("{STEER_INTERRUPTION_NOTE}\n\na")},
                {"type": "text", "text": "b"},
                {"type": "text", "text": "c"},
            ]),
            "the turn was cut short, so the agent is told, and nothing jumps the queue"
        );
        fixture.agent.respond(&second, "end_turn").await;
        fixture
            .host
            .wait_for(|events| ended_count(events) == 2)
            .await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));

    let streams = host.streams();
    assert_eq!(streams.len(), 2);
    assert_eq!(host.texts_on(&streams[1]), vec!["a", "b", "c"]);
    assert!(!state.is_settling());
}

#[test]
fn a_steer_answered_after_the_turn_ended_is_sent_as_a_turn_without_an_interruption_note() {
    let (driver, mut mapper, mut fixture) = start_steering();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("steer").await;
        let steer = fixture.agent.next_steer().await;
        // The turn ends on its own before the agent gets to the steer.
        fixture.agent.respond(&first, "end_turn").await;
        fixture.agent.answer_steer(&steer, "promptRequired").await;

        // No cancel: there was nothing left to cancel.
        let second = fixture.agent.next_prompt().await;
        assert_eq!(prompt_text(&second), "steer");
        fixture.agent.respond(&second, "end_turn").await;
        fixture
            .host
            .wait_for(|events| ended_count(events) == 2)
            .await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));

    let events = host.events();
    let streams = host.streams();
    assert_eq!(streams.len(), 2, "{events:?}");
    assert!(
        events.contains(&HostEvent::Finished {
            stream: streams[0].clone(),
            reason: "done",
            settling: true,
        }),
        "the first turn settles with a follow-up pending, so the idle exit is held off: {events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, HostEvent::MarkedCancelled { .. })),
        "{events:?}"
    );
    assert!(!state.is_settling());
}

#[test]
fn a_steer_that_started_a_detached_turn_cancels_it_and_sends_the_prompt_as_a_turn() {
    let (driver, mut mapper, mut fixture) = start_steering();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("steer").await;
        let steer = fixture.agent.next_steer().await;
        fixture.agent.answer_steer(&steer, "startedNewTurn").await;
        // The detached turn is stopped, and the original turn's response arrives as it
        // would have anyway.
        fixture.agent.expect_cancel().await;
        fixture.agent.respond(&first, "end_turn").await;

        let second = fixture.agent.next_prompt().await;
        assert_eq!(
            prompt_text(&second),
            "steer",
            "the original turn was not cut short, so no interruption note"
        );
        fixture.agent.respond(&second, "end_turn").await;
        fixture
            .host
            .wait_for(|events| ended_count(events) == 2)
            .await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));

    assert_eq!(host.streams().len(), 2, "{:?}", host.events());
    assert!(!state.is_settling());
}

#[test]
fn a_steer_the_agent_never_answers_is_sent_as_a_turn_once_the_turn_ends() {
    let (mut driver, mut mapper, mut fixture, timers) = start_manual();
    driver.steering_supported = true;
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("steer").await;
        let _steer = fixture.agent.next_steer().await;
        fixture.agent.respond(&first, "end_turn").await;
        timers.take(STEER_SETTLE_DEADLINE).await.send(()).unwrap();

        let second = fixture.agent.next_prompt().await;
        assert_eq!(prompt_text(&second), "steer");
        fixture.agent.respond(&second, "end_turn").await;
        fixture
            .host
            .wait_for(|events| ended_count(events) == 2)
            .await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));

    assert_eq!(host.streams().len(), 2, "{:?}", host.events());
}

#[test]
fn an_agent_that_rejects_the_steering_method_is_not_steered_again() {
    let (driver, mut mapper, mut fixture) = start_steering();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("a").await;
        let steer = fixture.agent.next_steer().await;
        fixture
            .agent
            .send(json!({
                "jsonrpc": "2.0",
                "id": steer["id"],
                "error": { "code": -32601, "message": "Method not found" },
            }))
            .await;
        fixture.agent.expect_cancel().await;
        fixture.agent.respond(&first, "cancelled").await;
        let second = fixture.agent.next_prompt().await;
        assert_eq!(
            prompt_text(&second),
            format!("{STEER_INTERRUPTION_NOTE}\n\na")
        );

        // The next mid-turn follow-up cancels straight away.
        fixture.send_follow_up("b").await;
        fixture.agent.expect_cancel().await;
        fixture.agent.respond(&second, "cancelled").await;
        let third = fixture.agent.next_prompt().await;
        assert_eq!(
            prompt_text(&third),
            format!("{STEER_INTERRUPTION_NOTE}\n\nb")
        );
        fixture.agent.respond(&third, "end_turn").await;
        fixture
            .host
            .wait_for(|events| ended_count(events) == 3)
            .await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));

    assert_eq!(host.streams().len(), 3, "{:?}", host.events());
}

#[test]
fn a_follow_up_mid_turn_cancels_the_turn_then_prompts_with_an_interruption_note() {
    let (driver, mut mapper, mut fixture) = start_default();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        assert_eq!(prompt_text(&first), "initial prompt");
        fixture.agent.send_chunk("working").await;
        fixture
            .host
            .wait_for(|events| {
                events
                    .iter()
                    .any(|event| matches!(event, HostEvent::Texts { texts, .. } if texts.contains(&"working".to_owned())))
            })
            .await;

        fixture.send_follow_up("steer").await;
        fixture.agent.expect_cancel().await;
        // What the agent streams before answering the cancel still belongs to the first turn.
        fixture.agent.send_chunk(" late").await;
        fixture.agent.respond(&first, "cancelled").await;

        let second = fixture.agent.next_prompt().await;
        assert_eq!(
            prompt_text(&second),
            format!("{STEER_INTERRUPTION_NOTE}\n\nsteer")
        );
        fixture.agent.respond(&second, "end_turn").await;
        fixture
            .host
            .wait_for(|events| matches!(events.last(), Some(HostEvent::Finished { .. })))
            .await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));

    let streams = host.streams();
    assert_eq!(streams.len(), 2, "{:?}", host.events());
    let (first, second) = (&streams[0], &streams[1]);
    assert_eq!(host.texts_on(first), vec!["working", " late"]);
    assert_eq!(
        host.texts_on(second),
        vec!["steer"],
        "the echo shows the user's text only"
    );
    let events = host.events();
    let first_cancelled = events
        .iter()
        .position(|event| matches!(event, HostEvent::Cancelled { stream, .. } if stream == first))
        .unwrap();
    let second_began = events
        .iter()
        .position(|event| matches!(event, HostEvent::BeginTurn { stream, .. } if stream == second))
        .unwrap();
    assert!(first_cancelled < second_began);
    assert_eq!(
        events[first_cancelled],
        HostEvent::Cancelled {
            stream: first.clone(),
            by: TurnCancellation::FollowUp,
            settling: true,
        },
        "the cancelled turn settles while the driver's idle exit is held off"
    );
    assert!(
        !events.iter().any(|event| matches!(
            event,
            HostEvent::Finished { stream, .. } if stream == first
        )),
        "the steered turn ends through the cancellation, not as a completed stream: {events:?}"
    );
    assert!(
        !events.iter().any(|event| matches!(
            event,
            HostEvent::MarkedCancelled { .. }
                | HostEvent::Cancelled {
                    by: TurnCancellation::Interrupt,
                    ..
                }
        )),
        "a steer never surfaces a cancelled conversation status: {events:?}"
    );
    assert_eq!(
        events[second_began],
        HostEvent::BeginTurn {
            stream: second.clone(),
        }
    );
    assert_eq!(
        &events[events.len() - 2..],
        &[
            HostEvent::Finished {
                stream: second.clone(),
                reason: "done",
                settling: false,
            },
            HostEvent::Stopped,
        ]
    );
    assert!(!state.is_settling());
}

#[test]
fn a_follow_up_between_turns_is_sent_without_a_cancel() {
    let (driver, mut mapper, mut fixture) = start_default();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.agent.respond(&first, "end_turn").await;
        fixture
            .host
            .wait_for(|events| matches!(events.last(), Some(HostEvent::Finished { .. })))
            .await;

        fixture.send_follow_up("next").await;
        let second = fixture.agent.next_prompt().await;
        assert_eq!(
            prompt_text(&second),
            "next",
            "no interruption note between turns"
        );
        fixture.agent.respond(&second, "end_turn").await;
        fixture
            .host
            .wait_for(|events| {
                events
                    .iter()
                    .filter(|event| matches!(event, HostEvent::Finished { .. }))
                    .count()
                    == 2
            })
            .await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));

    assert_eq!(
        host.events().last(),
        Some(&HostEvent::Stopped),
        "the host learns the driver stopped so cancellations fall back to the native path"
    );
    assert!(
        !host.events().iter().any(|event| matches!(
            event,
            HostEvent::Cancelled { .. } | HostEvent::MarkedCancelled { .. }
        )),
        "{:?}",
        host.events()
    );
}

#[test]
fn follow_ups_that_arrive_during_one_cancel_go_out_together_in_order() {
    let (driver, mut mapper, mut fixture) = start_default();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("a").await;
        fixture.send_follow_up("b").await;
        fixture.agent.expect_cancel().await;
        fixture.agent.respond(&first, "cancelled").await;

        // One cancel, then both prompts in one `session/prompt`, in arrival order.
        let second = fixture.agent.next_prompt().await;
        let blocks = second["params"]["prompt"].as_array().unwrap().clone();
        assert_eq!(blocks.len(), 2, "{second}");
        assert_eq!(
            blocks[0]["text"],
            format!("{STEER_INTERRUPTION_NOTE}\n\na"),
            "only the first prompt carries the interruption note"
        );
        assert_eq!(blocks[1]["text"], "b");
        fixture.agent.respond(&second, "end_turn").await;
        fixture
            .host
            .wait_for(|events| matches!(events.last(), Some(HostEvent::Finished { .. })))
            .await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));

    let streams = host.streams();
    assert_eq!(streams.len(), 2);
    assert!(
        host.events().contains(&HostEvent::Cancelled {
            stream: streams[0].clone(),
            by: TurnCancellation::FollowUp,
            settling: true,
        }),
        "{:?}",
        host.events()
    );
    assert_eq!(
        host.texts_on(&streams[1]),
        vec!["a", "b"],
        "each prompt is echoed"
    );
    assert!(!state.is_settling());
}

#[test]
fn exhausted_soft_cancels_retain_follow_ups_and_drain_updates_until_a_natural_final() {
    let (driver, mut mapper, mut fixture, timers) = start_manual();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("B").await;
        fixture.agent.expect_cancel().await;
        let grace = timers.take(STEER_CANCEL_DEADLINE).await;
        timers.take(Duration::from_secs(1)).await.send(()).unwrap();
        fixture.agent.expect_cancel().await;
        fixture.send_follow_up("C").await;
        timers.take(Duration::from_secs(3)).await.send(()).unwrap();
        fixture.agent.expect_cancel().await;
        fixture.agent.send_chunk("A after retries").await;
        fixture.host.wait_for(|events| events.iter().any(
            |event| matches!(event, HostEvent::Texts { texts, .. } if texts.contains(&"A after retries".to_owned()))
        )).await;
        assert_eq!(timers.requested().len(), MAX_FOLLOW_UP_CANCEL_ATTEMPTS);
        grace.send(()).unwrap();
        timers.wait_fired(STEER_CANCEL_DEADLINE).await;
        fixture.agent.send_chunk("A after grace").await;
        fixture.host.wait_for(|events| events.iter().any(
            |event| matches!(event, HostEvent::Texts { texts, .. } if texts.contains(&"A after grace".to_owned()))
        )).await;
        assert_eq!(fixture.host.streams().len(), 1);
        assert!(fixture.state.is_settling());
        assert!(fixture.state.is_in_turn());
        assert!(!fixture.host.events().iter().any(|event| matches!(
            event,
            HostEvent::InterruptedTerminal
                | HostEvent::Finished { .. }
                | HostEvent::Cancelled { .. }
        )));
        let mut requested = timers.requested();
        requested.sort();
        assert_eq!(
            requested,
            vec![
                Duration::from_secs(1),
                Duration::from_secs(3),
                STEER_CANCEL_DEADLINE
            ]
        );

        fixture.agent.respond(&first, "end_turn").await;
        let second = fixture.agent.next_prompt().await;
        assert_eq!(
            second["params"]["prompt"],
            json!([
                {"type": "text", "text": "B"}, {"type": "text", "text": "C"}
            ])
        );
        fixture.agent.respond(&second, "end_turn").await;
        fixture.host.wait_for_finished(2).await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));
    let streams = host.streams();
    assert_eq!(streams.len(), 2, "{:?}", host.events());
    assert_eq!(
        host.texts_on(&streams[0]),
        vec!["A after retries", "A after grace"]
    );
    assert_eq!(host.texts_on(&streams[1]), vec!["B", "C"]);
    assert!(!host.events().iter().any(|event| matches!(
        event,
        HostEvent::InterruptedTerminal | HostEvent::Cancelled { .. }
    )));
    assert!(!state.is_settling());
}

#[test]
fn a_pending_permission_request_is_answered_cancelled_when_a_follow_up_steers() {
    let (driver, mut mapper, mut fixture) =
        start(parking_permission_handler(), STEER_CANCEL_DEADLINE);
    let connection = fixture.connection.clone();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture
            .agent
            .send(json!({
                "jsonrpc": "2.0",
                "id": "perm-1",
                "method": "session/request_permission",
                "params": {
                    "sessionId": SESSION,
                    "toolCall": {"toolCallId": "call-1", "title": "Run"},
                    "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}],
                },
            }))
            .await;
        fixture.agent.read_barrier().await;
        assert_eq!(connection.pending_inbound_requests().len(), 1);

        fixture.send_follow_up("steer").await;
        fixture.agent.expect_cancel().await;
        let answer = fixture.agent.next_message().await;
        assert_eq!(answer["id"], "perm-1", "got {answer}");
        assert_eq!(answer["result"]["outcome"]["outcome"], "cancelled");
        fixture.agent.respond(&first, "cancelled").await;
        let second = fixture.agent.next_prompt().await;
        fixture.agent.respond(&second, "end_turn").await;
        fixture
            .host
            .wait_for(|events| matches!(events.last(), Some(HostEvent::Finished { .. })))
            .await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));
    assert_eq!(host.streams().len(), 2, "{:?}", host.events());
}

#[test]
fn follow_ups_after_expired_grace_do_not_rearm_cancellation_or_start_an_overlapping_prompt() {
    let (driver, mut mapper, mut fixture, timers) = start_manual();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("B").await;
        fixture.agent.expect_cancel().await;
        let retry_one = timers.take(Duration::from_secs(1)).await;
        let retry_three = timers.take(Duration::from_secs(3)).await;
        timers.take(STEER_CANCEL_DEADLINE).await.send(()).unwrap();
        timers.wait_fired(STEER_CANCEL_DEADLINE).await;
        assert!(retry_one.send(()).is_err());
        assert!(retry_three.send(()).is_err());
        fixture.send_follow_up("C after grace").await;
        assert_eq!(fixture.host.streams().len(), 1);
        assert_eq!(timers.requested().len(), 3);
        assert!(fixture.state.is_in_turn());
        assert!(fixture.state.is_settling());
        fixture.agent.read_barrier().await;
        fixture.agent.respond(&first, "end_turn").await;
        let second = fixture.agent.next_prompt().await;
        assert_eq!(
            second["params"]["prompt"],
            json!([
                {"type": "text", "text": "B"}, {"type": "text", "text": "C after grace"}
            ])
        );
        fixture.agent.respond(&second, "end_turn").await;
        fixture.host.wait_for_finished(2).await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));
    assert_eq!(host.streams().len(), 2, "{:?}", host.events());
}

#[test]
fn more_than_two_ready_batches_are_submitted_fifo_without_empty_prompts_or_duplicate_echoes() {
    let (mut driver, mut mapper, mut fixture) = start_default();
    let expected = (0..MAX_BATCHED_FOLLOW_UPS * 2 + 3)
        .map(|index| format!("follow-up-{index}"))
        .collect::<Vec<_>>();
    for text in &expected {
        driver.queued.push_back(QueuedFollowUp {
            prompt: ExternalHarnessPrompt {
                text: text.clone(),
                attachments: Vec::new(),
            },
        });
    }
    let script = async {
        let mut received = Vec::new();
        let mut prompts = 0;
        while received.len() < expected.len() {
            let prompt = fixture.agent.next_prompt().await;
            let mut texts = prompt["params"]["prompt"]
                .as_array()
                .unwrap()
                .iter()
                .map(|block| {
                    assert_eq!(block["type"], "text", "{block}");
                    block["text"].as_str().unwrap().to_owned()
                })
                .collect::<Vec<_>>();
            if prompts == 0 {
                assert_eq!(texts.remove(0), "initial prompt");
            }
            let remaining = expected.len() - received.len();
            assert_eq!(texts.len(), remaining.min(MAX_BATCHED_FOLLOW_UPS));
            assert!(texts.iter().all(|text| !text.is_empty()));
            received.extend(texts);
            fixture.agent.read_barrier().await;
            fixture.agent.respond(&prompt, "end_turn").await;
            prompts += 1;
            fixture.host.wait_for_finished(prompts).await;
        }
        assert_eq!(received, expected);
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));
    let streams = host.streams();
    assert_eq!(
        streams.len(),
        expected.len().div_ceil(MAX_BATCHED_FOLLOW_UPS)
    );
    let echoes = streams
        .iter()
        .flat_map(|stream| host.texts_on(stream))
        .collect::<Vec<_>>();
    assert_eq!(echoes, expected);
    assert!(!state.is_settling());
}

#[test]
fn stop_during_unsent_preparation_is_local_and_retains_later_fifo_input() {
    for opening_turn in [true, false] {
        let (driver, mut mapper, mut fixture) = start_default();
        let script = async {
            let finished_before = if opening_turn {
                0
            } else {
                let opening = fixture.agent.next_prompt().await;
                fixture.agent.respond(&opening, "end_turn").await;
                fixture.host.wait_for_finished(1).await;
                1
            };
            let release_apply = fixture.host.gate_next_apply();
            fixture.send_follow_up("B being prepared").await;
            fixture.send_follow_up_now("C not yet prepared").await;
            fixture.host.wait_for(|events| events.iter().any(
                |event| matches!(event, HostEvent::Texts { texts, .. } if texts.contains(&"B being prepared".to_owned()))
            )).await;
            fixture.send_interrupt().await;
            fixture
                .host
                .wait_for(|events| {
                    events
                        .iter()
                        .any(|event| matches!(event, HostEvent::Cancelled { .. }))
                })
                .await;
            assert!(
                release_apply.send(()).is_err(),
                "Stop must drop the unsent preparation"
            );
            assert!(
                !fixture
                    .host
                    .events()
                    .contains(&HostEvent::InterruptedTerminal)
            );
            let next = fixture.agent.next_prompt().await;
            assert_eq!(
                prompt_text(&next),
                format!("{STEER_INTERRUPTION_NOTE}\n\nC not yet prepared")
            );
            fixture.agent.read_barrier().await;
            fixture.agent.respond(&next, "end_turn").await;
            fixture.host.wait_for_finished(finished_before + 1).await;
            fixture.unbind()
        };
        let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));
        let streams = host.streams();
        let unsent = usize::from(!opening_turn);
        assert_eq!(streams.len(), unsent + 2, "{:?}", host.events());
        assert_eq!(host.texts_on(&streams[unsent]), vec!["B being prepared"]);
        assert_eq!(
            host.texts_on(&streams[unsent + 1]),
            vec!["C not yet prepared"]
        );
        assert!(!state.is_settling());
    }
}

#[test]
fn a_follow_up_cannot_begin_cancellation_until_the_prompt_flush_completes() {
    let (driver, mut mapper, mut fixture) = start_default();
    let (release, blocked) = oneshot::channel();
    *fixture.flush_gate.lock() = Some(blocked);
    let (host, state) = block_on(async {
        let run = driver.run(&mut mapper);
        futures::pin_mut!(run);
        assert!(futures::poll!(run.as_mut()).is_pending());
        let first = fixture.agent.next_prompt().await;
        fixture
            .send_follow_up_now("B after write, before flush")
            .await;
        assert!(futures::poll!(run.as_mut()).is_pending());
        assert!(!fixture.state.is_settling());
        release.send(()).unwrap();

        let script = async {
            fixture.agent.expect_cancel().await;
            fixture.agent.respond(&first, "cancelled").await;
            let second = fixture.agent.next_prompt().await;
            assert_eq!(
                prompt_text(&second),
                format!("{STEER_INTERRUPTION_NOTE}\n\nB after write, before flush")
            );
            fixture.agent.respond(&second, "end_turn").await;
            fixture.host.wait_for_finished(1).await;
            fixture.unbind()
        };
        let (result, ()) = join(script, run).await;
        result
    });
    assert_eq!(host.streams().len(), 2, "{:?}", host.events());
    assert!(!state.is_settling());
}

#[test]
fn a_cancel_lost_before_registration_is_retried_and_old_timers_cannot_cancel_the_next_prompt() {
    let (driver, mut mapper, mut fixture, timers) = start_manual();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("B").await;
        // The adapter has received bytes but has not registered this prompt yet.
        fixture.agent.expect_cancel().await;
        let retry = timers.take(Duration::from_secs(1)).await;
        let late_retry = timers.take(Duration::from_secs(3)).await;
        let late_grace = timers.take(STEER_CANCEL_DEADLINE).await;
        // Register the prompt before releasing the next cancellation attempt.
        retry.send(()).unwrap();
        fixture.agent.expect_cancel().await;
        fixture.agent.respond(&first, "cancelled").await;
        let second = fixture.agent.next_prompt().await;
        assert_eq!(
            prompt_text(&second),
            format!("{STEER_INTERRUPTION_NOTE}\n\nB")
        );
        assert!(
            late_retry.send(()).is_err(),
            "old retry must be dropped with A"
        );
        assert!(
            late_grace.send(()).is_err(),
            "old grace must be dropped with A"
        );
        fixture.agent.read_barrier().await;
        fixture.agent.respond(&second, "end_turn").await;
        fixture.host.wait_for_finished(1).await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));
    assert_eq!(host.streams().len(), 2, "{:?}", host.events());
    assert_eq!(host.texts_on(&host.streams()[1]), vec!["B"]);
    assert!(!state.is_settling());
}

#[test]
fn an_ignored_explicit_stop_uses_the_bounded_terminal_path() {
    let (driver, mut mapper, mut fixture, timers) = start_manual();
    let script = async {
        let _first = fixture.agent.next_prompt().await;
        fixture.send_interrupt().await;
        fixture.agent.expect_cancel().await;
        timers.take(STEER_CANCEL_DEADLINE).await.send(()).unwrap();
        fixture.host.wait_for_finished(1).await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));
    assert!(host.events().contains(&HostEvent::InterruptedTerminal));
    assert!(host.events().iter().any(|event| matches!(
        event,
        HostEvent::Finished {
            reason: "internal_error",
            settling: false,
            ..
        }
    )));
    assert_eq!(host.streams().len(), 1);
    assert_eq!(timers.requested(), vec![STEER_CANCEL_DEADLINE]);
    assert!(!state.is_settling());
}

#[test]
fn explicit_stop_upgrades_soft_cancellation_before_and_after_grace_expiry() {
    for expire_soft_grace in [false, true] {
        let (driver, mut mapper, mut fixture, timers) = start_manual();
        let script = async {
            let _first = fixture.agent.next_prompt().await;
            fixture.send_follow_up("B pending").await;
            fixture.agent.expect_cancel().await;
            let soft_grace = timers.take(STEER_CANCEL_DEADLINE).await;
            let retry_one = timers.take(Duration::from_secs(1)).await;
            let retry_three = timers.take(Duration::from_secs(3)).await;
            if expire_soft_grace {
                soft_grace.send(()).unwrap();
                timers.wait_fired(STEER_CANCEL_DEADLINE).await;
                assert!(fixture.state.is_settling());
            }
            fixture.send_interrupt().await;
            fixture.agent.expect_cancel().await;
            assert!(retry_one.send(()).is_err());
            assert!(retry_three.send(()).is_err());
            timers.take(STEER_CANCEL_DEADLINE).await.send(()).unwrap();
            fixture.host.wait_for_finished(1).await;
            fixture.unbind()
        };
        let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));
        assert!(
            host.events().contains(&HostEvent::InterruptedTerminal),
            "{expire_soft_grace}"
        );
        assert!(
            host.events().iter().any(|event| matches!(
                event,
                HostEvent::Finished {
                    reason: "internal_error",
                    settling: false,
                    ..
                }
            )),
            "{:?}",
            host.events()
        );
        assert_eq!(host.streams().len(), 1);
        assert!(!state.is_settling());
    }
}

#[test]
fn transport_eof_during_soft_cancellation_remains_an_error_and_cleans_pending_rows() {
    let (driver, mut mapper, mut fixture, _timers) = start_manual();
    let script = async {
        let _first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("B").await;
        fixture.agent.expect_cancel().await;
        fixture.agent.to_client.close().await.unwrap();
        fixture.host.wait_for_finished(1).await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));
    assert!(
        host.events().iter().any(|event| matches!(
            event,
            HostEvent::Finished {
                reason: "internal_error",
                ..
            }
        )),
        "{:?}",
        host.events()
    );
    assert!(!host.events().iter().any(|event| matches!(
        event,
        HostEvent::Cancelled { .. } | HostEvent::InterruptedTerminal
    )));
    assert_eq!(host.streams().len(), 1);
    assert!(!state.is_settling());
}

#[test]
fn an_interrupt_mid_turn_cancels_the_turn_and_marks_the_conversation_cancelled() {
    let (driver, mut mapper, mut fixture) = start_default();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_interrupt().await;
        fixture.agent.expect_cancel().await;
        fixture.agent.respond(&first, "cancelled").await;
        fixture
            .host
            .wait_for(|events| matches!(events.last(), Some(HostEvent::Cancelled { .. })))
            .await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));

    let events = host.events();
    let stream = host.streams()[0].clone();
    assert_eq!(
        &events[events.len() - 2..],
        &[
            // No follow-up is coming: the `Cancelled` status is the run settling, and the
            // driver's idle exit must act on it.
            HostEvent::Cancelled {
                stream,
                by: TurnCancellation::Interrupt,
                settling: false,
            },
            HostEvent::Stopped,
        ],
        "{events:?}"
    );
    assert_eq!(host.streams().len(), 1);
    assert!(!state.is_settling());
}

#[test]
fn an_agent_error_while_a_cancel_is_pending_counts_as_the_cancellation() {
    let (driver, mut mapper, mut fixture) = start_default();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_interrupt().await;
        fixture.agent.expect_cancel().await;
        fixture
            .agent
            .send(json!({
                "jsonrpc": "2.0",
                "id": first["id"],
                "error": { "code": -32603, "message": "aborted" },
            }))
            .await;
        fixture
            .host
            .wait_for(|events| matches!(events.last(), Some(HostEvent::Cancelled { .. })))
            .await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));

    assert!(
        host.events().iter().any(|event| matches!(
            event,
            HostEvent::Cancelled {
                by: TurnCancellation::Interrupt,
                ..
            }
        )),
        "{:?}",
        host.events()
    );
    assert!(
        !host
            .events()
            .iter()
            .any(|event| matches!(event, HostEvent::Finished { .. })),
        "{:?}",
        host.events()
    );
}

#[test]
fn an_interrupt_between_turns_is_applied_at_once() {
    let (driver, mut mapper, mut fixture) = start_default();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.agent.respond(&first, "end_turn").await;
        fixture
            .host
            .wait_for(|events| matches!(events.last(), Some(HostEvent::Finished { .. })))
            .await;
        fixture.send_interrupt().await;
        fixture
            .host
            .wait_for(|events| matches!(events.last(), Some(HostEvent::MarkedCancelled { .. })))
            .await;
        fixture.unbind()
    };
    let ((_, _), ()) = block_on(join(script, driver.run(&mut mapper)));
}

#[test]
fn turn_state_reports_idle_once_the_prompt_resolves() {
    let state = Arc::new(TurnState::default());
    state.set_in_turn(true);
    let mut wait = Box::pin(state.wait_until_idle());
    block_on(async {
        assert!(futures::poll!(wait.as_mut()).is_pending());
    });
    state.set_in_turn(false);
    block_on(wait);
    assert!(!state.is_in_turn());
}

#[test]
fn opening_batch_preserves_attachments_across_preparation() {
    let (mut driver, mut mapper, mut fixture) = start_default();
    driver.queued.push_back(QueuedFollowUp {
        prompt: ExternalHarnessPrompt {
            text: "B".to_owned(),
            attachments: vec![AIAgentAttachment::PlainText("B context".to_owned())],
        },
    });
    driver.queued.push_back(QueuedFollowUp {
        prompt: ExternalHarnessPrompt {
            text: "C".to_owned(),
            attachments: Vec::new(),
        },
    });
    let release = fixture.host.gate_next_apply();
    let script = async {
        fixture.host.wait_for(|events| events.iter().any(
            |event| matches!(event, HostEvent::Texts { texts, .. } if texts.contains(&"B".to_owned()))
        )).await;
        fixture.send_follow_up_now("D during preparation").await;
        release.send(()).unwrap();
        let opening = fixture.agent.next_prompt().await;
        assert_eq!(
            opening["params"]["prompt"],
            json!([
                {"type": "text", "text": "initial prompt"},
                {"type": "text", "text": "B"},
                {"type": "text", "text": "<attached_text>\nB context\n</attached_text>"},
                {"type": "text", "text": "C"},
                {"type": "text", "text": "D during preparation"}
            ])
        );
        fixture.agent.read_barrier().await;
        fixture.agent.respond(&opening, "end_turn").await;
        fixture.host.wait_for_finished(1).await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));
    assert_eq!(host.streams().len(), 1, "{:?}", host.events());
    assert_eq!(
        host.texts_on(&host.streams()[0]),
        vec!["B", "C", "D during preparation"]
    );
    assert!(!state.is_settling());
}

#[test]
fn idle_batch_preserves_fifo_across_async_preparation() {
    let (driver, mut mapper, mut fixture) = start_default();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.agent.respond(&first, "end_turn").await;
        fixture.host.wait_for_finished(1).await;
        let release = fixture.host.gate_next_begin();
        fixture.send_follow_up("B").await;
        fixture.send_follow_up_now("C ready").await;
        fixture
            .host
            .wait_for(|events| {
                events
                    .iter()
                    .filter(|event| matches!(event, HostEvent::BeginTurn { .. }))
                    .count()
                    == 2
            })
            .await;
        fixture.send_follow_up_now("D during preparation").await;
        release.send(()).unwrap();
        let second = fixture.agent.next_prompt().await;
        assert_eq!(
            second["params"]["prompt"],
            json!([
                {"type": "text", "text": "B"},
                {"type": "text", "text": "C ready"},
                {"type": "text", "text": "D during preparation"}
            ])
        );
        fixture.agent.read_barrier().await;
        fixture.agent.respond(&second, "end_turn").await;
        fixture.host.wait_for_finished(2).await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));
    let streams = host.streams();
    assert_eq!(streams.len(), 2, "{:?}", host.events());
    assert_eq!(
        host.texts_on(&streams[1]),
        vec!["B", "C ready", "D during preparation"]
    );
    assert!(
        !host
            .events()
            .iter()
            .any(|event| matches!(event, HostEvent::Cancelled { .. }))
    );
}

#[test]
fn a_ready_final_beats_retry_and_grace_and_drains_ready_input_into_the_held_batch() {
    let (driver, mut mapper, mut fixture, timers) = start_manual();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("B held").await;
        fixture.agent.expect_cancel().await;
        let retry_one = timers.take(Duration::from_secs(1)).await;
        let retry_three = timers.take(Duration::from_secs(3)).await;
        let grace = timers.take(STEER_CANCEL_DEADLINE).await;
        let release = fixture.host.gate_next_apply();
        fixture.agent.send_chunk("A final chunk").await;
        fixture.host.wait_for(|events| events.iter().any(
            |event| matches!(event, HostEvent::Texts { texts, .. } if texts.contains(&"A final chunk".to_owned()))
        )).await;
        fixture.send_follow_up_now("C ready").await;
        fixture.send_follow_up_now("D after final").await;
        fixture.agent.respond(&first, "end_turn").await;
        fixture.agent.read_barrier().await;
        retry_one.send(()).unwrap();
        retry_three.send(()).unwrap();
        grace.send(()).unwrap();
        release.send(()).unwrap();
        fixture.host.wait_for_finished(1).await;
        let second = fixture.agent.next_prompt().await;
        assert_eq!(
            second["params"]["prompt"],
            json!([
                {"type": "text", "text": "B held"},
                {"type": "text", "text": "C ready"},
                {"type": "text", "text": "D after final"}
            ])
        );
        fixture.agent.respond(&second, "end_turn").await;
        fixture.host.wait_for_finished(2).await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));
    let streams = host.streams();
    assert_eq!(streams.len(), 2, "{:?}", host.events());
    assert_eq!(host.texts_on(&streams[0]), vec!["A final chunk"]);
    assert_eq!(
        host.texts_on(&streams[1]),
        vec!["B held", "C ready", "D after final"]
    );
    assert!(!host.events().iter().any(|event| matches!(
        event,
        HostEvent::InterruptedTerminal | HostEvent::Cancelled { .. }
    )));
}

#[test]
fn follow_ups_held_through_a_failed_turn_go_out_as_the_next_turn() {
    let (driver, mut mapper, mut fixture) = start_steering();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("kept").await;
        let steer = fixture.agent.next_steer().await;
        fixture
            .agent
            .send(json!({
                "jsonrpc": "2.0",
                "id": first["id"],
                "error": { "code": -32603, "message": "model overloaded" },
            }))
            .await;
        fixture.agent.answer_steer(&steer, "promptRequired").await;

        let second = fixture.agent.next_prompt().await;
        assert_eq!(prompt_text(&second), "kept");
        fixture.agent.respond(&second, "end_turn").await;
        fixture.host.wait_for_finished(2).await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));

    let streams = host.streams();
    assert_eq!(streams.len(), 2, "{:?}", host.events());
    let events = host.events();
    assert!(
        events.contains(&HostEvent::Finished {
            stream: streams[0].clone(),
            reason: "internal_error",
            settling: true,
        }),
        "the failed turn ends with the follow-up still to send: {events:?}"
    );
    assert_eq!(host.texts_on(&streams[1]), vec!["kept"]);
    assert!(!state.is_settling());
}

/// The error the Claude adapter rejects a prompt with when the API left a server tool call
/// unanswered, as observed on a production run.
fn unanswered_server_tool_error() -> Value {
    json!({
        "code": -32603,
        "message": "Internal error: Claude ended the turn without returning results for tool \
                    calls: srvtoolu_018jms7VSGbY5G5N2SagnC2M",
        "data": { "errorKind": "incomplete_tool_call" },
    })
}

/// Runs one turn the agent answers with `error` and returns what the host saw.
fn run_failed_turn(harness: Harness, error: Value) -> Arc<RecordingHost> {
    let (mut driver, mut mapper, mut fixture) = start_default();
    driver.harness = harness;
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.agent.fail(&first, error).await;
        fixture.host.wait_for_finished(1).await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));
    assert_eq!(host.streams().len(), 1, "{:?}", host.events());
    assert!(!state.is_settling());
    assert!(!state.is_in_turn());
    host
}

/// How the only turn's stream was finished.
fn finish_reason(host: &RecordingHost) -> &'static str {
    host.events()
        .into_iter()
        .find_map(|event| match event {
            HostEvent::Finished { reason, .. } => Some(reason),
            _ => None,
        })
        .expect("the turn's stream was finished")
}

#[test]
fn an_agent_error_fails_the_turn_for_every_harness() {
    let overloaded = json!({ "code": -32603, "message": "model overloaded" });
    for harness in [Harness::Claude, Harness::Codex, Harness::Pi] {
        let host = run_failed_turn(harness, overloaded.clone());
        assert_eq!(finish_reason(&host), "internal_error", "{harness}");
    }
}

#[test]
fn claude_rejecting_a_prompt_for_an_unanswered_server_tool_call_ends_the_turn_normally() {
    let host = run_failed_turn(Harness::Claude, unanswered_server_tool_error());
    assert_eq!(finish_reason(&host), "done");
}

#[test]
fn the_unanswered_server_tool_reading_is_claudes_alone() {
    for harness in [Harness::Codex, Harness::Pi, Harness::Unknown] {
        let host = run_failed_turn(harness, unanswered_server_tool_error());
        assert_eq!(finish_reason(&host), "internal_error", "{harness}");
    }

    let client_tool_unanswered = json!({
        "code": -32603,
        "message": "Internal error: Claude ended the turn without returning results for tool \
                    calls: toolu_01ClientToolCall",
        "data": { "errorKind": "incomplete_tool_call" },
    });
    let host = run_failed_turn(Harness::Claude, client_tool_unanswered);
    assert_eq!(
        finish_reason(&host),
        "internal_error",
        "a client tool call left without a result is a real failure"
    );
}

#[test]
fn an_unanswered_server_tool_error_while_a_cancel_is_pending_is_still_the_cancellation() {
    let (mut driver, mut mapper, mut fixture) = start_default();
    driver.harness = Harness::Claude;
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_interrupt().await;
        fixture.agent.expect_cancel().await;
        fixture
            .agent
            .fail(&first, unanswered_server_tool_error())
            .await;
        fixture
            .host
            .wait_for(|events| matches!(events.last(), Some(HostEvent::Cancelled { .. })))
            .await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));

    assert!(
        host.events().iter().any(|event| matches!(
            event,
            HostEvent::Cancelled {
                by: TurnCancellation::Interrupt,
                ..
            }
        )),
        "{:?}",
        host.events()
    );
}

#[test]
fn a_follow_up_held_through_a_completed_turn_the_agent_rejected_goes_out_as_the_next_turn() {
    let (mut driver, mut mapper, mut fixture) = start_steering();
    driver.harness = Harness::Claude;
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("kept").await;
        let steer = fixture.agent.next_steer().await;
        fixture
            .agent
            .fail(&first, unanswered_server_tool_error())
            .await;
        fixture.agent.answer_steer(&steer, "promptRequired").await;

        let second = fixture.agent.next_prompt().await;
        assert_eq!(prompt_text(&second), "kept");
        fixture.agent.respond(&second, "end_turn").await;
        fixture.host.wait_for_finished(2).await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));

    let streams = host.streams();
    assert_eq!(streams.len(), 2, "{:?}", host.events());
    let events = host.events();
    assert!(
        events.contains(&HostEvent::Finished {
            stream: streams[0].clone(),
            reason: "done",
            settling: true,
        }),
        "the rejected turn ends as done with the follow-up still to send: {events:?}"
    );
    assert_eq!(host.texts_on(&streams[1]), vec!["kept"]);
    assert!(!state.is_settling());
}

#[test]
fn an_interrupt_while_steers_are_outstanding_holds_the_follow_ups_behind_the_steer() {
    let (driver, mut mapper, mut fixture) = start_steering();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("a").await;
        let steer_a = fixture.agent.next_steer().await;
        fixture.send_follow_up("b").await;
        fixture.send_interrupt().await;
        fixture.agent.expect_cancel().await;
        // The agent takes "a" into the turn being cancelled; "b" must not follow it there.
        fixture.agent.answer_steer(&steer_a, "injected").await;
        fixture.agent.respond(&first, "cancelled").await;

        let second = fixture.agent.next_prompt().await;
        assert_eq!(
            prompt_text(&second),
            format!("{STEER_INTERRUPTION_NOTE}\n\nb"),
            "no steer for b; it is sent as a turn after the cancel"
        );
        fixture.agent.respond(&second, "end_turn").await;
        fixture
            .host
            .wait_for(|events| ended_count(events) == 2)
            .await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));

    let streams = host.streams();
    assert_eq!(streams.len(), 2, "{:?}", host.events());
    assert_eq!(host.texts_on(&streams[0]), vec!["a"]);
    assert_eq!(host.texts_on(&streams[1]), vec!["b"]);
    assert!(!state.is_settling());
}

#[test]
fn a_steer_answered_injected_after_the_turn_ended_is_sent_as_a_turn() {
    let (driver, mut mapper, mut fixture) = start_steering();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("steer").await;
        let steer = fixture.agent.next_steer().await;
        // The turn ends before the agent gets to the steer, which it then claims to have taken.
        fixture.agent.respond(&first, "end_turn").await;
        fixture.agent.answer_steer(&steer, "injected").await;

        let second = fixture.agent.next_prompt().await;
        assert_eq!(
            prompt_text(&second),
            "steer",
            "no cancel and no interruption note"
        );
        fixture.agent.respond(&second, "end_turn").await;
        fixture
            .host
            .wait_for(|events| ended_count(events) == 2)
            .await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));

    let streams = host.streams();
    assert_eq!(streams.len(), 2, "{:?}", host.events());
    assert!(
        host.texts_on(&streams[0]).is_empty(),
        "nothing is echoed after the turn's final output: {:?}",
        host.events()
    );
    assert_eq!(host.texts_on(&streams[1]), vec!["steer"]);
    assert!(!host.events().iter().any(|event| matches!(
        event,
        HostEvent::Cancelled { .. } | HostEvent::MarkedCancelled { .. }
    )));
    assert!(!state.is_settling());
}

#[test]
fn prompt_required_mid_turn_waits_for_the_turn_instead_of_cancelling_it() {
    let (mut driver, mut mapper, mut fixture) =
        start(parking_permission_handler(), STEER_CANCEL_DEADLINE);
    driver.steering_supported = true;
    let connection = fixture.connection.clone();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        // The agent is waiting on the client (e.g. for plan approval) when the steer arrives.
        fixture
            .agent
            .send(json!({
                "jsonrpc": "2.0",
                "id": "perm-1",
                "method": "session/request_permission",
                "params": {
                    "sessionId": SESSION,
                    "toolCall": {"toolCallId": "call-1", "title": "Apply plan"},
                    "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}],
                },
            }))
            .await;
        fixture.agent.read_barrier().await;
        assert_eq!(connection.pending_inbound_requests().len(), 1);

        fixture.send_follow_up("later").await;
        let steer = fixture.agent.next_steer().await;
        fixture.agent.answer_steer(&steer, "promptRequired").await;
        // The steer's answer is read before this chunk, so once it has landed the driver has
        // decided what to do with the follow-up.
        fixture.agent.send_chunk("still working").await;
        fixture
            .host
            .wait_for(|events| {
                events.iter().any(|event| {
                    matches!(event, HostEvent::Texts { texts, .. } if texts.contains(&"still working".to_owned()))
                })
            })
            .await;
        assert_eq!(
            connection.pending_inbound_requests().len(),
            1,
            "the permission request is left for the agent's turn to finish"
        );
        fixture.agent.respond(&first, "end_turn").await;

        // No cancel and no answer to the permission request were written before the prompt.
        let second = fixture.agent.next_prompt().await;
        assert_eq!(prompt_text(&second), "later", "no interruption note");
        fixture.agent.respond(&second, "end_turn").await;
        fixture
            .host
            .wait_for(|events| ended_count(events) == 2)
            .await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));

    let events = host.events();
    let streams = host.streams();
    assert_eq!(streams.len(), 2, "{events:?}");
    assert!(
        events.contains(&HostEvent::Finished {
            stream: streams[0].clone(),
            reason: "done",
            settling: true,
        }),
        "the first turn ends on its own with the follow-up pending: {events:?}"
    );
    assert!(!events.iter().any(|event| matches!(
        event,
        HostEvent::Cancelled { .. } | HostEvent::MarkedCancelled { .. }
    )));
    assert_eq!(host.texts_on(&streams[1]), vec!["later"]);
    assert!(!state.is_settling());
}

#[test]
fn a_steer_answered_after_the_settle_deadline_is_not_sent_again() {
    let (mut driver, mut mapper, mut fixture, timers) = start_manual();
    driver.steering_supported = true;
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("steer").await;
        let steer = fixture.agent.next_steer().await;
        fixture.agent.respond(&first, "end_turn").await;
        timers.take(STEER_SETTLE_DEADLINE).await.send(()).unwrap();

        let second = fixture.agent.next_prompt().await;
        assert_eq!(prompt_text(&second), "steer");
        // The agent only now gets to the steer, with the re-sent prompt in flight.
        fixture.agent.answer_steer(&steer, "injected").await;
        fixture.agent.respond(&second, "end_turn").await;
        fixture
            .host
            .wait_for(|events| ended_count(events) == 2)
            .await;

        // The late answer changed nothing: the next thing sent is the next follow-up.
        fixture.send_follow_up("after").await;
        let third = fixture.agent.next_prompt().await;
        assert_eq!(prompt_text(&third), "after");
        fixture.agent.respond(&third, "end_turn").await;
        fixture
            .host
            .wait_for(|events| ended_count(events) == 3)
            .await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));

    let streams = host.streams();
    assert_eq!(streams.len(), 3, "{:?}", host.events());
    assert!(host.texts_on(&streams[0]).is_empty());
    assert_eq!(host.texts_on(&streams[1]), vec!["steer"]);
    assert_eq!(host.texts_on(&streams[2]), vec!["after"]);
    assert!(!state.is_settling());
}

#[test]
fn a_host_error_after_an_injected_steer_does_not_send_it_again() {
    let (driver, mut mapper, mut fixture) = start_steering();
    let script = async {
        let _first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("taken").await;
        let steer = fixture.agent.next_steer().await;
        // The agent has the prompt; echoing it fails on our side and the turn ends in error.
        fixture.host.fail_next_apply();
        fixture.agent.answer_steer(&steer, "injected").await;
        fixture
            .host
            .wait_for(|events| {
                events.iter().any(|event| {
                    matches!(
                        event,
                        HostEvent::Finished {
                            reason: "internal_error",
                            ..
                        }
                    )
                })
            })
            .await;

        // The agent is still connected, so anything held would go out now; nothing is.
        fixture.send_follow_up("next").await;
        let second = fixture.agent.next_prompt().await;
        assert_eq!(
            prompt_text(&second),
            "next",
            "the taken prompt is not sent again"
        );
        fixture.agent.respond(&second, "end_turn").await;
        fixture
            .host
            .wait_for(|events| ended_count(events) == 2)
            .await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));

    let streams = host.streams();
    assert_eq!(streams.len(), 2, "{:?}", host.events());
    assert_eq!(host.texts_on(&streams[1]), vec!["next"]);
    assert!(!state.is_settling());
}

#[test]
fn an_agent_that_rejects_the_steering_request_is_not_steered_again() {
    let (driver, mut mapper, mut fixture) = start_steering();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        fixture.send_follow_up("a").await;
        let steer = fixture.agent.next_steer().await;
        fixture
            .agent
            .send(json!({
                "jsonrpc": "2.0",
                "id": steer["id"],
                "error": { "code": -32602, "message": "unsupported steering idleBehavior" },
            }))
            .await;
        fixture.agent.expect_cancel().await;
        fixture.agent.respond(&first, "cancelled").await;
        let second = fixture.agent.next_prompt().await;
        assert_eq!(
            prompt_text(&second),
            format!("{STEER_INTERRUPTION_NOTE}\n\na")
        );

        // The next mid-turn follow-up cancels straight away rather than pay the same rejection.
        fixture.send_follow_up("b").await;
        fixture.agent.expect_cancel().await;
        fixture.agent.respond(&second, "cancelled").await;
        let third = fixture.agent.next_prompt().await;
        assert_eq!(
            prompt_text(&third),
            format!("{STEER_INTERRUPTION_NOTE}\n\nb")
        );
        fixture.agent.respond(&third, "end_turn").await;
        fixture
            .host
            .wait_for(|events| ended_count(events) == 3)
            .await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));

    assert_eq!(host.streams().len(), 3, "{:?}", host.events());
}

#[test]
fn follow_ups_a_prompt_could_not_carry_are_steered_into_its_turn() {
    let (mut driver, mut mapper, mut fixture) = start_steering();
    let expected = (0..MAX_BATCHED_FOLLOW_UPS + 1)
        .map(|index| format!("follow-up-{index}"))
        .collect::<Vec<_>>();
    for text in &expected {
        driver.queued.push_back(QueuedFollowUp {
            prompt: ExternalHarnessPrompt {
                text: text.clone(),
                attachments: Vec::new(),
            },
        });
    }
    let overflow = expected[MAX_BATCHED_FOLLOW_UPS].clone();
    let script = async {
        let first = fixture.agent.next_prompt().await;
        let carried = first["params"]["prompt"].as_array().unwrap().len();
        assert_eq!(carried, 1 + MAX_BATCHED_FOLLOW_UPS, "{first}");
        // The one the prompt could not carry joins the turn instead of waiting for the next.
        let steer = fixture.agent.next_steer().await;
        assert_eq!(prompt_text(&steer), overflow);
        // A follow-up arriving meanwhile queues behind it rather than cancelling the turn.
        fixture.send_follow_up("late").await;
        fixture.agent.answer_steer(&steer, "injected").await;
        let steer_late = fixture.agent.next_steer().await;
        assert_eq!(prompt_text(&steer_late), "late");
        fixture.agent.answer_steer(&steer_late, "injected").await;
        fixture
            .host
            .wait_for(|events| {
                events.iter().any(
                    |event| matches!(event, HostEvent::Texts { texts, .. } if texts.contains(&"late".to_owned())),
                )
            })
            .await;
        fixture.agent.respond(&first, "end_turn").await;
        fixture
            .host
            .wait_for(|events| matches!(events.last(), Some(HostEvent::Finished { .. })))
            .await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));

    let streams = host.streams();
    assert_eq!(streams.len(), 1, "no cancel: {:?}", host.events());
    let mut echoes = expected.clone();
    echoes.push("late".to_owned());
    assert_eq!(host.texts_on(&streams[0]), echoes);
    assert!(!host.events().iter().any(|event| matches!(
        event,
        HostEvent::Cancelled { .. } | HostEvent::MarkedCancelled { .. }
    )));
    assert!(!state.is_settling());
}

#[test]
fn unbinding_during_a_turn_ends_the_driver_once_the_turn_finishes() {
    let (driver, mut mapper, mut fixture) = start_default();
    let script = async {
        // Hold the opening turn on its first stream update, then close the controller's
        // follow-up channel: the close lands while the turn is open, not between turns.
        let release_apply = fixture.host.gate_next_apply();
        fixture.follow_ups.close();
        release_apply.send(()).unwrap();

        let opening = fixture.agent.next_prompt().await;
        fixture.agent.respond(&opening, "end_turn").await;
        fixture
            .host
            .wait_for(|events| {
                events
                    .iter()
                    .any(|event| matches!(event, HostEvent::Stopped))
            })
            .await;
        fixture.unbind()
    };
    let ((host, state), ()) = block_on(join(script, driver.run(&mut mapper)));

    assert!(
        host.events()
            .iter()
            .any(|event| matches!(event, HostEvent::Stopped)),
        "the turn driver should stop once the conversation is unbound: {:?}",
        host.events()
    );
    assert!(!state.is_settling());
}

fn choice() -> ExternalPermissionOption {
    ExternalPermissionOption {
        id: "approved".to_owned(),
        name: "Go ahead".to_owned(),
        kind: ExternalOptionKind::AllowOnce,
    }
}

/// A driver whose agent's permission requests are all put to the user. The answer's outcome
/// names what became of the question.
fn start_asking() -> (TurnDriver, AcpTurnMapper, Fixture) {
    start_answering_after(Duration::ZERO)
}

/// Like [`start_asking`], with each answer on its way to the agent for `delay`.
fn start_answering_after(delay: Duration) -> (TurnDriver, AcpTurnMapper, Fixture) {
    let (question_tx, question_rx) = async_channel::unbounded();
    let unwritten_answers = UnwrittenAnswers::default();
    let driver_answers = unwritten_answers.clone();
    let handler: AgentRequestHandler = Arc::new(move |method, params: Value, written| {
        if method != "session/request_permission" {
            return futures::future::ready(Err(RpcError::method_not_found(method))).boxed();
        }
        let questions = question_tx.clone();
        let (reply, answer) = unwritten_answers.reply(written);
        async move {
            let call: ToolCallFields = serde_json::from_value(params["toolCall"].clone()).unwrap();
            questions
                .send(PermissionQuestion {
                    call,
                    effect: ExternalEffect::Other,
                    options: vec![choice()],
                    reply,
                })
                .await
                .unwrap();
            let answer = answer.await;
            if !delay.is_zero() {
                Timer::after(delay).await;
            }
            Ok(match answer {
                Ok(ExternalAnswer::Chosen(option)) => json!(option.id),
                Ok(ExternalAnswer::Refused) => json!("refused"),
                Err(_) => json!("cancelled"),
            })
        }
        .boxed()
    });
    let (mut driver, mapper, fixture) = start(handler, STEER_CANCEL_DEADLINE);
    driver.questions = Some(question_rx);
    driver.unwritten_answers = driver_answers;
    (driver, mapper, fixture)
}

impl FakeAgent {
    async fn request_command(&mut self, id: &str, command: &str) {
        self.send(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "session/request_permission",
            "params": {
                "sessionId": SESSION,
                "toolCall": {
                    "toolCallId": format!("call-{id}"),
                    "kind": "execute",
                    "rawInput": { "command": command },
                },
                "options": [],
            },
        }))
        .await;
    }

    /// Reports the call `id` done.
    async fn complete_call(&mut self, id: &str) {
        self.send(json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": { "sessionId": SESSION, "update": {
                "sessionUpdate": "tool_call_update",
                "toolCallId": id,
                "status": "completed",
            } },
        }))
        .await;
    }

    /// Reads the next message, which must answer the request `id` with `result`.
    async fn expect_answer(&mut self, id: &str, result: &str) {
        let answer = self.next_message().await;
        assert_eq!(answer["id"], id, "got {answer}");
        assert_eq!(answer["result"], result, "got {answer}");
    }
}

impl Fixture {
    /// Ends the turn `prompt` opened and waits until the driver has settled it, over however many
    /// streams its cancelled calls spread it.
    async fn finish(&mut self, prompt: &Value, stop_reason: &str) {
        self.agent.respond(prompt, stop_reason).await;
        while self.state.is_in_turn() {
            futures_lite::future::yield_now().await;
        }
    }
}

fn was_cancelled(host: &RecordingHost) -> bool {
    host.events().iter().any(|event| {
        matches!(
            event,
            HostEvent::Cancelled { .. } | HostEvent::MarkedCancelled { .. }
        )
    })
}

#[test]
fn questions_are_asked_one_at_a_time_and_the_agent_goes_on_with_the_answers() {
    let (driver, mut mapper, mut fixture) = start_asking();
    let script = async {
        let prompt = fixture.agent.next_prompt().await;
        fixture.agent.send_chunk("before").await;
        fixture.agent.request_command("p1", "rm a").await;
        let first = fixture.host.take_asker(1).await;
        fixture.agent.request_command("p2", "rm b").await;
        fixture.agent.send_chunk("after").await;
        fixture.agent.read_barrier().await;
        assert_eq!(fixture.host.asked(), ["rm a"]);
        let stream = fixture.host.streams()[0].clone();
        assert_eq!(
            fixture.host.texts_on(&stream),
            ["before"],
            "nothing is added below an open question"
        );

        first.answer.send(ExternalAnswer::Chosen(choice())).unwrap();
        fixture.agent.expect_answer("p1", "approved").await;
        let second = fixture.host.take_asker(2).await;
        assert_eq!(fixture.host.asked(), ["rm a", "rm b"]);
        second.answer.send(ExternalAnswer::Refused).unwrap();
        fixture.agent.expect_answer("p2", "refused").await;
        fixture.finish(&prompt, "end_turn").await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));
    assert_eq!(host.texts_on(&host.streams()[0]), ["before", "after"]);
    assert!(!was_cancelled(&host), "{:?}", host.events());
}

#[test]
fn a_question_the_agent_withdraws_is_taken_back() {
    let (driver, mut mapper, mut fixture) = start_asking();
    let script = async {
        let prompt = fixture.agent.next_prompt().await;
        fixture.agent.request_command("p1", "rm a").await;
        let asker = fixture.host.take_asker(1).await;
        fixture
            .agent
            .send(json!({
                "jsonrpc": "2.0",
                "method": "$/cancel_request",
                "params": { "requestId": "p1" },
            }))
            .await;
        let answer = fixture.agent.next_message().await;
        assert_eq!(answer["id"], "p1");
        assert_eq!(answer["error"]["code"], -32800);
        assert!(asker.withdrawn.await.is_err());
        fixture.finish(&prompt, "end_turn").await;
        fixture.unbind()
    };
    block_on(join(script, driver.run(&mut mapper)));
}

#[test]
fn a_question_ends_with_the_turn_that_asked_it() {
    let (driver, mut mapper, mut fixture) = start_asking();
    let script = async {
        let prompt = fixture.agent.next_prompt().await;
        fixture.agent.request_command("p1", "rm a").await;
        let asker = fixture.host.take_asker(1).await;
        fixture.finish(&prompt, "end_turn").await;
        fixture.agent.expect_answer("p1", "cancelled").await;
        assert!(asker.withdrawn.await.is_err());
        fixture.unbind()
    };
    block_on(join(script, driver.run(&mut mapper)));
}

#[test]
fn stopping_the_turn_takes_the_open_and_the_waiting_question_back() {
    let (driver, mut mapper, mut fixture) = start_asking();
    let script = async {
        let prompt = fixture.agent.next_prompt().await;
        fixture.agent.request_command("p1", "rm a").await;
        let asker = fixture.host.take_asker(1).await;
        fixture.agent.request_command("p2", "rm b").await;
        fixture.agent.read_barrier().await;
        fixture.send_interrupt().await;
        assert!(asker.withdrawn.await.is_err());

        let mut messages = Vec::new();
        for _ in 0..3 {
            messages.push(fixture.agent.next_message().await);
        }
        assert!(
            messages
                .iter()
                .any(|message| message["method"] == "session/cancel"),
            "{messages:?}"
        );
        for id in ["p1", "p2"] {
            let answer = messages.iter().find(|message| message["id"] == id).unwrap();
            assert!(answer.to_string().contains("cancelled"), "{answer}");
        }
        // The agent may still ask before it notices.
        fixture.agent.request_command("p3", "rm c").await;
        fixture.agent.expect_answer("p3", "cancelled").await;
        assert_eq!(fixture.host.asked(), ["rm a"]);
        fixture.finish(&prompt, "cancelled").await;
        fixture.unbind()
    };
    block_on(join(script, driver.run(&mut mapper)));
}

#[test]
fn a_message_sent_instead_of_an_answer_refuses_and_joins_the_turn() {
    let (mut driver, mut mapper, mut fixture) = start_asking();
    driver.steering_supported = true;
    let script = async {
        let prompt = fixture.agent.next_prompt().await;
        fixture.agent.request_command("p1", "rm a").await;
        let asker = fixture.host.take_asker(1).await;
        fixture.send_follow_up("use trash instead").await;
        fixture.agent.expect_answer("p1", "refused").await;
        let steer = fixture.agent.next_steer().await;
        assert_eq!(prompt_text(&steer), "use trash instead");
        assert!(asker.withdrawn.await.is_err());
        fixture.agent.answer_steer(&steer, "injected").await;
        fixture.agent.read_barrier().await;
        fixture.finish(&prompt, "end_turn").await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));
    assert!(!was_cancelled(&host), "{:?}", host.events());
}

#[test]
fn a_question_goes_when_another_agent_takes_the_conversation_over() {
    let (driver, mut mapper, mut fixture) = start_asking();
    let script = async {
        let prompt = fixture.agent.next_prompt().await;
        fixture.agent.request_command("p1", "rm a").await;
        let asker = fixture.host.take_asker(1).await;
        fixture.follow_ups.close();
        fixture.agent.expect_answer("p1", "cancelled").await;
        assert!(asker.withdrawn.await.is_err());
        fixture.finish(&prompt, "end_turn").await;
        fixture.unbind()
    };
    block_on(join(script, driver.run(&mut mapper)));
}

#[test]
fn a_question_goes_when_the_agents_process_ends() {
    let (driver, mut mapper, mut fixture) = start_asking();
    let script = async {
        fixture.agent.next_prompt().await;
        fixture.agent.request_command("p1", "rm a").await;
        let asker = fixture.host.take_asker(1).await;
        let Fixture {
            agent,
            follow_ups: _follow_ups,
            cancels: _cancels,
            ..
        } = fixture;
        let FakeAgent {
            to_client,
            from_client: _from_client,
            _executor,
        } = agent;
        drop(to_client);
        assert!(asker.withdrawn.await.is_err());
    };
    block_on(join(script, driver.run(&mut mapper)));
}

#[test]
fn a_command_requested_between_turns_is_asked_in_a_turn_of_its_own() {
    let (driver, mut mapper, mut fixture) = start_asking();
    let script = async {
        let prompt = fixture.agent.next_prompt().await;
        fixture.finish(&prompt, "end_turn").await;
        let streams = fixture.host.streams().len();
        fixture.agent.request_command("p1", "rm a").await;
        let first = fixture.host.take_asker(1).await;
        assert!(fixture.state.is_in_turn());
        assert_eq!(fixture.host.streams().len(), streams + 1);
        fixture.agent.request_command("p2", "rm b").await;
        first.answer.send(ExternalAnswer::Chosen(choice())).unwrap();
        fixture.agent.expect_answer("p1", "approved").await;
        let second = fixture.host.take_asker(2).await;
        second.answer.send(ExternalAnswer::Refused).unwrap();
        fixture.agent.expect_answer("p2", "refused").await;

        // The turn stays open for what the approved call does.
        fixture.agent.read_barrier().await;
        assert!(fixture.state.is_in_turn());
        fixture.agent.send_chunk("working").await;
        fixture.agent.complete_call("call-p1").await;
        while fixture.state.is_in_turn() {
            futures_lite::future::yield_now().await;
        }
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));
    assert_eq!(host.asked(), ["rm a", "rm b"]);
    assert!(!was_cancelled(&host), "{:?}", host.events());
    let texts: Vec<_> = host
        .streams()
        .iter()
        .flat_map(|stream| host.texts_on(stream))
        .collect();
    assert_eq!(texts, ["working"]);
}

#[test]
fn a_message_sent_instead_of_a_late_answer_refuses_and_starts_the_next_turn() {
    let (driver, mut mapper, mut fixture) = start_asking();
    let script = async {
        let prompt = fixture.agent.next_prompt().await;
        fixture.finish(&prompt, "end_turn").await;
        fixture.agent.request_command("p1", "rm a").await;
        let asker = fixture.host.take_asker(1).await;
        fixture.send_follow_up("use trash instead").await;
        fixture.agent.expect_answer("p1", "refused").await;
        let prompt = fixture.agent.next_prompt().await;
        assert!(prompt_text(&prompt).ends_with("use trash instead"));
        assert!(asker.withdrawn.await.is_err());
        fixture.finish(&prompt, "end_turn").await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));
    assert!(!was_cancelled(&host), "{:?}", host.events());
}

#[test]
fn stopping_a_late_question_takes_it_back_without_cancelling_a_prompt() {
    let (driver, mut mapper, mut fixture) = start_asking();
    let script = async {
        let prompt = fixture.agent.next_prompt().await;
        fixture.finish(&prompt, "end_turn").await;
        fixture.agent.request_command("p1", "rm a").await;
        let asker = fixture.host.take_asker(1).await;
        fixture.send_interrupt().await;
        // `session/cancel` would come first or right after.
        fixture.agent.expect_answer("p1", "cancelled").await;
        assert!(asker.withdrawn.await.is_err());
        while fixture.state.is_in_turn() {
            futures_lite::future::yield_now().await;
        }
        fixture.send_follow_up("go on").await;
        let prompt = fixture.agent.next_prompt().await;
        fixture.finish(&prompt, "end_turn").await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));
    assert!(was_cancelled(&host));
}

/// How a question is settled just before the user's next message goes to the agent.
#[derive(Clone, Copy, Debug)]
enum SettledBy {
    /// The message is sent instead of an answer to a question asked between turns.
    Message,
    /// The same during a turn the message joins.
    Steer,
    /// A question asked between turns is stopped.
    Interrupt,
    /// The turn ends with the question open.
    EndOfTurn,
}

#[test]
fn a_message_waits_until_the_answers_decided_before_it_are_written() {
    for settled_by in [
        SettledBy::Message,
        SettledBy::Steer,
        SettledBy::Interrupt,
        SettledBy::EndOfTurn,
    ] {
        // Long enough for the message to overtake an answer it does not wait for.
        let (mut driver, mut mapper, mut fixture) =
            start_answering_after(Duration::from_millis(50));
        driver.steering_supported = matches!(settled_by, SettledBy::Steer);
        let script = async {
            let mut prompt = fixture.agent.next_prompt().await;
            if matches!(settled_by, SettledBy::Message | SettledBy::Interrupt) {
                fixture.finish(&prompt, "end_turn").await;
            }
            fixture.agent.request_command("p1", "rm a").await;
            let _asker = fixture.host.take_asker(1).await;
            match settled_by {
                SettledBy::Message | SettledBy::Steer => {}
                SettledBy::Interrupt => {
                    fixture.send_interrupt().await;
                    while fixture.state.is_in_turn() {
                        futures_lite::future::yield_now().await;
                    }
                }
                SettledBy::EndOfTurn => fixture.finish(&prompt, "end_turn").await,
            }
            fixture.send_follow_up("next").await;

            let answer = fixture.agent.next_message().await;
            assert_eq!(answer["id"], "p1", "{settled_by:?}: got {answer}");
            if matches!(settled_by, SettledBy::Steer) {
                let steer = fixture.agent.next_steer().await;
                fixture.agent.answer_steer(&steer, "injected").await;
                fixture.agent.read_barrier().await;
            } else {
                prompt = fixture.agent.next_prompt().await;
            }
            fixture.finish(&prompt, "end_turn").await;
            fixture.unbind()
        };
        block_on(join(script, driver.run(&mut mapper)));
    }
}

#[test]
fn a_late_question_the_agent_withdraws_closes_its_turn() {
    let (driver, mut mapper, mut fixture) = start_asking();
    let script = async {
        let prompt = fixture.agent.next_prompt().await;
        fixture.finish(&prompt, "end_turn").await;
        fixture.agent.request_command("p1", "rm a").await;
        let asker = fixture.host.take_asker(1).await;
        fixture
            .agent
            .send(json!({
                "jsonrpc": "2.0",
                "method": "$/cancel_request",
                "params": { "requestId": "p1" },
            }))
            .await;
        assert_eq!(fixture.agent.next_message().await["id"], "p1");
        assert!(asker.withdrawn.await.is_err());
        while fixture.state.is_in_turn() {
            futures_lite::future::yield_now().await;
        }
        fixture.unbind()
    };
    block_on(join(script, driver.run(&mut mapper)));
}

#[test]
fn a_diff_that_follows_the_result_changes_the_call_already_shown() {
    let (driver, mut mapper, mut fixture) = start_asking();
    let script = async {
        let prompt = fixture.agent.next_prompt().await;
        for (update, status, old_text) in [
            ("tool_call", "completed", "a"),
            ("tool_call_update", "completed", "context a"),
        ] {
            fixture
                .agent
                .send(json!({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": { "sessionId": SESSION, "update": {
                        "sessionUpdate": update,
                        "toolCallId": "edit",
                        "kind": "edit",
                        "status": status,
                        "content": [{
                            "type": "diff",
                            "path": "/a.rs",
                            "oldText": old_text,
                            "newText": "b",
                        }],
                    } },
                }))
                .await;
        }
        fixture.finish(&prompt, "end_turn").await;
        fixture.unbind()
    };
    let ((host, _), ()) = block_on(join(script, driver.run(&mut mapper)));
    let amended: Vec<_> = host
        .events()
        .into_iter()
        .filter_map(|event| match event {
            HostEvent::Amended { message } => Some(format!("{message:?}")),
            _ => None,
        })
        .collect();
    assert_eq!(amended.len(), 1);
    assert!(amended[0].contains("context a"), "{amended:?}");
}

#[test]
fn a_question_says_who_asks_and_what_the_call_announced_before_would_do() {
    let (mut driver, mut mapper, mut fixture) = start_asking();
    driver.harness = Harness::Codex;
    let script = async {
        let prompt = fixture.agent.next_prompt().await;
        fixture
            .agent
            .send(json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": SESSION,
                    "update": {
                        "sessionUpdate": "tool_call",
                        "toolCallId": "edit",
                        "title": "Editing files",
                        "kind": "edit",
                        "status": "pending",
                        "content": [{
                            "type": "diff",
                            "path": "/repo/a.rs",
                            "oldText": "a\n",
                            "newText": "b\n",
                        }],
                    },
                },
            }))
            .await;
        // Codex names the call and its files alone.
        fixture
            .agent
            .send(json!({
                "jsonrpc": "2.0",
                "id": "p1",
                "method": "session/request_permission",
                "params": {
                    "sessionId": SESSION,
                    "toolCall": {
                        "toolCallId": "edit",
                        "locations": [{ "path": "/repo/a.rs" }],
                    },
                    "options": [],
                },
            }))
            .await;
        let asker = fixture.host.take_asker(1).await;
        let request = fixture
            .host
            .events()
            .into_iter()
            .find_map(|event| match event {
                HostEvent::Asked { request, .. } => Some(request),
                _ => None,
            })
            .unwrap();
        assert_eq!(request.agent, Harness::Codex);
        assert_eq!(request.title, "Editing files");
        assert_eq!(request.options, [choice()]);
        assert_eq!(
            request.subject,
            ExternalSubject::Files(vec![ExternalFileChange {
                path: "/repo/a.rs".to_owned(),
                texts: Some((Some("a\n".to_owned()), "b\n".to_owned())),
            }])
        );
        asker.answer.send(ExternalAnswer::Chosen(choice())).unwrap();
        fixture.agent.expect_answer("p1", "approved").await;
        fixture.finish(&prompt, "end_turn").await;
        fixture.unbind()
    };
    block_on(join(script, driver.run(&mut mapper)));
}

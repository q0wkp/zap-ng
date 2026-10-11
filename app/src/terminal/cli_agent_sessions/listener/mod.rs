// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use warpui::{EntityId, ModelContext, ModelHandle, SingletonEntity};

use super::{CLIAgentEvent, CLIAgentSessionsModel};
use crate::features::FeatureFlag;
use crate::terminal::CLIAgent;
use crate::terminal::cli_agent_sessions::event::{
    CLIAgentEventPayload, CLIAgentEventSource, CLIAgentEventType, parse_event,
};
use crate::terminal::model_events::{ModelEvent, ModelEventDispatcher};

/// Per-agent handler that filters and transforms parsed CLI agent events.
/// Each CLI agent can have a different implementation depending on which events
/// it cares about.
trait CLIAgentSessionHandler {
    /// Attempt to parse a raw `PluggableNotification` into a typed event.
    /// The default implementation delegates to the structured JSON parser
    /// (`parse_event`); agents with non-JSON notification formats (e.g. Codex
    /// OSC 9 plain text) should override this.
    ///
    /// `plugin_already_active` is true when the session has already received a
    /// structured OSC 777 notification; Codex uses it to drop OSC 9 fallback
    /// once the rich plugin is active. Other handlers ignore it.
    fn try_parse(
        &mut self,
        title: Option<&str>,
        body: &str,
        plugin_already_active: bool,
    ) -> Option<CLIAgentEvent> {
        let _ = plugin_already_active;
        parse_event(title, body)
    }

    /// Decide whether a parsed event should be forwarded to the sessions model.
    /// Returns the event (possibly transformed) if it should be processed.
    fn handle_event(&mut self, event: CLIAgentEvent) -> Option<CLIAgentEvent>;
}

/// Returns `true` if the given CLI agent has a supported session handler.
pub fn is_agent_supported(agent: &CLIAgent) -> bool {
    matches!(
        agent,
        CLIAgent::Claude
            | CLIAgent::OpenCode
            | CLIAgent::Codex
            | CLIAgent::Gemini
            | CLIAgent::Auggie
            | CLIAgent::Droid
            | CLIAgent::Pi
            | CLIAgent::DeepSeek
            | CLIAgent::Antigravity
            | CLIAgent::Grok
            | CLIAgent::Muse
    )
}

/// Creates the appropriate handler for the given CLI agent.
fn create_handler(agent: &CLIAgent) -> Option<Box<dyn CLIAgentSessionHandler>> {
    match agent {
        // Auggie and Pi are supported via community-maintained plugins
        // (https://github.com/augmentmoogi/auggie-warp,
        // https://github.com/badlogic/pi-mono), which emit the same
        // structured OSC 777 events as the first-party Claude/OpenCode/Gemini
        // plugins. Droid can be supported by user-configured hooks or future
        // integrations that emit the same structured OSC 777 events. We don't
        // ship install flows for these agents here — we just listen.
        CLIAgent::Claude
        | CLIAgent::OpenCode
        | CLIAgent::Gemini
        | CLIAgent::Auggie
        | CLIAgent::Droid
        | CLIAgent::Pi
        | CLIAgent::Muse
        | CLIAgent::Antigravity => Some(Box::new(DefaultSessionListener)),
        CLIAgent::Codex | CLIAgent::Grok => {
            Some(Box::new(Osc9FallbackSessionHandler { agent: *agent }))
        }
        CLIAgent::DeepSeek => Some(Box::new(DeepSeekSessionHandler)),
        CLIAgent::Hermes
        | CLIAgent::Kiro
        | CLIAgent::Amp
        | CLIAgent::Copilot
        | CLIAgent::CursorCli
        | CLIAgent::Goose
        | CLIAgent::Omp
        | CLIAgent::Vibe
        | CLIAgent::Unknown => None,
    }
}

/// Default handler shared by agents whose events need no special filtering
/// beyond skipping the initial `SessionStart`.
struct DefaultSessionListener;

impl CLIAgentSessionHandler for DefaultSessionListener {
    fn handle_event(&mut self, event: CLIAgentEvent) -> Option<CLIAgentEvent> {
        // Skip session_start events (handled during listener construction)
        if event.event == CLIAgentEventType::SessionStart {
            return None;
        }

        Some(event)
    }
}

struct Osc9FallbackSessionHandler {
    agent: CLIAgent,
}

impl Osc9FallbackSessionHandler {
    fn parse_osc9_text(agent: CLIAgent, body: &str) -> Option<CLIAgentEvent> {
        let body = body.trim();
        if body.is_empty() {
            return None;
        }

        Some(CLIAgentEvent {
            v: 1,
            agent,
            event: CLIAgentEventType::Stop,
            session_id: None,
            cwd: None,
            project: None,
            payload: CLIAgentEventPayload {
                query: Some(body.to_owned()),
                ..Default::default()
            },
            source: CLIAgentEventSource::CodexOsc9Fallback,
        })
    }
}

impl CLIAgentSessionHandler for Osc9FallbackSessionHandler {
    fn try_parse(
        &mut self,
        title: Option<&str>,
        body: &str,
        plugin_already_active: bool,
    ) -> Option<CLIAgentEvent> {
        if let Some(event) = parse_event(title, body) {
            if event.agent != self.agent {
                return None;
            }
            if self.agent == CLIAgent::Codex && !FeatureFlag::CodexPlugin.is_enabled() {
                return None;
            }
            return Some(event);
        }
        // OSC 9 notifications have no title. Skip OSC 9 once the rich plugin is
        // active, otherwise we'd process both OSC 777 and OSC 9 notifications.
        if title.is_some() || plugin_already_active {
            return None;
        }
        Self::parse_osc9_text(self.agent, body)
    }

    fn handle_event(&mut self, event: CLIAgentEvent) -> Option<CLIAgentEvent> {
        Some(event)
    }
}

/// DeepSeek-TUI handler: listens for structured OSC 777 events and legacy
/// OSC 9 plain-text notifications.
/// DeepSeek-TUI emits `\x1b]9;deepseek: turn complete\x07` (optionally with
/// elapsed time and cost) when a turn finishes. Those legacy notifications are
/// treated as `Stop` events. Rich status is only available when DeepSeek hooks
/// emit structured OSC 777 events with a session id.
struct DeepSeekSessionHandler;

impl DeepSeekSessionHandler {
    fn notification_title_from_body(body: &str) -> Option<String> {
        let title = body
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .filter(|line| !line.starts_with("deepseek: turn complete"))
            .collect::<Vec<_>>()
            .join("\n");

        if title.is_empty() { None } else { Some(title) }
    }
}

impl CLIAgentSessionHandler for DeepSeekSessionHandler {
    /// DeepSeek-TUI uses OSC 9 with no title (same channel as Codex).
    fn try_parse(
        &mut self,
        title: Option<&str>,
        body: &str,
        plugin_already_active: bool,
    ) -> Option<CLIAgentEvent> {
        // Future-proof: try structured JSON first in case a plugin is added later.
        if let Some(parsed) = parse_event(title, body) {
            return Some(parsed);
        }
        // OSC 9 notifications have no title. Skip them once a rich plugin is
        // active, otherwise we would process both notifications.
        if title.is_some() || plugin_already_active {
            return None;
        }
        let body = body.trim();
        if body.is_empty() {
            return None;
        }
        Some(CLIAgentEvent {
            source: CLIAgentEventSource::NativeOsc9Fallback,
            v: 1,
            agent: CLIAgent::DeepSeek,
            event: CLIAgentEventType::Stop,
            session_id: None,
            cwd: None,
            project: None,
            payload: CLIAgentEventPayload {
                query: Self::notification_title_from_body(body),
                response: Some(body.to_owned()),
                ..Default::default()
            },
        })
    }

    fn handle_event(&mut self, event: CLIAgentEvent) -> Option<CLIAgentEvent> {
        Some(event)
    }
}

/// Per-agent listener that subscribes to PTY events and forwards them to the
/// sessions model. Stored on [`super::CLIAgentSession`] so its lifetime is
/// tied to the session; dropping the handle cleans up the subscription.
pub struct CLIAgentSessionListener {
    terminal_view_id: EntityId,
    inner: Box<dyn CLIAgentSessionHandler>,
}

impl warpui::Entity for CLIAgentSessionListener {
    type Event = ();
}

impl CLIAgentSessionListener {
    pub fn new(
        terminal_view_id: EntityId,
        agent: CLIAgent,
        model_event_dispatcher: &ModelHandle<ModelEventDispatcher>,
        ctx: &mut ModelContext<Self>,
    ) -> Self {
        let handler =
            create_handler(&agent).expect("is_agent_supported must be checked before calling new");

        // Subscribe to subsequent OSC events from this terminal's PTY.
        // Parsing is delegated to the handler's `try_parse`; the handler's
        // `handle_event` then filters/transforms the result.
        ctx.subscribe_to_model(model_event_dispatcher, move |me, _, event, ctx| {
            if let ModelEvent::PluggableNotification { title, body } = event {
                let view_id = me.terminal_view_id;
                let plugin_already_active = CLIAgentSessionsModel::as_ref(ctx)
                    .session(view_id)
                    .is_some_and(|session| session.received_rich_notification);
                let Some(parsed) =
                    me.inner
                        .try_parse(title.as_deref(), body, plugin_already_active)
                else {
                    return;
                };
                if let Some(event) = me.inner.handle_event(parsed) {
                    CLIAgentSessionsModel::handle(ctx).update(ctx, |sessions_model, ctx| {
                        sessions_model.update_from_event(view_id, &event, ctx);
                    });
                }
            }
        });

        Self {
            terminal_view_id,
            inner: handler,
        }
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;

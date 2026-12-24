// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The toolbar at the top of a terminal that runs an SSH session, a profile's or an `ssh`
//! the user typed, as Tabby shows it on an SSH tab: whether the session is open, where it
//! leads, and SFTP and Ports, the last with the list of forwarded ports and the form that
//! adds one, and zmx, with the host's zmx sessions; Reconnect and Disconnect stand in the
//! menu of its last button, where a slip of the pointer does not reach them. A setting keeps
//! it in view, in a row of its own above the terminal so that it covers none of its lines; with
//! the setting off it lies over the top of the terminal and comes forward while the pointer
//! is on the tab bar or on the toolbar ([`super::toolbar_reveal`]). It shows what became
//! of a profile's session that ended, with the offer to connect again at the next key, or the
//! wait before it connects again by itself after the connection was lost.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use ::remote_server::manager::{RemoteServerManager, RemoteServerManagerEvent};
use pathfinder_geometry::vector::vec2f;
use settings::Setting as _;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::color::internal_colors;
use warp_errors::report_if_error;
use warp_terminal::model::escape_sequences::C0;
use warpui::r#async::Timer;
use warpui::color::ColorU;
use warpui::elements::{
    Border, ChildAnchor, ChildView, ClippedScrollStateHandle, ClippedScrollable, ConstrainedBox,
    Container, CornerRadius, CrossAxisAlignment, Dismiss, DispatchEventResult, Element, Empty,
    EventHandler, Fill as ElementFill, Flex, Hoverable, MainAxisAlignment, MainAxisSize,
    MouseStateHandle, OffsetPositioning, ParentAnchor, ParentElement, ParentOffsetBounds, Radius,
    SavePosition, ScrollbarWidth, Shrinkable, Stack, Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::modals::{AlertDialogWithCallbacks, AppModalCallback, ModalButton};
use warpui::platform::Cursor;
use warpui::text_layout::ClipConfig;
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::UiComponent;
use warpui::{
    AppContext, Entity, EntityId, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle,
    WindowId,
};
use zap_ng_ssh_manager::profiles::{
    ForwardField, ForwardFields, ForwardType, ForwardedPort, SessionState, zmx_reattach_line,
};

use super::session::{SshSessions, SshSessionsEvent, TrackedSession, socket_file};
use super::toolbar_reveal::{Reveal, RevealHandle, ToolbarReveal};
use super::zmx_sessions::{
    CommandFailure, ZmxHost, ZmxListing, ZmxMenuSessions, ZmxOperation, ZmxRoute, ZmxSessions,
    ZmxSessionsEvent,
};
use super::{widgets, zmx_view};
use crate::editor::{
    EditorView, Event as EditorEvent, SingleLineEditorOptions, TextColors, TextOptions,
};
use crate::menu::{Event as MenuEvent, Menu, MenuItem, MenuItemFields};
use crate::settings::SshSettings;
use crate::terminal::TerminalView;
use crate::terminal::zmx::{self, ClientRequestFailure, SessionInfo};
use crate::ui_components::buttons::icon_button;
use crate::view_components::DismissibleToast;
use crate::workspace::{ToastStack, Workspace, WorkspaceAction, WorkspaceRegistry};

const POPOVER_WIDTH: f32 = 460.;
const MORE_MENU_WIDTH: f32 = 180.;
/// The position the toolbar saves for its last button, which opens its menu.
pub(crate) const MORE_BUTTON_POSITION_ID: &str = "ssh_toolbar_more_button";
const PORT_WIDTH: f32 = 84.;
/// The side of the small buttons of a session's row.
const ROW_BUTTON_SIZE: f32 = 24.;
/// The most the list of zmx sessions takes before it scrolls.
const ZMX_LIST_MAX_HEIGHT: f32 = 360.;
/// How long after its clients were detached the tab looks whether its own zmx client, which
/// is among them, has ended, so that its shell can attach to the session again.
const REATTACH_DELAY: Duration = Duration::from_millis(800);
/// How many times it looks before it gives the shell up as busy.
const REATTACH_LOOKS: usize = 5;
/// How long after zmx was asked to move the tab's client the terminal is given to report
/// the new session. An older zmx answers the request the same whether or not it still has
/// that client, and a zmx whose client does not report leaving leaves a terminal that left its
/// session unseen to be told only by its silence.
const SWITCH_CONFIRM_DELAY: Duration = Duration::from_secs(3);

/// What the terminal's report says of a client that zmx was asked to move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ZmxSwitchOutcome {
    /// Nothing yet: the terminal still reports the session it was in.
    Pending,
    /// The terminal reports another session: the client moved.
    Moved,
    /// The terminal reports that its client left the session without arriving in another.
    Left,
    /// The terminal reported nothing in the time it was given: zmx had no such client.
    Unmoved,
}

/// Reads the terminal's report `reported` for a client that was in the session `from` when
/// zmx was asked to move it; `waited` once the time given for a report is over.
pub(super) fn zmx_switch_outcome(
    from: Option<&str>,
    reported: Option<&str>,
    waited: bool,
) -> ZmxSwitchOutcome {
    if reported != from {
        if reported.is_some() {
            ZmxSwitchOutcome::Moved
        } else {
            ZmxSwitchOutcome::Left
        }
    } else if waited {
        ZmxSwitchOutcome::Unmoved
    } else {
        ZmxSwitchOutcome::Pending
    }
}

/// How a click on a zmx session of the list gets the user into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ZmxSwitchWay {
    /// Not at all: the tab's connection is not open.
    Nothing,
    /// zmx moves the tab's own client, asked over the tab's connection: nothing passes
    /// through the terminal.
    ByClient,
    /// The tab's zmx client detaches at zmx's own key, and the shell that ran it attaches
    /// through ZapNG's input once the client is seen to have ended.
    InTerminal,
    /// The tab's remote shell, waiting at its prompt with nothing typed, attaches through
    /// ZapNG's input.
    AtPrompt,
    /// A new tab connects to the host and attaches; this tab is left as it is.
    NewTab,
}

/// What the choice of a [`ZmxSwitchWay`] depends on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ZmxSwitchState {
    /// The terminal is in a zmx session, by what zmx reports or the toolbar recorded.
    pub in_session: bool,
    /// zmx told the terminal the id of its client, by which zmx can move it.
    pub names_client: bool,
    /// The tab's connection is open and takes commands.
    pub has_route: bool,
    /// zmx's detach key is sure to reach the tab's client, whose end is then seen: it was
    /// started by a command of a shell that has ZapNG's input.
    pub takes_detach_key: bool,
    /// The remote shell has ZapNG's input, runs nothing and has nothing typed.
    pub at_idle_prompt: bool,
    /// The shell an attach would run in is not known to be on the host the sessions are
    /// listed from, as the user they are listed for: it was entered from that host's shell
    /// by another ssh, by sudo or su, or into a container.
    pub on_another_host: bool,
}

/// The way into another zmx session that types nothing into a program: a line is only ever
/// run through ZapNG's input by a shell known to wait for one. Where the tab cannot be moved
/// so, a new tab is opened, since what runs in a terminal without ZapNG's input is not known.
pub(crate) fn zmx_switch_way(state: ZmxSwitchState) -> ZmxSwitchWay {
    if state.on_another_host {
        // An attach run there would look for the session on the wrong host, and zmx on the
        // listed host has no client of this terminal to move.
        if state.has_route {
            ZmxSwitchWay::NewTab
        } else {
            ZmxSwitchWay::Nothing
        }
    } else if state.in_session {
        if state.names_client && state.has_route {
            ZmxSwitchWay::ByClient
        } else if state.takes_detach_key {
            ZmxSwitchWay::InTerminal
        } else if state.has_route {
            ZmxSwitchWay::NewTab
        } else {
            ZmxSwitchWay::Nothing
        }
    } else if !state.has_route {
        ZmxSwitchWay::Nothing
    } else if state.at_idle_prompt {
        ZmxSwitchWay::AtPrompt
    } else {
        ZmxSwitchWay::NewTab
    }
}

/// A field of the form for a new forward.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PortField {
    Host,
    Port,
    TargetAddress,
    TargetPort,
    Description,
}

pub(super) const PORT_FIELDS: [PortField; 5] = [
    PortField::Host,
    PortField::Port,
    PortField::TargetAddress,
    PortField::TargetPort,
    PortField::Description,
];

/// The entries of the More menu that end the connection of the tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EndingAction {
    Reconnect,
    Disconnect,
}

impl EndingAction {
    fn label(self) -> String {
        match self {
            Self::Reconnect => crate::t!("ssh-profiles-session-reconnect"),
            Self::Disconnect => crate::t!("ssh-profiles-session-disconnect"),
        }
    }

    fn question(self) -> String {
        match self {
            Self::Reconnect => crate::t!("ssh-profiles-session-reconnect-question"),
            Self::Disconnect => crate::t!("ssh-profiles-session-disconnect-question"),
        }
    }

    /// Whether the user wants to be asked before it.
    fn setting(self, app: &AppContext) -> bool {
        let settings = SshSettings::as_ref(app);
        match self {
            Self::Reconnect => *settings.confirm_reconnect,
            Self::Disconnect => *settings.confirm_disconnect,
        }
    }

    fn stop_asking(self, app: &mut AppContext) {
        SshSettings::handle(app).update(app, |settings, ctx| {
            report_if_error!(match self {
                Self::Reconnect => settings.confirm_reconnect.set_value(false, ctx),
                Self::Disconnect => settings.confirm_disconnect.set_value(false, ctx),
            });
        });
    }

    /// Does it to the session in the terminal `id` of the window `window_id`, and gives that
    /// terminal the keys.
    fn run(self, window_id: WindowId, id: EntityId, app: &mut AppContext) {
        SshSessions::handle(app).update(app, |sessions, ctx| match self {
            Self::Reconnect => sessions.reconnect(id, ctx),
            Self::Disconnect => sessions.disconnect(id, ctx),
        });
        give_keys_to_terminal(window_id, id, app);
    }
}

/// Gives the keys to the terminal `id` of the window `window_id`: to what runs in it, or to
/// its input at a prompt. The terminal is found by its window, since the session of a typed
/// ssh may be over by now.
fn give_keys_to_terminal(window_id: WindowId, id: EntityId, app: &mut AppContext) {
    if let Some(terminal) = app.view_with_id::<TerminalView>(window_id, id) {
        terminal.update(app, |view, ctx| view.redetermine_global_focus(ctx));
    }
}

/// Whether the user is asked before the connection is ended: while the session's ssh runs,
/// and the user has not said to stop asking.
pub(super) fn asks_before_ending(running: bool, setting: bool) -> bool {
    running && setting
}

/// The question `action` asks about the session at `address`, in the terminal `id` of the
/// window `window_id`. Either answer gives the terminal the keys back: the dialog took them
/// and leaves them nowhere when it closes. The dialog's box turns the question off for good,
/// but only together with the action: a dialog keeps a ticked box for every button but its
/// last ([`warpui::modals::button_keeps_dont_show_again`]), and Cancel is the last, since a
/// user who backs out has not agreed to it unasked from then on.
pub(super) fn ending_question(
    action: EndingAction,
    window_id: WindowId,
    id: EntityId,
    address: String,
) -> AlertDialogWithCallbacks<AppModalCallback> {
    AlertDialogWithCallbacks::for_app(
        action.question(),
        address,
        vec![
            ModalButton::for_app(action.label(), move |app| action.run(window_id, id, app)),
            // The last button is the one Escape presses, and the one that keeps no ticked box.
            ModalButton::for_app(crate::t!("common-cancel"), move |app| {
                give_keys_to_terminal(window_id, id, app)
            }),
        ],
        move |app| action.stop_asking(app),
    )
}

#[derive(Clone, Debug, PartialEq)]
pub enum SshSessionToolbarAction {
    Reconnect,
    Disconnect,
    OpenSftp,
    TogglePorts,
    ClosePorts,
    /// Opens or closes the menu of the toolbar's last button.
    ToggleMore,
    /// The pointer came onto the tab bar or the toolbar, or left both.
    PointerOver(bool),
    /// The toolbar started or stopped to keep in view a tab bar shown only while it is hovered.
    TabBarHoldChanged,
    /// A key was pressed while the session offers to connect again, or waits to.
    KeyPressed,
    /// Ctrl-c was pressed while the session waits to connect again.
    InterruptPressed,
    /// Stop connecting again after the connection was lost.
    StopReconnecting,
    SetForwardKind(ForwardType),
    AddForward,
    RemoveForward(usize),
    ToggleZmx,
    CloseZmx,
    RefreshZmx,
    /// Moves this tab to the zmx session of that name on that host, as each of the following
    /// acts on the session of the host its row was listed for.
    SwitchZmx(ZmxHost, String),
    /// Opens a new tab of the profile attached to the zmx session of that name.
    OpenZmxInNewTab(ZmxHost, String),
    AskKillZmx(ZmxHost, String),
    KillZmx(ZmxHost, String),
    CancelKillZmx,
    /// Detaches the clients of the zmx session of that name but this tab's.
    DetachZmx(ZmxHost, String),
    /// Creates the session named in the field on that host and moves this tab to it.
    CreateZmx(ZmxHost),
}

use SshSessionToolbarAction as Action;

pub struct SshSessionToolbar {
    /// The terminal the toolbar belongs to.
    terminal_id: EntityId,
    window_id: WindowId,
    /// Whether the pointer brought the toolbar forward, while no setting keeps it in view.
    reveal: Reveal,
    reveal_handle: RevealHandle,
    /// The menu of the toolbar's last button.
    more_menu: ViewHandle<Menu<SshSessionToolbarAction>>,
    more_open: bool,
    ports_open: bool,
    /// The forward being typed. It stays while the tab lives, also with the list closed.
    forward: ForwardFields,
    /// Whether adding was tried with the form as it is, so that its errors show.
    forward_tried: bool,
    editors: HashMap<PortField, ViewHandle<EditorView>>,
    /// Whether the session took the terminal's keys (offering to reconnect, or waiting
    /// to) when it was last looked at.
    took_keys: bool,
    zmx_open: bool,
    /// The session whose end is being confirmed.
    zmx_kill_asked: Option<(ZmxHost, String)>,
    /// The name of a new zmx session.
    zmx_name_editor: ViewHandle<EditorView>,
    zmx_name: String,
    /// Whether creating was tried with a name that cannot be one, so that it is said.
    zmx_name_tried: bool,
    /// The zmx session the tab was in when the session was last looked at, so that the list
    /// is read again when the tab moves to another.
    seen_zmx_session: Option<String>,
    /// The host whose sessions were listed when the terminal was last looked at.
    seen_zmx_host: Option<ZmxHost>,
    /// The zmx session this tab's client is being moved to by its id, so that the tab falls
    /// back to detaching and attaching when zmx could not move it.
    zmx_switching: Option<(ZmxHost, String)>,
    /// The host the switch is on, the session the terminal reported there and the one zmx was asked to move its client to,
    /// while the terminal's report of the move is awaited.
    zmx_confirming: Option<(ZmxHost, Option<String>, String)>,
    /// The zmx session this tab's client is being detached from by its id, so that this tab
    /// says when zmx could not.
    zmx_detaching: Option<(ZmxHost, String)>,
    zmx_scroll: ClippedScrollStateHandle,
    /// Created on first use from `render`, kept so that a hover outlives its frame.
    mouse_states: RefCell<HashMap<String, MouseStateHandle>>,
}

/// What the toolbar tells the terminal it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SshSessionToolbarEvent {
    /// The toolbar moved between its own row and lying over the terminal.
    PlacementChanged,
    /// The zmx sessions the toolbar lists, for the terminal's own menu; none where it is not
    /// known which host the terminal's zmx client is on.
    ZmxSessionsListed(ZmxMenuSessions),
}

impl Entity for SshSessionToolbar {
    type Event = SshSessionToolbarEvent;
}

pub(super) fn field_text(fields: &ForwardFields, field: PortField) -> &str {
    match field {
        PortField::Host => &fields.host,
        PortField::Port => &fields.port,
        PortField::TargetAddress => &fields.target_address,
        PortField::TargetPort => &fields.target_port,
        PortField::Description => &fields.description,
    }
}

pub(super) fn set_field_text(fields: &mut ForwardFields, field: PortField, text: String) {
    match field {
        PortField::Host => fields.host = text,
        PortField::Port => fields.port = text,
        PortField::TargetAddress => fields.target_address = text,
        PortField::TargetPort => fields.target_port = text,
        PortField::Description => fields.description = text,
    }
}

pub(super) fn kind_label(kind: ForwardType) -> String {
    match kind {
        ForwardType::Local => crate::t!("ssh-profiles-session-forward-local"),
        ForwardType::Remote => crate::t!("ssh-profiles-session-forward-remote"),
        ForwardType::Dynamic => crate::t!("ssh-profiles-session-forward-dynamic"),
    }
}

/// Where a forward listens and where it leads, without its type: `host:port → host:port`,
/// and for a dynamic one what stands in for the target.
pub(super) fn forward_route(forward: &ForwardedPort) -> String {
    let target = match forward.kind {
        ForwardType::Dynamic => crate::t!("ssh-profiles-session-forward-socks-proxy"),
        _ => format!("{}:{}", forward.target_address, forward.target_port),
    };
    format!("{}:{} \u{2192} {target}", forward.host, forward.port)
}

/// One line of what the toolbar says about its session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    /// Said as a failure, in red under a cross, where the others stand under the SSH badge.
    pub is_error: bool,
}

/// Whether the session takes the terminal's keys: while it offers to connect again at the
/// next key, or waits for its next attempt.
fn takes_keys(session: &TrackedSession) -> bool {
    session.offers_reconnect() || session.waits_for_retry()
}

/// What the toolbar says about `session` under its buttons: that it is connecting, or how
/// it ended and that a key connects again, or that it connects again by itself.
pub fn notices(session: &TrackedSession) -> Vec<Notice> {
    let connection = session.connection();
    let plain = |text: String| Notice {
        text,
        is_error: false,
    };
    let mut lines = Vec::new();
    if let Some(attempt) = session.retry() {
        let attempt = attempt.to_string();
        if session.is_running() {
            lines.push(plain(crate::t!(
                "ssh-profiles-session-reconnecting",
                name = connection.name.clone(),
                attempt = attempt
            )));
            lines.push(plain(crate::t!("ssh-profiles-session-retry-interrupt")));
        } else {
            // Rounded up, so that the wait is never shown as over before it is.
            let seconds = session
                .retry_in()
                .map_or(0, |wait| wait.as_millis().div_ceil(1000));
            lines.push(plain(crate::t!(
                "ssh-profiles-session-lost",
                host = connection.host.clone(),
                seconds = seconds.to_string(),
                attempt = attempt
            )));
            lines.push(plain(crate::t!("ssh-profiles-session-retry-keys")));
        }
        return lines;
    }
    if session.is_running() && session.state() == SessionState::Connecting {
        lines.push(plain(crate::t!(
            "ssh-profiles-session-connecting",
            name = connection.name.clone()
        )));
    }
    if let Some(end) = session.end() {
        if end.rejected {
            lines.push(Notice {
                text: crate::t!("ssh-profiles-session-rejected"),
                is_error: true,
            });
        }
        if end.was_open {
            lines.push(plain(crate::t!(
                "ssh-profiles-session-closed",
                host = connection.host.clone()
            )));
        }
    }
    if session.offers_reconnect() {
        lines.push(plain(crate::t!("ssh-profiles-session-press-any-key")));
    }
    lines
}

pub(super) fn text_options(appearance: &Appearance) -> TextOptions {
    let theme = appearance.theme();
    TextOptions {
        font_size_override: Some(appearance.ui_font_size()),
        font_family_override: Some(appearance.ui_font_family()),
        text_colors_override: Some(TextColors {
            default_color: theme.active_ui_text_color(),
            disabled_color: theme.disabled_ui_text_color(),
            hint_color: theme.disabled_ui_text_color(),
        }),
        ..Default::default()
    }
}

fn main_color(appearance: &Appearance) -> ColorU {
    let theme = appearance.theme();
    theme.main_text_color(theme.surface_2()).into()
}

fn sub_color(appearance: &Appearance) -> ColorU {
    let theme = appearance.theme();
    theme.sub_text_color(theme.surface_2()).into()
}

fn inline(appearance: &Appearance, text: String, color: ColorU) -> Box<dyn Element> {
    Text::new_inline(text, appearance.ui_font_family(), appearance.ui_font_size())
        .with_color(color)
        .finish()
}

fn bold(appearance: &Appearance, text: String) -> Box<dyn Element> {
    Text::new_inline(text, appearance.ui_font_family(), appearance.ui_font_size())
        .with_color(main_color(appearance))
        .with_style(Properties::default().weight(Weight::Bold))
        .finish()
}

fn icon_element(icon: Icon, color: ColorU, size: f32) -> Box<dyn Element> {
    widgets::icon(icon, color.into(), size)
}

/// A badge as the lists of profiles have it, its label in `color`.
fn badge(appearance: &Appearance, text: String, color: ColorU) -> Box<dyn Element> {
    widgets::badge_box(
        Text::new_inline(
            text,
            appearance.ui_font_family(),
            appearance.ui_font_overline(),
        )
        .with_color(color)
        .finish(),
        appearance.theme(),
    )
}

impl SshSessionToolbar {
    pub fn new(terminal_id: EntityId, ctx: &mut ViewContext<Self>) -> Self {
        ctx.subscribe_to_model(
            &SshSessions::handle(ctx),
            move |me, _, event, ctx| match event {
                SshSessionsEvent::Changed(id) if *id == me.terminal_id => {
                    me.on_session_changed(ctx);
                    me.let_go_of_tab_bar_when_not_drawn(ctx);
                }
                SshSessionsEvent::ZmxSwitchAsked(id, choice) if *id == me.terminal_id => {
                    let host = match choice.further_login {
                        Some(login) => Some(ZmxHost::Further(login)),
                        None => me.own_zmx_host(ctx),
                    };
                    if let Some(host) = host {
                        me.switch_zmx(&host, &choice.session, ctx);
                    }
                }
                SshSessionsEvent::ZmxDetachAsked(id) if *id == me.terminal_id => {
                    me.detach_own_client(ctx);
                }
                SshSessionsEvent::ZmxSessionsAsked(id, connect) if *id == me.terminal_id => {
                    me.list_zmx_for_terminal(*connect, ctx);
                }
                SshSessionsEvent::ShellMayHaveChanged(id) if *id == me.terminal_id => {
                    me.look_at_zmx_host(ctx);
                }
                SshSessionsEvent::Changed(_)
                | SshSessionsEvent::ShellMayHaveChanged(_)
                | SshSessionsEvent::ZmxSwitchAsked(..)
                | SshSessionsEvent::ZmxDetachAsked(_)
                | SshSessionsEvent::ZmxSessionsAsked(..) => {}
            },
        );
        let forward = ForwardFields::default();
        let editors = PORT_FIELDS
            .into_iter()
            .map(|field| {
                let editor = ctx.add_typed_action_view(|ctx| {
                    let options = SingleLineEditorOptions {
                        clear_selections_on_blur: true,
                        text: text_options(Appearance::as_ref(ctx)),
                        ..Default::default()
                    };
                    let mut editor = EditorView::single_line(options, ctx);
                    if field == PortField::Description {
                        editor.set_placeholder_text(
                            crate::t!("ssh-profiles-session-forward-description"),
                            ctx,
                        );
                    }
                    editor.set_buffer_text(field_text(&forward, field), ctx);
                    editor
                });
                ctx.subscribe_to_view(&editor, move |me, _, event, ctx| {
                    me.handle_field_event(field, event, ctx);
                });
                (field, editor)
            })
            .collect();
        let zmx_name_editor = ctx.add_typed_action_view(|ctx| {
            let options = SingleLineEditorOptions {
                clear_selections_on_blur: true,
                text: text_options(Appearance::as_ref(ctx)),
                ..Default::default()
            };
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text(crate::t!("ssh-profiles-zmx-new-placeholder"), ctx);
            editor
        });
        ctx.subscribe_to_view(&zmx_name_editor, |me, _, event, ctx| {
            me.handle_zmx_name_event(event, ctx);
        });
        ctx.subscribe_to_model(&ZmxSessions::handle(ctx), |me, _, event, ctx| {
            me.on_zmx_event(event, ctx);
        });
        // Whose zmx sessions are listed follows the SSH extensions that are connected.
        ctx.subscribe_to_model(&RemoteServerManager::handle(ctx), |me, _, event, ctx| {
            if matches!(
                event,
                RemoteServerManagerEvent::SessionConnected { .. }
                    | RemoteServerManagerEvent::SessionDisconnected { .. }
                    | RemoteServerManagerEvent::SessionReconnected { .. }
                    | RemoteServerManagerEvent::SessionDeregistered { .. }
            ) {
                me.look_at_zmx_host(ctx);
            }
        });
        // Whether the toolbar is kept in view is a setting: the terminal lays it out anew.
        ctx.subscribe_to_model(&SshSettings::handle(ctx), |me, _, _, ctx| {
            me.let_go_of_tab_bar_when_not_drawn(ctx);
            ctx.emit(SshSessionToolbarEvent::PlacementChanged);
            ctx.notify();
        });
        let more_menu = ctx.add_typed_action_view(|_| {
            Menu::new()
                .with_width(MORE_MENU_WIDTH)
                .prevent_interaction_with_other_elements()
                .with_drop_shadow()
        });
        // Only its closing is acted on: a menu under a resting pointer tells of a hover on
        // every draw.
        ctx.subscribe_to_view(&more_menu, |me, _, event, ctx| {
            if let MenuEvent::Close { .. } = event {
                me.close_more(ctx);
            }
        });
        Self {
            terminal_id,
            window_id: ctx.window_id(),
            reveal: Reveal::default(),
            reveal_handle: RevealHandle::default(),
            more_menu,
            more_open: false,
            ports_open: false,
            forward,
            forward_tried: false,
            editors,
            took_keys: false,
            zmx_open: false,
            zmx_kill_asked: None,
            zmx_name_editor,
            zmx_name: String::new(),
            zmx_name_tried: false,
            seen_zmx_session: None,
            seen_zmx_host: None,
            zmx_switching: None,
            zmx_confirming: None,
            zmx_detaching: None,
            zmx_scroll: ClippedScrollStateHandle::default(),
            mouse_states: RefCell::new(HashMap::new()),
        }
    }

    /// Whether the setting keeps the toolbar in view.
    fn is_pinned(app: &AppContext) -> bool {
        *SshSettings::as_ref(app).pin_session_toolbar
    }

    /// Whether the toolbar takes a row of its own above the terminal, rather than lying
    /// over its top: while it is kept in view and the terminal runs a profile's session.
    pub fn is_docked(&self, app: &AppContext) -> bool {
        Self::is_pinned(app) && SshSessions::as_ref(app).session(self.terminal_id).is_some()
    }

    /// Whether the terminal `terminal_id` is in the focused pane of its pane group. A list or
    /// a menu of the toolbar, or a dialog, that takes the keyboard changes nothing about that.
    fn in_focused_pane(terminal_id: EntityId, app: &AppContext) -> bool {
        SshSessions::as_ref(app)
            .terminal_view(terminal_id, app)
            .is_some_and(|terminal| terminal.as_ref(app).is_pane_focused(app))
    }

    /// Whether the window `window_id` shows its tab bar now, which may hide while it is not
    /// hovered.
    fn tab_bar_is_shown(window_id: WindowId, app: &AppContext) -> bool {
        WorkspaceRegistry::as_ref(app)
            .get(window_id, app)
            .is_none_or(|workspace| workspace.as_ref(app).shows_tab_bar(app))
    }

    /// Whether the toolbar lies over the terminal: it runs a session, and no setting gives
    /// the toolbar a row of its own.
    fn lies_over_terminal(&self, app: &AppContext) -> bool {
        !Self::is_pinned(app) && SshSessions::as_ref(app).session(self.terminal_id).is_some()
    }

    /// Whether the toolbar keeps in view a tab bar that is shown only while it is hovered: as
    /// long as the toolbar is out because of the pointer or of a list or a menu of its own.
    pub(crate) fn holds_tab_bar(&self, app: &AppContext) -> bool {
        self.lies_over_terminal(app) && self.reveal_handle.holds_tab_bar()
    }

    /// Has the toolbar keep the tab bar in view, for the tests that draw no window.
    #[cfg(test)]
    pub(crate) fn hold_tab_bar_for_test(&self) {
        self.reveal_handle.hold_tab_bar_for_test();
    }

    /// Lets go of the tab bar when the toolbar went away without sliding back, as its session
    /// ended or the setting gave it a row of its own.
    fn let_go_of_tab_bar_when_not_drawn(&self, ctx: &mut ViewContext<Self>) {
        if !self.lies_over_terminal(ctx) && self.reveal_handle.let_go_of_tab_bar() {
            self.update_tab_bar(ctx);
        }
    }

    /// Has the workspace show or hide the tab bar by whether the toolbar holds it now, with the
    /// window's buttons on macOS. The workspace asks the toolbar, which is being updated here:
    /// so it is only told to draw itself anew, and the buttons follow once this update is over.
    fn update_tab_bar(&self, ctx: &mut ViewContext<Self>) {
        if let Some(workspace) = WorkspaceRegistry::as_ref(ctx).get(self.window_id, ctx) {
            workspace.update(ctx, |_, ctx| ctx.notify());
        }
        ctx.dispatch_typed_action_deferred(WorkspaceAction::SyncTrafficLights);
    }

    /// Whether the toolbar is in view while no setting keeps it there: the pointer brought
    /// it forward, or a list or a menu of its own is open.
    pub(super) fn is_revealed(&self) -> bool {
        self.reveal.is_revealed() || self.ports_open || self.zmx_open || self.more_open
    }

    /// The entries of the menu of the toolbar's last button. Disconnect is there while the
    /// session's ssh is `running`, since otherwise there is nothing to disconnect.
    pub(super) fn more_menu_items(running: bool) -> Vec<MenuItem<SshSessionToolbarAction>> {
        let mut items = vec![
            MenuItemFields::new(EndingAction::Reconnect.label())
                .with_icon(Icon::RefreshCcw)
                .with_on_select_action(Action::Reconnect)
                .into_item(),
        ];
        if running {
            items.push(
                MenuItemFields::new(EndingAction::Disconnect.label())
                    .with_icon(Icon::LogOut)
                    .with_on_select_action(Action::Disconnect)
                    .into_item(),
            );
        }
        items
    }

    fn open_more(&mut self, ctx: &mut ViewContext<Self>) {
        self.ports_open = false;
        self.zmx_open = false;
        let running = SshSessions::as_ref(ctx)
            .session(self.terminal_id)
            .is_some_and(TrackedSession::is_running);
        self.more_menu.update(ctx, |menu, ctx| {
            menu.set_items(Self::more_menu_items(running), ctx);
            ctx.notify();
        });
        self.more_open = true;
        ctx.focus(&self.more_menu);
    }

    fn close_more(&mut self, ctx: &mut ViewContext<Self>) {
        if self.more_open {
            self.more_open = false;
            self.focus_terminal(ctx);
            ctx.notify();
        }
    }

    /// The pointer came onto the tab bar or the toolbar, or left both: the toolbar comes
    /// forward at once, and leaves once the pointer has been away for the time the settings
    /// give.
    fn pointer_over(&mut self, inside: bool, ctx: &mut ViewContext<Self>) {
        if inside {
            self.reveal.pointer_entered();
            ctx.notify();
            return;
        }
        let visit = self.reveal.pointer_left();
        let delay = SshSettings::as_ref(ctx).session_toolbar_hide_delay();
        let _ = ctx.spawn(
            async move { Timer::after(delay).await },
            move |me, _, ctx| {
                if me.reveal.hide_due(visit) {
                    ctx.notify();
                }
            },
        );
    }

    /// The host this tab's own ssh reached: the profile's. A profile typed into quick connect
    /// has no id, and its connection stands for it.
    fn own_zmx_host(&self, app: &AppContext) -> Option<ZmxHost> {
        let sessions = SshSessions::as_ref(app);
        let tracked = sessions.session(self.terminal_id)?;
        let id = sessions
            .profile(self.terminal_id, app)
            .map(|profile| profile.id)
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| format!("socket:{}", tracked.connection_key()));
        Some(ZmxHost::Profile(id))
    }

    /// Whose zmx sessions the toolbar lists: those of the further host the terminal's shell is
    /// on, reached by an `ssh` typed in this tab, while its SSH extension is connected, and
    /// otherwise those of the host this tab's own ssh reached.
    fn zmx_host(&self, app: &AppContext) -> Option<ZmxHost> {
        let own = self.own_zmx_host(app)?;
        let sessions = SshSessions::as_ref(app);
        let is_open = sessions
            .session(self.terminal_id)
            .is_some_and(|session| session.state() == SessionState::Open);
        let further = sessions
            .terminal_view(self.terminal_id, app)
            .filter(|_| is_open)
            .and_then(|terminal| terminal.as_ref(app).further_host_of_zmx_list(app));
        Some(further.map_or(own, ZmxHost::Further))
    }

    /// Whose zmx sessions the toolbar lists, for the tests to show sessions in their place.
    #[cfg(any(test, feature = "integration_tests"))]
    pub(crate) fn zmx_host_for_test(&self, app: &AppContext) -> Option<ZmxHost> {
        self.zmx_host(app)
    }

    /// The name of `host`, one of those this tab leads to.
    fn zmx_host_name(&self, host: &ZmxHost, app: &AppContext) -> Option<String> {
        let sessions = SshSessions::as_ref(app);
        match host.further_login() {
            Some(login) => sessions
                .terminal_view(self.terminal_id, app)?
                .as_ref(app)
                .further_host_name(login, app),
            None => Some(
                sessions
                    .session(self.terminal_id)?
                    .connection()
                    .host
                    .clone(),
            ),
        }
    }

    /// The live connection of this tab that leads to `host`, which the zmx commands go over;
    /// `None` where none does now, also for a host this tab has nothing to do with.
    fn zmx_route(&self, host: &ZmxHost, ctx: &mut ViewContext<Self>) -> Option<ZmxRoute> {
        let id = self.terminal_id;
        if let Some(login) = host.further_login() {
            let terminal = SshSessions::as_ref(ctx).terminal_view(id, ctx)?;
            return terminal.as_ref(ctx).zmx_route_to_further_host(login, ctx);
        }
        if self.own_zmx_host(ctx).as_ref() != Some(host) {
            return None;
        }
        SshSessions::handle(ctx).update(ctx, |sessions, ctx| sessions.command_route(id, ctx))
    }

    /// The zmx session of `host` this tab is attached to.
    fn own_zmx_session(&self, host: &ZmxHost, app: &AppContext) -> Option<String> {
        if host.further_login().is_some() {
            return self.reported_zmx_session(host, app);
        }
        SshSessions::as_ref(app)
            .session(self.terminal_id)?
            .zmx_session()
            .map(str::to_owned)
    }

    /// The zmx session the toolbar marks as this tab's, for the tests.
    #[cfg(feature = "integration_tests")]
    pub(crate) fn own_zmx_session_for_test(&self, app: &AppContext) -> Option<String> {
        self.own_zmx_session(&self.zmx_host(app)?, app)
    }

    /// Looks whether the list is another host's now: the terminal's shell went to a further
    /// host or came back from one, or an SSH extension connected or was lost. What was asked
    /// about a session of the host before is dropped, and an open list is read anew.
    pub(crate) fn look_at_zmx_host(&mut self, ctx: &mut ViewContext<Self>) {
        let host = self.zmx_host(ctx);
        if host == self.seen_zmx_host {
            return;
        }
        let before = std::mem::replace(&mut self.seen_zmx_host, host);
        self.zmx_kill_asked = None;
        if let Some(before) = before
            && before.further_login().is_some()
            && self.zmx_route(&before, ctx).is_none()
        {
            ZmxSessions::handle(ctx).update(ctx, |sessions, _| sessions.forget(&before));
        }
        if self.zmx_open {
            self.refresh_zmx(ctx);
        }
        let sessions = self.zmx_sessions_of_terminal(ctx);
        ctx.emit(SshSessionToolbarEvent::ZmxSessionsListed(sessions));
        ctx.notify();
    }

    /// Whether the menu of the toolbar's last button is open, for the tests.
    #[cfg(feature = "integration_tests")]
    pub(crate) fn more_is_open(&self) -> bool {
        self.more_open
    }

    fn refresh_zmx(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(host) = self.zmx_host(ctx) else {
            return;
        };
        let Some(route) = self.zmx_route(&host, ctx) else {
            return;
        };
        ZmxSessions::handle(ctx).update(ctx, |sessions, ctx| sessions.refresh(host, route, ctx));
    }

    /// Lists the host's zmx sessions for the terminal's own menu: at once as they were last
    /// listed, and again when zmx has listed them anew. The connection of the toolbar's own
    /// that this may need can ask for a password, so it is opened only where `connect` allows.
    fn list_zmx_for_terminal(&mut self, connect: bool, ctx: &mut ViewContext<Self>) {
        let sessions = self.zmx_sessions_of_terminal(ctx);
        ctx.emit(SshSessionToolbarEvent::ZmxSessionsListed(sessions));
        let Some(host) = self.zmx_host(ctx) else {
            return;
        };
        let Some(route) = self.zmx_route(&host, ctx) else {
            return;
        };
        let needs_connection = matches!(
            &route,
            ZmxRoute::Master { socket, .. } if !socket_file(socket).exists()
        );
        if connect || !needs_connection {
            ZmxSessions::handle(ctx)
                .update(ctx, |sessions, ctx| sessions.refresh(host, route, ctx));
        }
    }

    /// The zmx sessions last listed, where it is known which host the terminal's zmx client is
    /// on: the listed one, or another this tab leads to. Not where the client runs as another
    /// user or in a container, nor where the terminal reports a session that is not among those
    /// of its client's host, which a further `ssh` typed in a shell ZapNG does not know can
    /// have led to.
    fn zmx_sessions_of_terminal(&self, app: &AppContext) -> ZmxMenuSessions {
        let sessions = SshSessions::as_ref(app);
        let is_open = sessions
            .session(self.terminal_id)
            .is_some_and(|session| session.state() == SessionState::Open);
        let terminal = sessions.terminal_view(self.terminal_id, app);
        let (true, Some(terminal), Some(host)) = (is_open, terminal, self.zmx_host(app)) else {
            return ZmxMenuSessions::default();
        };
        let terminal = terminal.as_ref(app);
        let names: Vec<String> = ZmxSessions::as_ref(app)
            .state(&host)
            .map(|state| state.sessions())
            .unwrap_or_default()
            .iter()
            .map(|session| session.name.clone())
            .collect();
        let further_login = host.further_login();
        let is_known = match terminal.host_of_zmx_client(app) {
            Some(client_host) if client_host == further_login => terminal
                .zmx_session()
                .is_some_and(|current| names.contains(&current)),
            Some(_) => true,
            None => false,
        };
        if !is_known {
            return ZmxMenuSessions::default();
        }
        ZmxMenuSessions {
            further_login,
            host_name: terminal.zmx_menu_host_name(further_login, app),
            names,
        }
    }

    fn on_zmx_event(&mut self, event: &ZmxSessionsEvent, ctx: &mut ViewContext<Self>) {
        let is_asked = |asked: &Option<(ZmxHost, String)>, host: &ZmxHost, name: &str| {
            asked
                .as_ref()
                .is_some_and(|(on, session)| on == host && session == name)
        };
        match event {
            ZmxSessionsEvent::Changed(host) if self.zmx_host(ctx).as_ref() == Some(host) => {
                let listed = ZmxSessions::as_ref(ctx).state(host).is_some_and(|state| {
                    !state.refreshing && matches!(state.listing, ZmxListing::Loaded(_))
                });
                if listed {
                    let sessions = self.zmx_sessions_of_terminal(ctx);
                    ctx.emit(SshSessionToolbarEvent::ZmxSessionsListed(sessions));
                }
                ctx.notify();
            }
            ZmxSessionsEvent::Finished {
                host,
                name,
                operation: ZmxOperation::Switch,
                result,
            } if is_asked(&self.zmx_switching, host, name) => {
                self.zmx_switching = None;
                match result {
                    Ok(()) => self.confirm_switch_later(host.clone(), name.clone(), ctx),
                    Err(failure) => {
                        self.expect_zmx_switch(host, None, ctx);
                        self.on_switch_failed(host, name, failure, ctx);
                    }
                }
            }
            ZmxSessionsEvent::Finished {
                host,
                name,
                operation: ZmxOperation::DetachClient,
                result,
            } if is_asked(&self.zmx_detaching, host, name) => {
                self.zmx_detaching = None;
                // One that was detached reports leaving, which the terminal shows.
                if let Err(failure) = result {
                    self.show_error(
                        zmx::detach_failure_text(
                            name,
                            zmx::client_request_failure(failure.status),
                            &failure.message,
                        ),
                        ctx,
                    );
                }
            }
            ZmxSessionsEvent::Finished {
                host,
                name,
                operation: ZmxOperation::Detach,
                result: Ok(()),
            } if (host.further_login().is_some()
                || self.own_zmx_host(ctx).as_ref() == Some(host))
                && self.own_zmx_session(host, ctx).as_deref() == Some(name.as_str()) =>
            {
                // This tab's client was detached with the others: it attaches again, so
                // that it alone stays.
                self.reattach_later(host.clone(), name.clone(), 1, ctx);
            }
            _ => {}
        }
    }

    /// Tells the terminal that zmx is asked to move its client on `host` to the session `target`,
    /// or with `None` that it did not.
    fn expect_zmx_switch(&self, host: &ZmxHost, target: Option<&str>, app: &AppContext) {
        if let Some(terminal) = SshSessions::as_ref(app).terminal_view(self.terminal_id, app) {
            terminal
                .as_ref(app)
                .expect_zmx_switch(host.further_login(), target, app);
        }
    }

    /// Gets the user into the zmx session `name` of `host` all the same after zmx did not move
    /// this tab's client there, and says how; or tells the user why not. A client that zmx
    /// says is gone leaves what the terminal runs now unknown, so the terminal is left as it
    /// is.
    fn on_switch_failed(
        &mut self,
        host: &ZmxHost,
        name: &str,
        failure: &CommandFailure,
        ctx: &mut ViewContext<Self>,
    ) -> ZmxSwitchWay {
        match zmx::client_request_failure(failure.status) {
            ClientRequestFailure::NoSuchClient => {
                self.switch_zmx_by(ZmxSwitchWay::NewTab, host, name, ctx)
            }
            ClientRequestFailure::Unsupported => {
                let way = zmx_switch_way(ZmxSwitchState {
                    names_client: false,
                    ..self.zmx_switch_state(host, ctx)
                });
                self.switch_zmx_by(way, host, name, ctx)
            }
            ClientRequestFailure::Other => {
                let error = failure.message.as_str();
                self.show_error(crate::t!("terminal-zmx-switch-failed", error = error), ctx);
                ZmxSwitchWay::Nothing
            }
        }
    }

    fn handle_zmx_name_event(&mut self, event: &EditorEvent, ctx: &mut ViewContext<Self>) {
        match event {
            EditorEvent::Edited(_) => {
                let text = self.zmx_name_editor.as_ref(ctx).buffer_text(ctx);
                if text != self.zmx_name {
                    self.zmx_name = text;
                    self.zmx_name_tried = false;
                    ctx.notify();
                }
            }
            EditorEvent::Enter => {
                // The host whose list is in view.
                if let Some(host) = self.zmx_host(ctx) {
                    self.create_zmx(&host, ctx);
                }
            }
            EditorEvent::Escape => self.close_zmx(ctx),
            _ => {}
        }
    }

    fn close_zmx(&mut self, ctx: &mut ViewContext<Self>) {
        if self.zmx_open {
            self.zmx_open = false;
            self.zmx_kill_asked = None;
            self.focus_terminal(ctx);
            ctx.notify();
        }
    }

    /// Looks, after a while, whether this tab's shell can attach to the zmx session `name` of
    /// `host` again, its client having been detached with the others.
    fn reattach_later(
        &mut self,
        host: ZmxHost,
        name: String,
        look: usize,
        ctx: &mut ViewContext<Self>,
    ) {
        let _ = ctx.spawn(
            async move { Timer::after(REATTACH_DELAY).await },
            move |me, _, ctx| me.reattach(host, name, look, ctx),
        );
    }

    /// Attaches this tab's shell to the zmx session `name` of `host` again once it waits at
    /// its prompt there, the zmx client having ended. A shell that never does within the
    /// looks, or that has no input of ZapNG's to tell, gets nothing typed: a new tab attaches.
    fn reattach(&mut self, host: ZmxHost, name: String, look: usize, ctx: &mut ViewContext<Self>) {
        let id = self.terminal_id;
        let line = zmx_reattach_line(&name);
        let ran = SshSessions::handle(ctx).update(ctx, |sessions, ctx| {
            sessions.run_in_remote_shell(id, host.further_login(), &line, ctx)
        });
        if ran {
            return;
        }
        let sees_the_end = SshSessions::as_ref(ctx).remote_shell_has_input(id, ctx);
        if sees_the_end && look < REATTACH_LOOKS {
            self.reattach_later(host, name, look + 1, ctx);
        } else if self.zmx_route(&host, ctx).is_some() {
            self.open_zmx_in_new_tab(&host, &name, ctx);
        }
    }

    /// The zmx session of `host` the terminal reports being in.
    fn reported_zmx_session(&self, host: &ZmxHost, app: &AppContext) -> Option<String> {
        SshSessions::as_ref(app)
            .terminal_view(self.terminal_id, app)
            .and_then(|terminal| {
                terminal
                    .as_ref(app)
                    .zmx_session_on(host.further_login(), app)
            })
    }

    /// zmx was asked to move this tab's client on `host` to the session `name`, and the
    /// terminal's report tells what came of it: looked at now, whenever the session changes,
    /// and once more a while later for a zmx whose client leaves without a report.
    fn confirm_switch_later(&mut self, host: ZmxHost, name: String, ctx: &mut ViewContext<Self>) {
        let from = self.reported_zmx_session(&host, ctx);
        if from.as_deref() == Some(name.as_str()) {
            return;
        }
        let asked = (host, from, name);
        self.zmx_confirming = Some(asked.clone());
        self.confirm_switch(false, ctx);
        let _ = ctx.spawn(
            async move { Timer::after(SWITCH_CONFIRM_DELAY).await },
            move |me, _, ctx| {
                if me.zmx_confirming.as_ref() == Some(&asked) {
                    me.confirm_switch(true, ctx);
                }
            },
        );
    }

    /// Looks whether the terminal reported what came of the switch being awaited. A client
    /// that left its session without arriving attaches from the shell it ran in, as soon
    /// as that shell waits at its prompt. Where the terminal still reports the session it
    /// was in once the wait is over, zmx had no such client: the terminal left that session
    /// without ZapNG seeing it, and what it runs now is not known, so a new tab attaches.
    fn confirm_switch(&mut self, waited: bool, ctx: &mut ViewContext<Self>) {
        let Some((host, from, name)) = self.zmx_confirming.clone() else {
            return;
        };
        let reported = self.reported_zmx_session(&host, ctx);
        let outcome = zmx_switch_outcome(from.as_deref(), reported.as_deref(), waited);
        if outcome != ZmxSwitchOutcome::Pending {
            self.zmx_confirming = None;
        }
        match outcome {
            ZmxSwitchOutcome::Pending | ZmxSwitchOutcome::Moved => {}
            ZmxSwitchOutcome::Left => self.reattach(host, name, 1, ctx),
            ZmxSwitchOutcome::Unmoved => {
                self.expect_zmx_switch(&host, None, ctx);
                if self.zmx_route(&host, ctx).is_some() {
                    self.open_zmx_in_new_tab(&host, &name, ctx);
                }
            }
        }
    }

    /// What the way into another zmx session of `host` depends on, as it is now.
    fn zmx_switch_state(&self, host: &ZmxHost, ctx: &mut ViewContext<Self>) -> ZmxSwitchState {
        let id = self.terminal_id;
        let further_login = host.further_login();
        let has_route = self.zmx_route(host, ctx).is_some();
        let sessions = SshSessions::as_ref(ctx);
        let terminal = sessions.terminal_view(id, ctx);
        let terminal = terminal.as_ref().map(|terminal| terminal.as_ref(ctx));
        ZmxSwitchState {
            // What the terminal reports comes first: the toolbar's record can be empty
            // while the terminal is in a session.
            in_session: self.reported_zmx_session(host, ctx).is_some()
                || self.own_zmx_session(host, ctx).is_some(),
            names_client: terminal
                .is_some_and(|terminal| terminal.zmx_client_on(further_login, ctx).is_some()),
            has_route,
            takes_detach_key: terminal
                .is_some_and(|terminal| terminal.zmx_client_takes_detach_key(ctx)),
            at_idle_prompt: sessions.is_at_idle_remote_prompt(id, further_login, ctx),
            on_another_host: terminal
                .is_some_and(|terminal| terminal.zmx_attach_shell_left_host(further_login, ctx)),
        }
    }

    /// Gets the user into the zmx session `name` of `host`, and says how: this tab moves to it
    /// where that types nothing into a program, otherwise a new tab attaches to it and this
    /// tab is left as it is.
    pub(crate) fn switch_zmx(
        &mut self,
        host: &ZmxHost,
        name: &str,
        ctx: &mut ViewContext<Self>,
    ) -> ZmxSwitchWay {
        let current = self
            .reported_zmx_session(host, ctx)
            .or_else(|| self.own_zmx_session(host, ctx));
        if current.as_deref() == Some(name) {
            self.close_zmx(ctx);
            return ZmxSwitchWay::Nothing;
        }
        let way = zmx_switch_way(self.zmx_switch_state(host, ctx));
        let way = self.switch_zmx_by(way, host, name, ctx);
        if way != ZmxSwitchWay::Nothing {
            self.close_zmx(ctx);
        }
        way
    }

    /// Carries out `way` for the zmx session `name` of `host`, and says which way was taken: a
    /// way that turns out closed gives place to a new tab.
    fn switch_zmx_by(
        &mut self,
        way: ZmxSwitchWay,
        host: &ZmxHost,
        name: &str,
        ctx: &mut ViewContext<Self>,
    ) -> ZmxSwitchWay {
        let id = self.terminal_id;
        let terminal = SshSessions::as_ref(ctx).terminal_view(id, ctx);
        match way {
            ZmxSwitchWay::Nothing => return ZmxSwitchWay::Nothing,
            ZmxSwitchWay::ByClient => {
                let client = terminal.as_ref().and_then(|terminal| {
                    terminal
                        .as_ref(ctx)
                        .zmx_client_on(host.further_login(), ctx)
                });
                if let (Some((current, client)), Some(route)) = (client, self.zmx_route(host, ctx))
                {
                    self.zmx_switching = Some((host.clone(), name.to_string()));
                    self.expect_zmx_switch(host, Some(name), ctx);
                    ZmxSessions::handle(ctx).update(ctx, |sessions, ctx| {
                        sessions.switch_client(host.clone(), route, &current, &client, name, ctx)
                    });
                    return way;
                }
            }
            ZmxSwitchWay::InTerminal => {
                if let Some(terminal) = terminal {
                    terminal.update(ctx, |view, ctx| view.switch_zmx_session(name, ctx));
                    return way;
                }
            }
            ZmxSwitchWay::AtPrompt => {
                let line = zmx_reattach_line(name);
                let ran = SshSessions::handle(ctx).update(ctx, |sessions, ctx| {
                    sessions.run_in_remote_shell(id, host.further_login(), &line, ctx)
                });
                if ran {
                    return way;
                }
            }
            ZmxSwitchWay::NewTab => {}
        }
        self.open_zmx_in_new_tab(host, name, ctx);
        ZmxSwitchWay::NewTab
    }

    /// Asks zmx, over this tab's connection to the host this tab's client is on, to detach that
    /// client alone from its zmx session. Nothing is typed into the terminal, also when that
    /// fails: the user is told.
    pub(crate) fn detach_own_client(&mut self, ctx: &mut ViewContext<Self>) {
        let terminal = SshSessions::as_ref(ctx).terminal_view(self.terminal_id, ctx);
        let Some((further_login, (current, client))) = terminal.and_then(|terminal| {
            let terminal = terminal.as_ref(ctx);
            let further_login = terminal.host_of_zmx_client(ctx)?;
            Some((further_login, terminal.zmx_client_on(further_login, ctx)?))
        }) else {
            return;
        };
        let host = match further_login {
            Some(login) => Some(ZmxHost::Further(login)),
            None => self.own_zmx_host(ctx),
        };
        let route = host.as_ref().and_then(|host| self.zmx_route(host, ctx));
        let (Some(route), Some(host)) = (route, host) else {
            let error = crate::t!("ssh-profiles-zmx-connection-closed");
            self.show_error(
                crate::t!("terminal-zmx-detach-failed", error = error.as_str()),
                ctx,
            );
            return;
        };
        self.zmx_detaching = Some((host.clone(), current.clone()));
        ZmxSessions::handle(ctx).update(ctx, |sessions, ctx| {
            sessions.detach_client(host, route, &current, &client, ctx)
        });
    }

    fn show_error(&self, text: String, ctx: &mut ViewContext<Self>) {
        let window_id = self.window_id;
        ToastStack::handle(ctx).update(ctx, |stack, ctx| {
            stack.add_ephemeral_toast(DismissibleToast::error(text), window_id, ctx);
        });
    }

    /// Opens a new tab connected as this one is and attached to the zmx session `name` of
    /// `host`: for a further host, the tab goes there by the `ssh` lines typed in this one. A
    /// tab whose profile was deleted cannot be opened again, and says so, as does one whose
    /// `ssh` lines cannot be run again.
    fn open_zmx_in_new_tab(&self, host: &ZmxHost, name: &str, ctx: &mut ViewContext<Self>) {
        let id = self.terminal_id;
        let sessions = SshSessions::as_ref(ctx);
        let through = match host.further_login() {
            None => Vec::new(),
            Some(login) => {
                let lines = sessions.terminal_view(id, ctx).and_then(|terminal| {
                    terminal.as_ref(ctx).ssh_lines_to_further_host(login, ctx)
                });
                let Some(lines) = lines.filter(|lines| !lines.is_empty()) else {
                    let host = self.zmx_host_name(host, ctx).unwrap_or_default();
                    self.show_error(
                        crate::t!("ssh-profiles-zmx-no-way-to-host", host = host.as_str()),
                        ctx,
                    );
                    return;
                };
                lines
            }
        };
        let Some(profile) = sessions.profile(id, ctx) else {
            SshSessions::handle(ctx).update(ctx, |sessions, ctx| {
                sessions.tell_profile_is_missing(id, ctx)
            });
            return;
        };
        let asked_user = sessions.asked_user(id, ctx);
        ctx.dispatch_typed_action(&WorkspaceAction::LaunchSshProfileInZmx {
            profile: Box::new(profile),
            session: name.to_string(),
            through,
            asked_user,
        });
    }

    fn create_zmx(&mut self, host: &ZmxHost, ctx: &mut ViewContext<Self>) {
        let name = self.zmx_name.trim().to_string();
        if !zmx::is_valid_session_name(&name) {
            self.zmx_name_tried = true;
            ctx.notify();
            return;
        }
        self.zmx_name.clear();
        self.zmx_name_tried = false;
        self.zmx_name_editor.update(ctx, |editor, ctx| {
            editor.clear_buffer_and_reset_undo_stack(ctx);
        });
        self.switch_zmx(host, &name, ctx);
    }

    fn mouse(&self, key: impl Into<String>) -> MouseStateHandle {
        self.mouse_states
            .borrow_mut()
            .entry(key.into())
            .or_default()
            .clone()
    }

    /// The session changed: when it starts offering to connect again in the terminal the
    /// user is in, the toolbar takes the keys, so that the next one is not typed into the
    /// local shell; when it stops offering, the terminal has them back.
    fn on_session_changed(&mut self, ctx: &mut ViewContext<Self>) {
        let sessions = SshSessions::as_ref(ctx);
        let offers = sessions.session(self.terminal_id).is_some_and(takes_keys);
        let is_open = sessions
            .session(self.terminal_id)
            .is_some_and(|session| session.state() == SessionState::Open);
        if !is_open {
            self.ports_open = false;
            self.zmx_open = false;
        }
        let terminal_has_focus = ctx.check_view_or_child_focused(self.window_id, &self.terminal_id);
        if offers && !self.took_keys && terminal_has_focus {
            ctx.focus_self();
        } else if !offers && self.took_keys && ctx.is_self_focused() {
            self.focus_terminal(ctx);
        }
        self.took_keys = offers;
        self.confirm_switch(false, ctx);
        self.look_at_zmx_host(ctx);
        let host = self.zmx_host(ctx);
        let zmx_session = host.and_then(|host| self.own_zmx_session(&host, ctx));
        if zmx_session != self.seen_zmx_session {
            self.seen_zmx_session = zmx_session;
            if self.zmx_open {
                // The tab moved to another session: the clients of both changed.
                self.refresh_zmx(ctx);
            }
        }
        ctx.notify();
    }

    /// Connects the session again, or disconnects it. While its ssh runs, that ends a live
    /// connection, so the user is asked first, unless they said not to be asked again; a
    /// session that has ended or waits to connect has nothing to lose.
    fn end_connection(&mut self, action: EndingAction, ctx: &mut ViewContext<Self>) {
        let id = self.terminal_id;
        let sessions = SshSessions::as_ref(ctx);
        let asks = sessions
            .session(id)
            .is_some_and(|session| asks_before_ending(session.is_running(), action.setting(ctx)));
        let address = sessions
            .session(id)
            .map(|session| session.connection().address());
        let workspace = ctx
            .views_of_type::<Workspace>(self.window_id)
            .and_then(|workspaces| workspaces.into_iter().next());
        match (asks, address, workspace) {
            (true, Some(address), Some(workspace)) => {
                let dialog = ending_question(action, self.window_id, id, address);
                workspace.update(ctx, |workspace, ctx| {
                    workspace.show_native_modal(dialog, ctx);
                });
            }
            _ => action.run(self.window_id, id, ctx),
        }
    }

    /// Ctrl-c while the session waits to connect again stops that. When an attempt has begun
    /// since the toolbar was drawn, the key is typed where the user typed it, as any ctrl-c
    /// during an attempt is.
    fn interrupt_pressed(&mut self, ctx: &mut ViewContext<Self>) {
        let id = self.terminal_id;
        let stopped = SshSessions::handle(ctx).update(ctx, |sessions, ctx| {
            sessions.stop_waiting_to_reconnect(id, ctx)
        });
        if !stopped && let Some(terminal) = SshSessions::as_ref(ctx).terminal_view(id, ctx) {
            terminal.update(ctx, |view, ctx| {
                view.write_user_bytes_to_pty(vec![C0::ETX], ctx);
            });
        }
    }

    fn focus_terminal(&self, ctx: &mut ViewContext<Self>) {
        if let Some(terminal) = SshSessions::as_ref(ctx).terminal_view(self.terminal_id, ctx) {
            ctx.focus(&terminal);
        }
    }

    fn handle_field_event(
        &mut self,
        field: PortField,
        event: &EditorEvent,
        ctx: &mut ViewContext<Self>,
    ) {
        match event {
            EditorEvent::Edited(_) => {
                let text = self.editors[&field].as_ref(ctx).buffer_text(ctx);
                if text != field_text(&self.forward, field) {
                    set_field_text(&mut self.forward, field, text);
                    ctx.notify();
                }
            }
            EditorEvent::Enter => self.add_forward(ctx),
            EditorEvent::Escape => self.close_ports(ctx),
            _ => {}
        }
    }

    /// Puts `forward` into the form and its fields.
    fn fill_form(&mut self, forward: &ForwardedPort, ctx: &mut ViewContext<Self>) {
        self.forward = ForwardFields::from(forward);
        self.forward_tried = false;
        for field in PORT_FIELDS {
            let text = field_text(&self.forward, field).to_string();
            self.editors[&field].update(ctx, |editor, ctx| {
                editor.set_buffer_text(&text, ctx);
            });
        }
    }

    fn add_forward(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(forward) = self.forward.forward() else {
            self.forward_tried = true;
            ctx.notify();
            return;
        };
        let id = self.terminal_id;
        SshSessions::handle(ctx).update(ctx, |sessions, ctx| {
            sessions.add_forward(id, forward, ctx);
        });
        // The form starts a new forward, as after adding one in the profile's settings.
        self.fill_form(&ForwardedPort::default(), ctx);
        ctx.notify();
    }

    fn remove_forward(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        let Some(forward) = SshSessions::as_ref(ctx)
            .forwards(self.terminal_id)
            .get(index)
            .cloned()
        else {
            return;
        };
        // The forward goes back into the form, as Tabby does, so that one is changed by
        // removing it and adding it again.
        self.fill_form(&forward, ctx);
        let id = self.terminal_id;
        SshSessions::handle(ctx).update(ctx, |sessions, ctx| {
            sessions.remove_forward(id, forward, ctx);
        });
        ctx.notify();
    }

    fn close_ports(&mut self, ctx: &mut ViewContext<Self>) {
        if self.ports_open {
            self.ports_open = false;
            self.focus_terminal(ctx);
            ctx.notify();
        }
    }

    /// A button of the toolbar: an icon and its label.
    fn tool_button(
        &self,
        appearance: &Appearance,
        key: &str,
        icon: Icon,
        label: String,
        active: bool,
        action: Action,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let hovered = internal_colors::fg_overlay_3(theme);
        let pressed = internal_colors::fg_overlay_2(theme);
        let content = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(5.)
            .with_child(icon_element(icon, main_color(appearance), 13.))
            .with_child(inline(appearance, label, main_color(appearance)))
            .finish();
        Hoverable::new(self.mouse(key), move |mouse| {
            let mut container = Container::new(content)
                .with_horizontal_padding(8.)
                .with_vertical_padding(4.)
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)));
            if mouse.is_hovered() {
                container = container.with_background(hovered);
            } else if active {
                container = container.with_background(pressed);
            }
            container.finish()
        })
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
        .finish()
    }

    fn render_bar(&self, appearance: &Appearance, session: &TrackedSession) -> Box<dyn Element> {
        let theme = appearance.theme();
        let is_open = session.state() == SessionState::Open;
        let dot_color = if is_open {
            theme.ui_green_color()
        } else if session.retry().is_some() {
            theme.ui_yellow_color()
        } else {
            theme.ui_error_color()
        };
        let dot = ConstrainedBox::new(
            Container::new(Empty::new().finish())
                .with_background_color(dot_color)
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
                .finish(),
        )
        .with_width(8.)
        .with_height(8.)
        .finish();
        let address = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_child(dot)
            .with_child(bold(appearance, session.connection().address()))
            .finish();

        let mut buttons = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(4.);
        if session.retry().is_some() {
            buttons.add_child(self.tool_button(
                appearance,
                "stop-reconnecting",
                Icon::X,
                crate::t!("ssh-profiles-session-stop-reconnecting"),
                false,
                Action::StopReconnecting,
            ));
        }
        if is_open {
            buttons.add_child(self.tool_button(
                appearance,
                "sftp",
                Icon::Folder,
                crate::t!("ssh-profiles-session-sftp"),
                false,
                Action::OpenSftp,
            ));
            buttons.add_child(self.tool_button(
                appearance,
                "ports",
                Icon::Dataflow,
                crate::t!("ssh-profiles-session-ports"),
                self.ports_open,
                Action::TogglePorts,
            ));
            buttons.add_child(self.tool_button(
                appearance,
                "zmx",
                Icon::LayersThree01,
                crate::t!("ssh-profiles-zmx-button"),
                self.zmx_open,
                Action::ToggleZmx,
            ));
        }
        let more_tooltip = appearance
            .ui_builder()
            .tool_tip(crate::t!("ssh-profiles-settings-more"))
            .build()
            .finish();
        // Saved for the tests, which point at the button by its position.
        buttons.add_child(
            SavePosition::new(
                ConstrainedBox::new(
                    icon_button(
                        appearance,
                        Icon::DotsVertical,
                        self.more_open,
                        self.mouse("more"),
                    )
                    .with_tooltip(move || more_tooltip)
                    .build()
                    .on_click(|ctx, _, _| ctx.dispatch_typed_action(Action::ToggleMore))
                    .with_cursor(Cursor::PointingHand)
                    .finish(),
                )
                .with_width(24.)
                .with_height(24.)
                .finish(),
                MORE_BUTTON_POSITION_ID,
            )
            .finish(),
        );

        Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(Shrinkable::new(1., address).finish())
            .with_child(buttons.finish())
            .finish()
    }

    fn render_notices(
        &self,
        appearance: &Appearance,
        session: &TrackedSession,
    ) -> Vec<Box<dyn Element>> {
        let theme = appearance.theme();
        notices(session)
            .into_iter()
            .map(|notice| {
                let (mark, color) = if notice.is_error {
                    (
                        widgets::icon(Icon::X, theme.ui_error_color().into(), 13.),
                        theme.ui_error_color(),
                    )
                } else {
                    (
                        badge(
                            appearance,
                            crate::t!("ssh-profiles-session-badge"),
                            sub_color(appearance),
                        ),
                        main_color(appearance),
                    )
                };
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(8.)
                    .with_child(mark)
                    .with_child(
                        Shrinkable::new(
                            1.,
                            Text::new(
                                notice.text,
                                appearance.ui_font_family(),
                                appearance.ui_font_size(),
                            )
                            .with_color(color)
                            .finish(),
                        )
                        .finish(),
                    )
                    .finish()
            })
            .collect()
    }

    fn input(&self, appearance: &Appearance, field: PortField, is_wrong: bool) -> Box<dyn Element> {
        let theme = appearance.theme();
        // The frame every field of the profile views has; a wrong value reddens it.
        let mut styles = widgets::input_styles(theme, false);
        if is_wrong {
            styles.border_color = Some(theme.ui_error_color().into());
        }
        appearance
            .ui_builder()
            .text_input(self.editors[&field].clone())
            .with_style(styles)
            .build()
            .finish()
    }

    fn pill(
        &self,
        appearance: &Appearance,
        key: String,
        label: String,
        active: bool,
        action: Action,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let (color, background) = if active {
            (theme.main_text_color(theme.accent()), theme.accent())
        } else {
            (theme.sub_text_color(theme.background()), theme.background())
        };
        let hovered = internal_colors::fg_overlay_3(theme);
        let label = inline(appearance, label, color.into());
        Hoverable::new(self.mouse(key), move |mouse| {
            let background = if !active && mouse.is_hovered() {
                hovered
            } else {
                background
            };
            Container::new(label)
                .with_horizontal_padding(12.)
                .with_vertical_padding(6.)
                .with_background(background)
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
                .finish()
        })
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
        .finish()
    }

    /// One forwarded port of the list: its type, its route, its description, and the
    /// button that removes it when the pointer is on the row.
    fn render_forward(
        &self,
        appearance: &Appearance,
        index: usize,
        forward: &ForwardedPort,
        can_stop: bool,
    ) -> Box<dyn Element> {
        let mut texts = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(2.)
            .with_child(
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(8.)
                    .with_child(bold(appearance, kind_label(forward.kind)))
                    .with_child(
                        Shrinkable::new(
                            1.,
                            inline(appearance, forward_route(forward), main_color(appearance)),
                        )
                        .finish(),
                    )
                    .finish(),
            );
        if !forward.description.is_empty() {
            texts.add_child(
                Text::new(
                    forward.description.clone(),
                    appearance.ui_font_family(),
                    appearance.ui_font_footnote(),
                )
                .with_color(sub_color(appearance))
                .finish(),
            );
        }
        let texts = texts.finish();
        let tooltip = appearance
            .ui_builder()
            .tool_tip(crate::t!("common-delete"))
            .build()
            .finish();
        let remove = ConstrainedBox::new(
            icon_button(
                appearance,
                Icon::Trash,
                false,
                self.mouse(format!("forward-remove-{index}")),
            )
            .with_tooltip(move || tooltip)
            .build()
            .on_click(move |ctx, _, _| ctx.dispatch_typed_action(Action::RemoveForward(index)))
            .with_cursor(Cursor::PointingHand)
            .finish(),
        )
        .with_width(24.)
        .with_height(24.)
        .finish();
        let mut remove = can_stop.then_some(remove);
        Hoverable::new(self.mouse(format!("forward-row-{index}")), move |mouse| {
            let mut row = Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(8.)
                .with_child(Shrinkable::new(1., texts).finish());
            // The row keeps its height whether or not the button shows.
            let slot = match remove.take() {
                Some(remove) if mouse.is_hovered() => remove,
                _ => Empty::new().finish(),
            };
            row.add_child(
                ConstrainedBox::new(slot)
                    .with_width(24.)
                    .with_height(24.)
                    .finish(),
            );
            row.finish()
        })
        .finish()
    }

    /// The list of forwarded ports and the form that adds one.
    fn render_ports(&self, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
        let theme = appearance.theme();
        let sessions = SshSessions::as_ref(app);
        let forwards = sessions.forwards(self.terminal_id);
        let heading = |text: String| {
            Text::new_inline(
                text,
                appearance.ui_font_family(),
                appearance.ui_font_subheading(),
            )
            .with_color(main_color(appearance))
            .with_style(Properties::default().weight(Weight::Bold))
            .finish()
        };
        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(10.);
        if !forwards.is_empty() {
            column.add_child(heading(crate::t!("ssh-profiles-session-forwarded-ports")));
            for (index, forward) in forwards.iter().enumerate() {
                let can_stop = sessions
                    .session(self.terminal_id)
                    .is_some_and(|session| session.can_stop_forward(forward));
                column.add_child(self.render_forward(appearance, index, forward, can_stop));
            }
        }
        column.add_child(heading(crate::t!("ssh-profiles-session-add-port-forward")));

        let errors = if self.forward_tried {
            self.forward.errors()
        } else {
            // A port that cannot be one is marked as soon as it is typed; an empty field
            // only once adding was tried.
            self.forward
                .errors()
                .into_iter()
                .filter(|error| {
                    let text = match error {
                        ForwardField::Port => &self.forward.port,
                        ForwardField::TargetPort => &self.forward.target_port,
                    };
                    !text.trim().is_empty()
                })
                .collect()
        };
        let separator = |text: &str| inline(appearance, text.to_string(), sub_color(appearance));
        let narrow = |element: Box<dyn Element>| {
            ConstrainedBox::new(element).with_width(PORT_WIDTH).finish()
        };
        let mut addresses = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(6.)
            .with_child(
                Shrinkable::new(1., self.input(appearance, PortField::Host, false)).finish(),
            )
            .with_child(separator(":"))
            .with_child(narrow(self.input(
                appearance,
                PortField::Port,
                errors.contains(&ForwardField::Port),
            )))
            .with_child(separator("\u{2192}"));
        if self.forward.kind == ForwardType::Dynamic {
            addresses.add_child(
                Shrinkable::new(
                    1.,
                    inline(
                        appearance,
                        crate::t!("ssh-profiles-session-forward-socks-proxy"),
                        main_color(appearance),
                    ),
                )
                .finish(),
            );
        } else {
            addresses.add_child(
                Shrinkable::new(1., self.input(appearance, PortField::TargetAddress, false))
                    .finish(),
            );
            addresses.add_child(separator(":"));
            addresses.add_child(narrow(self.input(
                appearance,
                PortField::TargetPort,
                errors.contains(&ForwardField::TargetPort),
            )));
        }
        column.add_child(addresses.finish());
        if !errors.is_empty() {
            column.add_child(
                Text::new(
                    crate::t!("ssh-profiles-session-forward-error-port"),
                    appearance.ui_font_family(),
                    appearance.ui_font_footnote(),
                )
                .with_color(theme.ui_error_color())
                .finish(),
            );
        }
        column.add_child(self.input(appearance, PortField::Description, false));

        let mut kinds = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(6.);
        for kind in [
            ForwardType::Local,
            ForwardType::Remote,
            ForwardType::Dynamic,
        ] {
            kinds.add_child(self.pill(
                appearance,
                format!("forward-kind-{kind:?}"),
                kind_label(kind),
                self.forward.kind == kind,
                Action::SetForwardKind(kind),
            ));
        }
        let accent = theme.accent();
        let add_label = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(5.)
            .with_child(icon_element(
                Icon::Check,
                theme.main_text_color(accent).into(),
                13.,
            ))
            .with_child(inline(
                appearance,
                crate::t!("ssh-profiles-session-forward-port"),
                theme.main_text_color(accent).into(),
            ))
            .finish();
        let add = Hoverable::new(self.mouse("forward-add"), move |_| {
            Container::new(add_label)
                .with_horizontal_padding(12.)
                .with_vertical_padding(6.)
                .with_background(accent)
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
                .finish()
        })
        .with_cursor(Cursor::PointingHand)
        .on_click(|ctx, _, _| ctx.dispatch_typed_action(Action::AddForward))
        .finish();
        column.add_child(
            Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(kinds.finish())
                .with_child(add)
                .finish(),
        );

        let panel = ConstrainedBox::new(
            Container::new(column.finish())
                .with_uniform_padding(14.)
                .with_background(theme.surface_2())
                .with_border(Border::all(1.).with_border_fill(theme.outline()))
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
                .finish(),
        )
        .with_width(POPOVER_WIDTH)
        .finish();
        Dismiss::new(panel)
            .on_dismiss(|ctx, _| ctx.dispatch_typed_action(Action::ClosePorts))
            .finish()
    }
}

impl SshSessionToolbar {
    /// A small button with an icon and a tooltip, as the rows of forwarded ports have.
    fn row_button(
        &self,
        appearance: &Appearance,
        key: String,
        icon: Icon,
        tooltip: String,
        action: Action,
    ) -> Box<dyn Element> {
        let tooltip = appearance.ui_builder().tool_tip(tooltip).build().finish();
        ConstrainedBox::new(
            icon_button(appearance, icon, false, self.mouse(key))
                .with_tooltip(move || tooltip)
                .build()
                .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
                .with_cursor(Cursor::PointingHand)
                .finish(),
        )
        .with_width(ROW_BUTTON_SIZE)
        .with_height(ROW_BUTTON_SIZE)
        .finish()
    }

    /// A button of a question or a form, with a text label.
    fn text_button(
        &self,
        appearance: &Appearance,
        key: &str,
        variant: ButtonVariant,
        label: String,
        action: Action,
    ) -> Box<dyn Element> {
        appearance
            .ui_builder()
            .button(variant, self.mouse(key))
            .with_text_label(label)
            .build()
            .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
            .with_cursor(Cursor::PointingHand)
            .finish()
    }

    /// One zmx session of the list: its name, whether this tab is in it, its details on a
    /// second line, and the buttons that act on it while the pointer is on the row. A click
    /// on the row moves this tab to it.
    fn render_zmx_session(
        &self,
        appearance: &Appearance,
        host: &ZmxHost,
        session: &SessionInfo,
        own: Option<&str>,
        busy: bool,
        now: i64,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let name = session.name.clone();
        let is_own = own == Some(name.as_str());
        let mut title = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_child(icon_element(
                Icon::LayersThree01,
                main_color(appearance),
                13.,
            ))
            .with_child(
                Shrinkable::new(
                    1.,
                    Text::new_inline(
                        name.clone(),
                        appearance.ui_font_family(),
                        appearance.ui_font_size(),
                    )
                    .with_color(main_color(appearance))
                    .with_style(Properties::default().weight(Weight::Bold))
                    .with_clip(ClipConfig::ellipsis())
                    .finish(),
                )
                .finish(),
            );
        if is_own {
            title.add_child(badge(
                appearance,
                crate::t!("ssh-profiles-zmx-this-tab"),
                theme.main_text_color(theme.surface_2()).into(),
            ));
        }
        let mouse_key = format!("zmx-detail-{name}");
        let details = zmx_view::render_details(
            zmx_view::details(session, now, None),
            |kind| self.mouse(format!("{mouse_key}-{kind:?}")),
            appearance,
        );
        let texts = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(4.)
            .with_child(title.finish())
            .with_child(details)
            .finish();

        // The other clients are this tab's company; detaching them keeps this tab.
        let others = session
            .clients
            .unwrap_or_default()
            .saturating_sub(u32::from(is_own));
        let mut buttons = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(2.);
        if busy {
            buttons.add_child(icon_element(Icon::Loading, sub_color(appearance), 14.));
        } else {
            if !is_own && session.error.is_none() {
                buttons.add_child(self.row_button(
                    appearance,
                    format!("zmx-switch-{name}"),
                    Icon::SwitchHorizontal01,
                    crate::t!("ssh-profiles-zmx-switch"),
                    Action::SwitchZmx(host.clone(), name.clone()),
                ));
            }
            if session.error.is_none() {
                buttons.add_child(self.row_button(
                    appearance,
                    format!("zmx-open-{name}"),
                    Icon::LinkExternal,
                    crate::t!("ssh-profiles-zmx-open-in-new-tab"),
                    Action::OpenZmxInNewTab(host.clone(), name.clone()),
                ));
            }
            if others > 0 {
                buttons.add_child(self.row_button(
                    appearance,
                    format!("zmx-detach-{name}"),
                    Icon::LogOut,
                    crate::t!("ssh-profiles-zmx-detach-others"),
                    Action::DetachZmx(host.clone(), name.clone()),
                ));
            }
            buttons.add_child(self.row_button(
                appearance,
                format!("zmx-kill-{name}"),
                Icon::Trash,
                crate::t!("ssh-profiles-zmx-kill"),
                Action::AskKillZmx(host.clone(), name.clone()),
            ));
        }
        let buttons = buttons.finish();
        let asked = self
            .zmx_kill_asked
            .as_ref()
            .is_some_and(|(on, asked)| on == host && *asked == name);
        let mut buttons = Some(buttons);
        let mut texts = Some(texts);
        let hovered_background = internal_colors::fg_overlay_1(theme);
        let marked_background = internal_colors::fg_overlay_2(theme);
        let row = Hoverable::new(self.mouse(format!("zmx-row-{name}")), move |mouse| {
            let mut row = Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(8.);
            if let Some(texts) = texts.take() {
                row.add_child(Shrinkable::new(1., texts).finish());
            }
            // The buttons stay while a change is under way or its end is asked about.
            if (mouse.is_hovered() || busy || asked)
                && let Some(buttons) = buttons.take()
            {
                row.add_child(buttons);
            }
            let mut container = Container::new(row.finish())
                .with_horizontal_padding(8.)
                .with_vertical_padding(6.)
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)));
            if is_own || asked {
                container = container.with_background(marked_background);
            } else if mouse.is_hovered() {
                container = container.with_background(hovered_background);
            }
            container.finish()
        })
        .with_defer_events_to_children();
        // Saved for the tests, which point at a row by its position.
        let position = format!("ssh_toolbar_zmx_row_{name}");
        let row = if is_own {
            SavePosition::new(row.finish(), &position).finish()
        } else {
            let target = (host.clone(), name.clone());
            let clickable = row
                .with_cursor(Cursor::PointingHand)
                .on_click(move |ctx, _, _| {
                    let (host, name) = target.clone();
                    ctx.dispatch_typed_action(Action::SwitchZmx(host, name))
                })
                .finish();
            SavePosition::new(clickable, &position).finish()
        };
        if !asked {
            return row;
        }
        let question = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(8.)
            .with_child(
                Text::new(
                    crate::t!("ssh-profiles-zmx-kill-question", name = name.clone()),
                    appearance.ui_font_family(),
                    appearance.ui_font_size(),
                )
                .with_color(main_color(appearance))
                .finish(),
            )
            .with_child(
                Flex::row()
                    .with_main_axis_size(MainAxisSize::Max)
                    .with_main_axis_alignment(MainAxisAlignment::End)
                    .with_spacing(8.)
                    .with_child(self.text_button(
                        appearance,
                        "zmx-kill-cancel",
                        ButtonVariant::Secondary,
                        crate::t!("ssh-profiles-zmx-cancel"),
                        Action::CancelKillZmx,
                    ))
                    .with_child(self.text_button(
                        appearance,
                        "zmx-kill-confirm",
                        ButtonVariant::Error,
                        crate::t!("ssh-profiles-zmx-kill"),
                        Action::KillZmx(host.clone(), name.clone()),
                    ))
                    .finish(),
            )
            .finish();
        Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(6.)
            .with_child(row)
            .with_child(
                Container::new(question)
                    .with_uniform_padding(10.)
                    .with_border(Border::all(1.).with_border_fill(theme.outline()))
                    .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
                    .finish(),
            )
            .finish()
    }

    /// The host's zmx sessions, and the field that creates one.
    fn render_zmx(&self, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
        let theme = appearance.theme();
        let Some(host) = self.zmx_host(app) else {
            return Empty::new().finish();
        };
        let state = ZmxSessions::as_ref(app)
            .state(&host)
            .cloned()
            .unwrap_or_default();
        let own = self.own_zmx_session(&host, app);
        let heading = |text: String| {
            Text::new_inline(
                text,
                appearance.ui_font_family(),
                appearance.ui_font_subheading(),
            )
            .with_color(main_color(appearance))
            .with_style(Properties::default().weight(Weight::Bold))
            .finish()
        };
        let message = |text: String, color: ColorU| {
            Text::new(text, appearance.ui_font_family(), appearance.ui_font_size())
                .with_color(color)
                .finish()
        };

        let refresh = if state.refreshing {
            ConstrainedBox::new(icon_element(Icon::Loading, sub_color(appearance), 14.))
                .with_width(ROW_BUTTON_SIZE)
                .with_height(ROW_BUTTON_SIZE)
                .finish()
        } else {
            self.row_button(
                appearance,
                "zmx-refresh".to_string(),
                Icon::Refresh,
                crate::t!("ssh-profiles-zmx-refresh"),
                Action::RefreshZmx,
            )
        };
        let mut title = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_child(heading(crate::t!("ssh-profiles-zmx-heading")));
        if let Some(name) = self.zmx_host_name(&host, app) {
            title.add_child(
                Shrinkable::new(1., badge(appearance, name, sub_color(appearance))).finish(),
            );
        }
        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(10.)
            .with_child(
                Flex::row()
                    .with_main_axis_size(MainAxisSize::Max)
                    .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(Shrinkable::new(1., title.finish()).finish())
                    .with_child(refresh)
                    .finish(),
            );
        if let Some(failure) = &state.failure {
            column.add_child(message(failure.clone(), theme.ui_error_color()));
        }
        match &state.listing {
            ZmxListing::Loading => column.add_child(message(
                crate::t!("ssh-profiles-zmx-loading"),
                sub_color(appearance),
            )),
            ZmxListing::Failed(error) => {
                column.add_child(message(error.clone(), theme.ui_error_color()))
            }
            ZmxListing::Loaded(sessions) if sessions.is_empty() => column.add_child(message(
                crate::t!("ssh-profiles-zmx-empty"),
                sub_color(appearance),
            )),
            ZmxListing::Loaded(sessions) => {
                let now = zmx_view::now();
                let mut list = Flex::column()
                    .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                    .with_spacing(2.);
                for session in sessions {
                    let busy = state.busy.contains(&session.name);
                    list.add_child(self.render_zmx_session(
                        appearance,
                        &host,
                        session,
                        own.as_deref(),
                        busy,
                        now,
                    ));
                }
                column.add_child(
                    ConstrainedBox::new(
                        ClippedScrollable::vertical(
                            self.zmx_scroll.clone(),
                            list.finish(),
                            ScrollbarWidth::Custom(4.),
                            theme.nonactive_ui_detail().into(),
                            theme.active_ui_detail().into(),
                            ElementFill::None,
                        )
                        .with_overlayed_scrollbar()
                        .finish(),
                    )
                    .with_max_height(ZMX_LIST_MAX_HEIGHT)
                    .finish(),
                );
            }
        }

        column.add_child(heading(crate::t!("ssh-profiles-zmx-new-session")));
        let accent = theme.accent();
        let create_label = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(5.)
            .with_child(icon_element(
                Icon::Plus,
                theme.main_text_color(accent).into(),
                13.,
            ))
            .with_child(inline(
                appearance,
                crate::t!("ssh-profiles-zmx-create"),
                theme.main_text_color(accent).into(),
            ))
            .finish();
        let create = Hoverable::new(self.mouse("zmx-create"), move |_| {
            Container::new(create_label)
                .with_horizontal_padding(12.)
                .with_vertical_padding(6.)
                .with_background(accent)
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
                .finish()
        })
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(Action::CreateZmx(host.clone())))
        .finish();
        let mut styles = widgets::input_styles(theme, false);
        if self.zmx_name_tried {
            styles.border_color = Some(theme.ui_error_color().into());
        }
        let field = appearance
            .ui_builder()
            .text_input(self.zmx_name_editor.clone())
            .with_style(styles)
            .build()
            .finish();
        column.add_child(
            Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(8.)
                .with_child(Shrinkable::new(1., field).finish())
                .with_child(create)
                .finish(),
        );
        if self.zmx_name_tried {
            column.add_child(
                Text::new(
                    crate::t!("ssh-profiles-zmx-invalid-name"),
                    appearance.ui_font_family(),
                    appearance.ui_font_footnote(),
                )
                .with_color(theme.ui_error_color())
                .finish(),
            );
        }

        let panel = ConstrainedBox::new(
            Container::new(column.finish())
                .with_uniform_padding(14.)
                .with_background(theme.surface_2())
                .with_border(Border::all(1.).with_border_fill(theme.outline()))
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
                .finish(),
        )
        .with_width(POPOVER_WIDTH)
        .finish();
        Dismiss::new(panel)
            .on_dismiss(|ctx, _| ctx.dispatch_typed_action(Action::CloseZmx))
            .finish()
    }
}

impl View for SshSessionToolbar {
    fn ui_name() -> &'static str {
        "SshSessionToolbar"
    }

    fn on_window_transferred(
        &mut self,
        _source_window_id: WindowId,
        target_window_id: WindowId,
        _ctx: &mut ViewContext<Self>,
    ) {
        self.window_id = target_window_id;
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let Some(session) = SshSessions::as_ref(app).session(self.terminal_id) else {
            return Empty::new().finish();
        };
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let notices = self.render_notices(appearance, session);
        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(6.)
            .with_child(self.render_bar(appearance, session));
        // What the session has to say keeps the toolbar in view, as does a list or a menu of
        // its own that is open.
        let stays = self.ports_open || self.zmx_open || self.more_open || !notices.is_empty();
        column.add_children(notices);
        let bar = Container::new(column.finish())
            .with_horizontal_padding(12.)
            .with_vertical_padding(6.)
            .with_background(theme.surface_2())
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish();
        let revealed = if Self::is_pinned(app) {
            bar
        } else {
            let (terminal_id, window_id) = (self.terminal_id, self.window_id);
            ToolbarReveal::new(
                bar,
                self.reveal_handle.clone(),
                stays || self.reveal.is_revealed(),
                *SshSettings::as_ref(app).animate_session_toolbar,
                move |app| Self::in_focused_pane(terminal_id, app),
                |ctx, inside| ctx.dispatch_typed_action(Action::PointerOver(inside)),
            )
            .with_tab_bar(
                move |app| Self::tab_bar_is_shown(window_id, app),
                self.is_revealed(),
                |ctx| ctx.dispatch_typed_action(Action::TabBarHoldChanged),
            )
            .finish()
        };

        let mut stack = Stack::new().with_child(revealed);
        let popover = if self.more_open {
            Some(ChildView::new(&self.more_menu).finish())
        } else if session.state() != SessionState::Open {
            None
        } else if self.ports_open {
            Some(self.render_ports(appearance, app))
        } else if self.zmx_open {
            Some(self.render_zmx(appearance, app))
        } else {
            None
        };
        if let Some(popover) = popover {
            stack.add_positioned_overlay_child(
                popover,
                OffsetPositioning::offset_from_parent(
                    vec2f(-12., 4.),
                    ParentOffsetBounds::WindowByPosition,
                    ParentAnchor::BottomRight,
                    ChildAnchor::TopRight,
                ),
            );
        }
        let content = stack.finish();
        if !takes_keys(session) {
            return content;
        }
        // Any key connects again, in the terminal the user is in; while the session waits
        // to connect again by itself, ctrl-c stops it instead.
        let terminal_id = self.terminal_id;
        let window_id = self.window_id;
        let waits_for_retry = session.waits_for_retry();
        EventHandler::new(content)
            .on_keydown(move |ctx, app, keystroke| {
                if app.check_view_or_child_focused(window_id, &terminal_id) {
                    let stops = keystroke.ctrl && keystroke.key == "c";
                    ctx.dispatch_typed_action(if waits_for_retry && stops {
                        Action::InterruptPressed
                    } else {
                        Action::KeyPressed
                    });
                    DispatchEventResult::StopPropagation
                } else {
                    DispatchEventResult::PropagateToParent
                }
            })
            .finish()
    }
}

impl TypedActionView for SshSessionToolbar {
    type Action = SshSessionToolbarAction;

    fn handle_action(&mut self, action: &Action, ctx: &mut ViewContext<Self>) {
        let id = self.terminal_id;
        match action {
            Action::Reconnect => {
                self.more_open = false;
                self.end_connection(EndingAction::Reconnect, ctx);
            }
            Action::Disconnect => {
                self.more_open = false;
                self.end_connection(EndingAction::Disconnect, ctx);
            }
            Action::KeyPressed => {
                SshSessions::handle(ctx).update(ctx, |sessions, ctx| sessions.key_pressed(id, ctx));
            }
            Action::InterruptPressed => self.interrupt_pressed(ctx),
            Action::StopReconnecting => {
                SshSessions::handle(ctx).update(ctx, |sessions, ctx| sessions.disconnect(id, ctx));
                // Found by its window: the session of a typed ssh may be over by now.
                give_keys_to_terminal(self.window_id, id, ctx);
            }
            Action::OpenSftp => {
                if let Some(profile) = SshSessions::as_ref(ctx).profile(id, ctx) {
                    ctx.dispatch_typed_action(&WorkspaceAction::OpenSshProfileSftp(Box::new(
                        profile,
                    )));
                }
            }
            Action::TogglePorts => {
                if self.ports_open {
                    self.close_ports(ctx);
                } else {
                    self.zmx_open = false;
                    self.more_open = false;
                    self.ports_open = true;
                    ctx.focus(&self.editors[&PortField::Host]);
                }
            }
            Action::ClosePorts => self.close_ports(ctx),
            Action::ToggleMore => {
                if self.more_open {
                    self.close_more(ctx);
                } else {
                    self.open_more(ctx);
                }
            }
            Action::PointerOver(inside) => self.pointer_over(*inside, ctx),
            Action::TabBarHoldChanged => self.update_tab_bar(ctx),
            Action::ToggleZmx => {
                if self.zmx_open {
                    self.close_zmx(ctx);
                } else {
                    self.ports_open = false;
                    self.more_open = false;
                    self.zmx_open = true;
                    self.zmx_kill_asked = None;
                    self.refresh_zmx(ctx);
                    // Typing names a new session; Escape closes the list.
                    ctx.focus(&self.zmx_name_editor);
                }
            }
            Action::CloseZmx => self.close_zmx(ctx),
            Action::RefreshZmx => self.refresh_zmx(ctx),
            Action::SwitchZmx(host, name) => {
                self.switch_zmx(host, name, ctx);
            }
            Action::OpenZmxInNewTab(host, name) => {
                self.open_zmx_in_new_tab(host, name, ctx);
                self.close_zmx(ctx);
            }
            Action::AskKillZmx(host, name) => {
                self.zmx_kill_asked = Some((host.clone(), name.clone()));
            }
            Action::CancelKillZmx => self.zmx_kill_asked = None,
            Action::KillZmx(host, name) => {
                self.zmx_kill_asked = None;
                if let Some(route) = self.zmx_route(host, ctx) {
                    ZmxSessions::handle(ctx).update(ctx, |sessions, ctx| {
                        sessions.kill(host.clone(), route, name, ctx)
                    });
                }
            }
            Action::DetachZmx(host, name) => {
                if let Some(route) = self.zmx_route(host, ctx) {
                    ZmxSessions::handle(ctx).update(ctx, |sessions, ctx| {
                        sessions.detach(host.clone(), route, name, ctx)
                    });
                }
            }
            Action::CreateZmx(host) => self.create_zmx(host, ctx),
            Action::SetForwardKind(kind) => self.forward.kind = *kind,
            Action::AddForward => self.add_forward(ctx),
            Action::RemoveForward(index) => self.remove_forward(*index, ctx),
        }
        ctx.notify();
    }
}

#[cfg(test)]
#[path = "session_toolbar_tests.rs"]
mod tests;

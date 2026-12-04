// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The toolbar at the top of a terminal that runs an SSH profile's session, as Tabby shows
//! it on an SSH tab: whether the session is open, where it leads, and Reconnect, SFTP and
//! Ports, the last with the list of forwarded ports and the form that adds one. It comes
//! forward when the pointer is over the top of the terminal, stays when pinned, and shows
//! what became of a session that ended, with the offer to connect again at the next key, or
//! the wait before it connects again by itself after the connection was lost.

use std::cell::RefCell;
use std::collections::HashMap;

use pathfinder_geometry::vector::vec2f;
use warp_core::ui::theme::color::internal_colors;
use warpui::color::ColorU;
use warpui::elements::{
    Border, ChildAnchor, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Dismiss,
    DispatchEventResult, Element, Empty, EventHandler, Flex, Hoverable, MainAxisAlignment,
    MainAxisSize, MouseStateHandle, OffsetPositioning, ParentAnchor, ParentElement,
    ParentOffsetBounds, Radius, Shrinkable, Stack, Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::platform::Cursor;
use warpui::ui_components::components::UiComponent;
use warpui::{
    AppContext, Entity, EntityId, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle,
    WindowId,
};
use zap_ng_ssh_manager::profiles::{
    ForwardField, ForwardFields, ForwardType, ForwardedPort, SessionState,
};

use super::session::{SshSessions, SshSessionsEvent, TrackedSession};
use super::widgets;
use crate::appearance::Appearance;
use crate::editor::{
    EditorView, Event as EditorEvent, SingleLineEditorOptions, TextColors, TextOptions,
};
use crate::ui_components::buttons::icon_button;
use crate::ui_components::icons::Icon;
use crate::workspace::WorkspaceAction;

/// The height of the strip at the top of the terminal that brings the toolbar forward.
const REVEAL_STRIP_HEIGHT: f32 = 8.;
const POPOVER_WIDTH: f32 = 460.;
const PORT_WIDTH: f32 = 84.;

/// A field of the form for a new forward.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PortField {
    Host,
    Port,
    TargetAddress,
    TargetPort,
    Description,
}

const PORT_FIELDS: [PortField; 5] = [
    PortField::Host,
    PortField::Port,
    PortField::TargetAddress,
    PortField::TargetPort,
    PortField::Description,
];

#[derive(Clone, Debug, PartialEq)]
pub enum SshSessionToolbarAction {
    Reconnect,
    OpenSftp,
    TogglePorts,
    ClosePorts,
    TogglePin,
    /// A key was pressed while the session offers to connect again, or waits to.
    KeyPressed,
    /// Stop connecting again after the connection was lost.
    StopReconnecting,
    SetForwardKind(ForwardType),
    AddForward,
    RemoveForward(usize),
}

use SshSessionToolbarAction as Action;

pub struct SshSessionToolbar {
    /// The terminal the toolbar belongs to.
    terminal_id: EntityId,
    window_id: WindowId,
    pinned: bool,
    ports_open: bool,
    /// The forward being typed. It stays while the tab lives, also with the list closed.
    forward: ForwardFields,
    /// Whether adding was tried with the form as it is, so that its errors show.
    forward_tried: bool,
    editors: HashMap<PortField, ViewHandle<EditorView>>,
    /// Whether the session took the terminal's keys (offering to reconnect, or waiting
    /// to) when it was last looked at.
    took_keys: bool,
    /// Created on first use from `render`, kept so that a hover outlives its frame.
    mouse_states: RefCell<HashMap<String, MouseStateHandle>>,
}

impl Entity for SshSessionToolbar {
    type Event = ();
}

fn field_text(fields: &ForwardFields, field: PortField) -> &str {
    match field {
        PortField::Host => &fields.host,
        PortField::Port => &fields.port,
        PortField::TargetAddress => &fields.target_address,
        PortField::TargetPort => &fields.target_port,
        PortField::Description => &fields.description,
    }
}

fn set_field_text(fields: &mut ForwardFields, field: PortField, text: String) {
    match field {
        PortField::Host => fields.host = text,
        PortField::Port => fields.port = text,
        PortField::TargetAddress => fields.target_address = text,
        PortField::TargetPort => fields.target_port = text,
        PortField::Description => fields.description = text,
    }
}

fn kind_label(kind: ForwardType) -> String {
    match kind {
        ForwardType::Local => crate::t!("ssh-profiles-session-forward-local"),
        ForwardType::Remote => crate::t!("ssh-profiles-session-forward-remote"),
        ForwardType::Dynamic => crate::t!("ssh-profiles-session-forward-dynamic"),
    }
}

/// Where a forward listens and where it leads, without its type: `host:port → host:port`,
/// and for a dynamic one what stands in for the target.
fn forward_route(forward: &ForwardedPort) -> String {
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

fn text_options(appearance: &Appearance) -> TextOptions {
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
        ctx.subscribe_to_model(&SshSessions::handle(ctx), move |me, _, event, ctx| {
            let SshSessionsEvent::Changed(id) = event;
            if *id == me.terminal_id {
                me.on_session_changed(ctx);
            }
        });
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
        Self {
            terminal_id,
            window_id: ctx.window_id(),
            pinned: false,
            ports_open: false,
            forward,
            forward_tried: false,
            editors,
            took_keys: false,
            mouse_states: RefCell::new(HashMap::new()),
        }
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
        }
        let terminal_has_focus = ctx.check_view_or_child_focused(self.window_id, &self.terminal_id);
        if offers && !self.took_keys && terminal_has_focus {
            ctx.focus_self();
        } else if !offers && self.took_keys && ctx.is_self_focused() {
            self.focus_terminal(ctx);
        }
        self.took_keys = offers;
        ctx.notify();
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
            .with_spacing(4.)
            .with_child(self.tool_button(
                appearance,
                "reconnect",
                Icon::RefreshCcw,
                crate::t!("ssh-profiles-session-reconnect"),
                false,
                Action::Reconnect,
            ));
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
        }
        let (pin_icon, pin_label) = if self.pinned {
            (
                Icon::PinFilledDiagonal,
                crate::t!("ssh-profiles-session-unpin"),
            )
        } else {
            (Icon::Pin, crate::t!("ssh-profiles-session-pin"))
        };
        let pin_tooltip = appearance.ui_builder().tool_tip(pin_label).build().finish();
        buttons.add_child(
            ConstrainedBox::new(
                icon_button(appearance, pin_icon, self.pinned, self.mouse("pin"))
                    .with_tooltip(move || pin_tooltip)
                    .build()
                    .on_click(|ctx, _, _| ctx.dispatch_typed_action(Action::TogglePin))
                    .with_cursor(Cursor::PointingHand)
                    .finish(),
            )
            .with_width(24.)
            .with_height(24.)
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
        let mut remove = Some(remove);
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
        let forwards = SshSessions::as_ref(app).forwards(self.terminal_id);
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
                column.add_child(self.render_forward(appearance, index, forward));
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
        // What the session has to say keeps the toolbar in view, as does a list of ports
        // that is open.
        let stays = self.pinned || self.ports_open || !notices.is_empty();
        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(6.)
            .with_child(self.render_bar(appearance, session));
        column.add_children(notices);
        let bar = Container::new(column.finish())
            .with_horizontal_padding(12.)
            .with_vertical_padding(6.)
            .with_background(theme.surface_2())
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish();
        let mut bar = Some(bar);
        let revealed = Hoverable::new(self.mouse("bar"), move |mouse| {
            match bar.take() {
                Some(bar) if stays || mouse.is_hovered() => bar,
                // Out of view, a strip at the top of the terminal waits for the pointer.
                _ => Flex::row()
                    .with_main_axis_size(MainAxisSize::Max)
                    .with_child(
                        ConstrainedBox::new(Empty::new().finish())
                            .with_height(REVEAL_STRIP_HEIGHT)
                            .finish(),
                    )
                    .finish(),
            }
        })
        .finish();

        let mut stack = Stack::new().with_child(revealed);
        if self.ports_open && session.state() == SessionState::Open {
            stack.add_positioned_overlay_child(
                self.render_ports(appearance, app),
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
        // to connect again by itself, Esc or ctrl-c stops it instead.
        let terminal_id = self.terminal_id;
        let window_id = self.window_id;
        let waits_for_retry = session.waits_for_retry();
        EventHandler::new(content)
            .on_keydown(move |ctx, app, keystroke| {
                if app.check_view_or_child_focused(window_id, &terminal_id) {
                    let stops = keystroke.is_unmodified_key("escape")
                        || (keystroke.ctrl && keystroke.key == "c");
                    ctx.dispatch_typed_action(if waits_for_retry && stops {
                        Action::StopReconnecting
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
                SshSessions::handle(ctx).update(ctx, |sessions, ctx| sessions.reconnect(id, ctx));
                self.focus_terminal(ctx);
            }
            Action::KeyPressed => {
                SshSessions::handle(ctx).update(ctx, |sessions, ctx| sessions.key_pressed(id, ctx));
            }
            Action::StopReconnecting => {
                SshSessions::handle(ctx)
                    .update(ctx, |sessions, ctx| sessions.cancel_reconnect(id, ctx));
                self.focus_terminal(ctx);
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
                    self.ports_open = true;
                    ctx.focus(&self.editors[&PortField::Host]);
                }
            }
            Action::ClosePorts => self.close_ports(ctx),
            Action::TogglePin => self.pinned = !self.pinned,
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

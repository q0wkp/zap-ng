// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The port forwarding panel of the left panel: every port the program forwards. First the
//! program's own forwards, which belong to no tab and outlive the tabs, each with where it
//! stands and, opened, its error and what its ssh printed; then the ports each tab's SSH
//! connection forwards, which end with their tab and can be made the program's. A form at
//! the top makes a new forward of the program's.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::color::internal_colors;
use warpui::elements::{
    ClippedScrollStateHandle, ClippedScrollable, ConstrainedBox, Container, CornerRadius,
    CrossAxisAlignment, Element, Fill as ElementFill, Flex, Hoverable, MainAxisAlignment,
    MainAxisSize, MouseStateHandle, ParentElement, Radius, ScrollbarWidth, Shrinkable, Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::platform::Cursor;
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::UiComponent;
use warpui::{
    AppContext, Entity, EntityId, FocusContext, SingletonEntity, TypedActionView, View,
    ViewContext, ViewHandle,
};
use zap_ng_ssh_manager::profiles::{
    AppForward, ForwardField, ForwardFields, ForwardHost, ForwardType, ForwardedPort, Profile,
};

use super::port_forward_widgets::{self as pw, PortForwardAction as Action};
use super::port_forwards::{Entry, PortForwards, PortForwardsEvent};
use super::session::{SshSessions, SshSessionsEvent};
use super::session_toolbar::{
    PORT_FIELDS, PortField, field_text, forward_route, kind_label, set_field_text, text_options,
};
use super::{SshProfiles, widgets};
use crate::editor::{EditorView, Event as EditorEvent, SingleLineEditorOptions};
use crate::workspace::WorkspaceAction;

const PANEL_PADDING: f32 = 8.;
const PORT_WIDTH: f32 = 64.;
/// The most profiles the form offers under its host field.
const SUGGESTIONS: usize = 6;

pub struct PortForwardsPanel {
    /// The forwards whose details are open.
    open: HashSet<String>,
    new_open: bool,
    /// The forward being typed in the form.
    forward: ForwardFields,
    /// Whether creating was tried with the form as it is, so that its errors show.
    tried: bool,
    editors: HashMap<PortField, ViewHandle<EditorView>>,
    host_editor: ViewHandle<EditorView>,
    host: String,
    /// The profile picked for the new forward, while the host field still holds its name.
    picked: Option<Profile>,
    scroll: ClippedScrollStateHandle,
    log_scrolls: RefCell<HashMap<String, ClippedScrollStateHandle>>,
    mouse_states: RefCell<HashMap<String, MouseStateHandle>>,
}

impl Entity for PortForwardsPanel {
    type Event = ();
}

fn single_line(ctx: &mut ViewContext<EditorView>) -> EditorView {
    let options = SingleLineEditorOptions {
        clear_selections_on_blur: true,
        text: text_options(Appearance::as_ref(ctx)),
        ..Default::default()
    };
    EditorView::single_line(options, ctx)
}

impl PortForwardsPanel {
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        ctx.subscribe_to_model(&PortForwards::handle(ctx), |me, _, event, ctx| {
            let PortForwardsEvent::Changed(id) = event;
            if me.open.contains(id) {
                pw::follow_log(&me.log_scroll(id));
            }
            ctx.notify();
        });
        ctx.subscribe_to_model(&SshSessions::handle(ctx), |_, _, event, ctx| {
            if matches!(event, SshSessionsEvent::Changed(_)) {
                ctx.notify();
            }
        });
        let forward = ForwardFields::default();
        let editors = PORT_FIELDS
            .into_iter()
            .map(|field| {
                let text = field_text(&forward, field).to_string();
                let editor = ctx.add_typed_action_view(move |ctx| {
                    let mut editor = single_line(ctx);
                    if field == PortField::Description {
                        editor.set_placeholder_text(
                            crate::t!("ssh-profiles-session-forward-description"),
                            ctx,
                        );
                    }
                    editor.set_buffer_text(&text, ctx);
                    editor
                });
                ctx.subscribe_to_view(&editor, move |me, _, event, ctx| {
                    me.on_field_event(field, event, ctx);
                });
                (field, editor)
            })
            .collect();
        let host_editor = ctx.add_typed_action_view(|ctx| {
            let mut editor = single_line(ctx);
            editor.set_placeholder_text(crate::t!("port-forwards-new-host-placeholder"), ctx);
            editor
        });
        ctx.subscribe_to_view(&host_editor, |me, _, event, ctx| match event {
            EditorEvent::Edited(_) => {
                let text = me.host_editor.as_ref(ctx).buffer_text(ctx);
                if text != me.host {
                    if me.picked.as_ref().is_some_and(|picked| picked.name != text) {
                        me.picked = None;
                    }
                    me.host = text;
                    ctx.notify();
                }
            }
            EditorEvent::Enter => me.create(ctx),
            EditorEvent::Escape => me.close_new(ctx),
            _ => {}
        });
        Self {
            open: HashSet::new(),
            new_open: false,
            forward,
            tried: false,
            editors,
            host_editor,
            host: String::new(),
            picked: None,
            scroll: ClippedScrollStateHandle::default(),
            log_scrolls: RefCell::new(HashMap::new()),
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

    fn log_scroll(&self, id: &str) -> ClippedScrollStateHandle {
        self.log_scrolls
            .borrow_mut()
            .entry(id.to_string())
            .or_default()
            .clone()
    }

    fn on_field_event(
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
            EditorEvent::Enter => self.create(ctx),
            EditorEvent::Escape => self.close_new(ctx),
            _ => {}
        }
    }

    fn close_new(&mut self, ctx: &mut ViewContext<Self>) {
        if self.new_open {
            self.new_open = false;
            ctx.notify();
        }
    }

    fn clear_form(&mut self, ctx: &mut ViewContext<Self>) {
        self.forward = ForwardFields::default();
        self.tried = false;
        self.picked = None;
        self.host.clear();
        for field in PORT_FIELDS {
            let text = field_text(&self.forward, field).to_string();
            self.editors[&field].update(ctx, |editor, ctx| editor.set_buffer_text(&text, ctx));
        }
        self.host_editor
            .update(ctx, |editor, ctx| editor.set_buffer_text("", ctx));
    }

    /// The profile the host field names: the one picked, or a profile of that name.
    fn chosen_profile(&self, app: &AppContext) -> Option<Profile> {
        if let Some(picked) = &self.picked {
            return Some(picked.clone());
        }
        let host = self.host.trim();
        let profiles = SshProfiles::as_ref(app);
        profiles
            .document()
            .all_profiles(profiles.builtins())
            .into_iter()
            .find(|profile| profile.name == host)
    }

    /// The profiles whose name or host holds what the host field holds.
    fn suggestions(&self, app: &AppContext) -> Vec<Profile> {
        let query = self.host.trim().to_lowercase();
        if self.picked.is_some() {
            return Vec::new();
        }
        let profiles = SshProfiles::as_ref(app);
        let document = profiles.document();
        document
            .all_profiles(profiles.builtins())
            .into_iter()
            .filter(|profile| !profile.is_template)
            .filter(|profile| {
                query.is_empty()
                    || profile.name.to_lowercase().contains(&query)
                    || document
                        .resolve(profile)
                        .settings
                        .host
                        .to_lowercase()
                        .contains(&query)
            })
            .take(SUGGESTIONS)
            .collect()
    }

    fn create(&mut self, ctx: &mut ViewContext<Self>) {
        let host = self.host.trim().to_string();
        let port = self.forward.forward();
        let (Some(port), false) = (port, host.is_empty()) else {
            self.tried = true;
            ctx.notify();
            return;
        };
        let profile = self.chosen_profile(ctx);
        PortForwards::handle(ctx).update(ctx, |forwards, ctx| match profile {
            Some(profile) => {
                forwards.add_for_profile(&profile, vec![port], ctx);
            }
            None => {
                let forward = AppForward {
                    id: uuid::Uuid::new_v4().to_string(),
                    host: ForwardHost::Command {
                        options: Vec::new(),
                        destination: host,
                    },
                    ports: vec![port],
                };
                forwards.add(forward, None, ctx);
            }
        });
        self.clear_form(ctx);
        self.new_open = false;
        ctx.notify();
    }

    fn input(
        &self,
        appearance: &Appearance,
        editor: &ViewHandle<EditorView>,
        is_wrong: bool,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let mut styles = widgets::input_styles(theme, false);
        if is_wrong {
            styles.border_color = Some(theme.ui_error_color().into());
        }
        appearance
            .ui_builder()
            .text_input(editor.clone())
            .with_style(styles)
            .build()
            .finish()
    }

    fn heading(appearance: &Appearance, text: String) -> Box<dyn Element> {
        Container::new(
            Text::new_inline(
                text,
                appearance.ui_font_family(),
                appearance.ui_font_footnote(),
            )
            .with_color(pw::sub_color(appearance))
            .with_style(Properties::default().weight(Weight::Bold))
            .finish(),
        )
        .with_padding_top(8.)
        .with_padding_bottom(4.)
        .finish()
    }

    fn pill(&self, appearance: &Appearance, kind: ForwardType) -> Box<dyn Element> {
        let theme = appearance.theme();
        let active = self.forward.kind == kind;
        let (color, background) = if active {
            (theme.main_text_color(theme.accent()), theme.accent())
        } else {
            (theme.sub_text_color(theme.background()), theme.background())
        };
        let hovered = internal_colors::fg_overlay_3(theme);
        let label = pw::text(appearance, kind_label(kind), color.into());
        Hoverable::new(self.mouse(format!("kind-{kind:?}")), move |mouse| {
            let background = if !active && mouse.is_hovered() {
                hovered
            } else {
                background
            };
            Container::new(label)
                .with_horizontal_padding(10.)
                .with_vertical_padding(4.)
                .with_background(background)
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
                .finish()
        })
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(Action::SetKind(kind)))
        .finish()
    }

    fn button(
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

    /// The form that makes a new forward of the program's.
    fn render_form(&self, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
        let theme = appearance.theme();
        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(8.);
        column.add_child(pw::small(
            appearance,
            crate::t!("port-forwards-new-host"),
            pw::sub_color(appearance),
        ));
        column.add_child(self.input(
            appearance,
            &self.host_editor,
            self.tried && self.host.trim().is_empty(),
        ));
        let suggestions = self.suggestions(app);
        if !suggestions.is_empty() {
            let mut list = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
            for (index, profile) in suggestions.into_iter().enumerate() {
                let name = profile.name.clone();
                let label = pw::text(appearance, name, pw::main_color(appearance));
                let icon = widgets::icon(Icon::Server01, pw::sub_color(appearance).into(), 13.);
                let hovered = widgets::row_background(theme, false, true);
                let row = Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(6.)
                    .with_child(icon)
                    .with_child(Shrinkable::new(1., label).finish())
                    .finish();
                let id = profile.id.clone();
                list.add_child(
                    Hoverable::new(self.mouse(format!("suggestion-{index}")), move |mouse| {
                        let mut container = Container::new(row)
                            .with_horizontal_padding(6.)
                            .with_vertical_padding(3.)
                            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)));
                        if mouse.is_hovered()
                            && let Some(background) = hovered
                        {
                            container = container.with_background(background);
                        }
                        container.finish()
                    })
                    .with_cursor(Cursor::PointingHand)
                    .on_click(move |ctx, _, _| {
                        ctx.dispatch_typed_action(Action::PickProfile(id.clone()))
                    })
                    .finish(),
                );
            }
            column.add_child(list.finish());
        }

        let errors = if self.tried {
            self.forward.errors()
        } else {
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
        let mut kinds = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(4.);
        for kind in [
            ForwardType::Local,
            ForwardType::Remote,
            ForwardType::Dynamic,
        ] {
            kinds.add_child(self.pill(appearance, kind));
        }
        column.add_child(kinds.finish());
        let separator =
            |text: &str| pw::text(appearance, text.to_string(), pw::sub_color(appearance));
        let narrow = |element: Box<dyn Element>| {
            ConstrainedBox::new(element).with_width(PORT_WIDTH).finish()
        };
        column.add_child(
            Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(4.)
                .with_child(
                    Shrinkable::new(
                        1.,
                        self.input(appearance, &self.editors[&PortField::Host], false),
                    )
                    .finish(),
                )
                .with_child(separator(":"))
                .with_child(narrow(self.input(
                    appearance,
                    &self.editors[&PortField::Port],
                    errors.contains(&ForwardField::Port),
                )))
                .finish(),
        );
        if self.forward.kind != ForwardType::Dynamic {
            column.add_child(
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(4.)
                    .with_child(separator("\u{2192}"))
                    .with_child(
                        Shrinkable::new(
                            1.,
                            self.input(appearance, &self.editors[&PortField::TargetAddress], false),
                        )
                        .finish(),
                    )
                    .with_child(separator(":"))
                    .with_child(narrow(self.input(
                        appearance,
                        &self.editors[&PortField::TargetPort],
                        errors.contains(&ForwardField::TargetPort),
                    )))
                    .finish(),
            );
        }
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
        column.add_child(self.input(appearance, &self.editors[&PortField::Description], false));
        column.add_child(
            Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_main_axis_alignment(MainAxisAlignment::End)
                .with_spacing(6.)
                .with_child(self.button(
                    appearance,
                    "new-cancel",
                    ButtonVariant::Secondary,
                    crate::t!("common-cancel"),
                    Action::ToggleNewForward,
                ))
                .with_child(self.button(
                    appearance,
                    "new-create",
                    ButtonVariant::Accent,
                    crate::t!("port-forwards-new-start"),
                    Action::Create,
                ))
                .finish(),
        );
        Container::new(column.finish())
            .with_uniform_padding(10.)
            .with_background(theme.surface_2())
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
            .with_margin_bottom(8.)
            .finish()
    }

    /// One of the program's forwards: its dot, its title and where it stands, its buttons,
    /// and, opened, its details.
    fn render_entry(
        &self,
        appearance: &Appearance,
        entry: &Entry,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let id = entry.id().to_string();
        let open = self.open.contains(&id);
        let theme = appearance.theme();
        let title = PortForwards::title(&entry.forward, app);
        let color = pw::status_color(&entry.status, appearance);
        let mouse = |key: &str| self.mouse(format!("{id}-{key}"));
        let controls = pw::controls(appearance, entry, &mouse);
        // The title has the row's whole width; the buttons stand beside the status below it.
        let texts = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(2.)
            .with_child(pw::wrapping(appearance, title, pw::main_color(appearance)))
            .with_child(
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(6.)
                    .with_child(
                        Shrinkable::new(
                            1.,
                            pw::small(appearance, pw::status_label(&entry.status), color),
                        )
                        .finish(),
                    )
                    .with_child(controls)
                    .finish(),
            )
            .finish();
        let chevron = widgets::icon(
            if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            },
            pw::sub_color(appearance).into(),
            12.,
        );
        let head = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_child(chevron)
            .with_child(pw::dot(color))
            .with_child(Shrinkable::new(1., texts).finish())
            .finish();
        let hovered = widgets::row_background(theme, false, true);
        let toggle = id.clone();
        let head = Hoverable::new(self.mouse(format!("{id}-row")), move |mouse| {
            let mut container = Container::new(head)
                .with_horizontal_padding(6.)
                .with_vertical_padding(4.)
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)));
            if mouse.is_hovered()
                && let Some(background) = hovered
            {
                container = container.with_background(background);
            }
            container.finish()
        })
        .with_cursor(Cursor::PointingHand)
        .with_defer_events_to_children()
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(Action::ToggleDetails(toggle.clone())))
        .finish();
        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(head);
        if open {
            column.add_child(
                Container::new(pw::details(appearance, entry, self.log_scroll(&id)))
                    .with_padding_left(26.)
                    .with_padding_right(6.)
                    .with_padding_bottom(8.)
                    .finish(),
            );
        }
        column.finish()
    }

    /// The ports one tab's connection forwards, under the tab's name.
    fn render_terminal(
        &self,
        appearance: &Appearance,
        terminal: EntityId,
        name: String,
        forwards: &[ForwardedPort],
        app: &AppContext,
    ) -> Box<dyn Element> {
        let session = SshSessions::as_ref(app).session(terminal);
        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(2.);
        let head = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(6.)
            .with_child(widgets::icon(
                Icon::Terminal,
                pw::sub_color(appearance).into(),
                13.,
            ))
            .with_child(
                Shrinkable::new(1., pw::bold(appearance, name, pw::main_color(appearance)))
                    .finish(),
            )
            .with_child(pw::icon_action(
                appearance,
                self.mouse(format!("tab-{terminal:?}-go")),
                Icon::LinkExternal,
                crate::t!("port-forwards-go-to-tab"),
                Action::FocusTerminal(terminal),
            ))
            .finish();
        column.add_child(
            Container::new(head)
                .with_horizontal_padding(6.)
                .with_vertical_padding(2.)
                .finish(),
        );
        for (index, forward) in forwards.iter().enumerate() {
            let route = format!("{}  {}", kind_label(forward.kind), forward_route(forward));
            let mut row = Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(4.)
                .with_child(
                    Shrinkable::new(1., pw::text(appearance, route, pw::main_color(appearance)))
                        .finish(),
                );
            // Both take the port off the tab's connection.
            if session.is_some_and(|session| session.can_stop_forward(forward)) {
                row.add_child(pw::icon_action(
                    appearance,
                    self.mouse(format!("tab-{terminal:?}-{index}-keep")),
                    Icon::Pin,
                    crate::t!("port-forwards-keep"),
                    Action::KeepTerminalForward { terminal, index },
                ));
                row.add_child(pw::icon_action(
                    appearance,
                    self.mouse(format!("tab-{terminal:?}-{index}-remove")),
                    Icon::Trash,
                    crate::t!("port-forwards-remove"),
                    Action::RemoveTerminalForward { terminal, index },
                ));
            }
            column.add_child(
                Container::new(row.finish())
                    .with_padding_left(25.)
                    .with_padding_right(6.)
                    .finish(),
            );
        }
        column.finish()
    }

    fn render_toolbar(&self, appearance: &Appearance) -> Box<dyn Element> {
        Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(pw::bold(
                appearance,
                crate::t!("port-forwards-title"),
                pw::main_color(appearance),
            ))
            .with_child(pw::icon_action(
                appearance,
                self.mouse("new"),
                Icon::Plus,
                crate::t!("port-forwards-new"),
                Action::ToggleNewForward,
            ))
            .finish()
    }
}

impl View for PortForwardsPanel {
    fn ui_name() -> &'static str {
        "PortForwardsPanel"
    }

    fn on_focus(&mut self, _focus_ctx: &FocusContext, _ctx: &mut ViewContext<Self>) {}

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let entries = PortForwards::as_ref(app).entries();
        let terminals = SshSessions::as_ref(app).terminals_with_forwards();

        let mut list = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
        if self.new_open {
            list.add_child(self.render_form(appearance, app));
        }
        list.add_child(Self::heading(
            appearance,
            crate::t!("port-forwards-app-heading"),
        ));
        if entries.is_empty() {
            list.add_child(
                Container::new(pw::small(
                    appearance,
                    crate::t!("port-forwards-app-empty"),
                    pw::sub_color(appearance),
                ))
                .with_horizontal_padding(6.)
                .finish(),
            );
        }
        for entry in entries {
            list.add_child(self.render_entry(appearance, entry, app));
        }
        list.add_child(Self::heading(
            appearance,
            crate::t!("port-forwards-tab-heading"),
        ));
        if terminals.is_empty() {
            list.add_child(
                Container::new(pw::small(
                    appearance,
                    crate::t!("port-forwards-tab-empty"),
                    pw::sub_color(appearance),
                ))
                .with_horizontal_padding(6.)
                .finish(),
            );
        }
        for (terminal, name, forwards) in &terminals {
            let name = name.clone();
            list.add_child(self.render_terminal(appearance, *terminal, name, forwards, app));
        }
        let list = Container::new(list.finish())
            .with_horizontal_padding(PANEL_PADDING)
            .with_padding_bottom(PANEL_PADDING)
            .finish();
        let scrollable = ClippedScrollable::vertical(
            self.scroll.clone(),
            list,
            ScrollbarWidth::Custom(4.),
            theme.nonactive_ui_detail().into(),
            theme.active_ui_detail().into(),
            ElementFill::None,
        )
        .with_overlayed_scrollbar()
        .finish();
        Flex::column()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(
                Container::new(self.render_toolbar(appearance))
                    .with_uniform_padding(PANEL_PADDING)
                    .finish(),
            )
            .with_child(Shrinkable::new(1., scrollable).finish())
            .finish()
    }
}

impl TypedActionView for PortForwardsPanel {
    type Action = Action;

    fn handle_action(&mut self, action: &Action, ctx: &mut ViewContext<Self>) {
        handle_forward_action(action, ctx);
        match action {
            Action::ToggleDetails(id) => {
                if !self.open.remove(id) {
                    self.open.insert(id.clone());
                    pw::follow_log(&self.log_scroll(id));
                }
            }
            Action::Remove(id) => {
                self.open.remove(id);
            }
            Action::ToggleNewForward => {
                self.new_open = !self.new_open;
                if self.new_open {
                    ctx.focus(&self.host_editor);
                }
            }
            Action::SetKind(kind) => self.forward.kind = *kind,
            Action::PickProfile(id) => {
                if let Some(profile) = SshProfiles::as_ref(ctx).find(id).cloned() {
                    let name = profile.name.clone();
                    self.host = name.clone();
                    self.picked = Some(profile);
                    self.host_editor
                        .update(ctx, |editor, ctx| editor.set_buffer_text(&name, ctx));
                    ctx.focus(&self.editors[&PortField::Port]);
                }
            }
            Action::Create => self.create(ctx),
            _ => {}
        }
        ctx.notify();
    }
}

/// What the panel and a forward's block in a terminal do alike: act on the forward through
/// the model, or on a tab's forward.
pub fn handle_forward_action<V: View>(action: &Action, ctx: &mut ViewContext<V>) {
    let forwards = PortForwards::handle(ctx);
    match action {
        Action::Start(id) => forwards.update(ctx, |model, ctx| model.start(id, ctx)),
        Action::Stop(id) => forwards.update(ctx, |model, ctx| model.stop(id, ctx)),
        Action::Restart(id) => forwards.update(ctx, |model, ctx| model.restart(id, ctx)),
        Action::Remove(id) => forwards.update(ctx, |model, ctx| model.remove(id, ctx)),
        Action::KeepTerminalForward { terminal, index } => {
            let Some(port) = SshSessions::as_ref(ctx)
                .forwards(*terminal)
                .get(*index)
                .cloned()
            else {
                return;
            };
            let terminal = *terminal;
            forwards.update(ctx, |model, ctx| {
                model.keep_terminal_forward(terminal, port, ctx)
            });
        }
        Action::RemoveTerminalForward { terminal, index } => {
            let Some(port) = SshSessions::as_ref(ctx)
                .forwards(*terminal)
                .get(*index)
                .cloned()
            else {
                return;
            };
            let terminal = *terminal;
            SshSessions::handle(ctx).update(ctx, |sessions, ctx| {
                sessions.remove_forward(terminal, port, ctx)
            });
        }
        Action::FocusTerminal(terminal) => {
            ctx.dispatch_typed_action(&WorkspaceAction::FocusTerminalViewInWorkspace {
                terminal_view_id: *terminal,
            });
        }
        _ => {}
    }
}

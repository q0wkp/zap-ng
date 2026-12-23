// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The dialog of the permission setup: a row a permission, with its state and the button that
//! asks for it, centred over the dimmed workspace. While it is open the states are read again
//! every moment, so a permission turned on in System Settings shows here at once.

use std::time::Duration;

use pathfinder_geometry::vector::vec2f;
use settings::Setting as _;
use warp_core::channel::ChannelState;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::Fill;
use warpui::r#async::{SpawnedFutureHandle, Timer};
use warpui::elements::{
    Align, Border, ChildAnchor, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment,
    DropShadow, Expanded, Flex, Hoverable, MainAxisAlignment, MainAxisSize, MouseStateHandle,
    OffsetPositioning, ParentAnchor, ParentElement, ParentOffsetBounds, Radius, Stack, Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::keymap::FixedBinding;
use warpui::notification::RequestPermissionsOutcome;
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::{UiComponent, UiComponentStyles};
use warpui::{AppContext, Element, Entity, SingletonEntity, TypedActionView, View, ViewContext};

use super::permission::{Permission, PermissionStatus, Statuses};
use super::probe;
use crate::ssh_profiles::widgets;
use crate::terminal::session_settings::{
    NotificationsMode, NotificationsSettings, SessionSettings,
};

const DIALOG_WIDTH: f32 = 520.;
const DIALOG_PADDING: f32 = 24.;
const CONTENT_WIDTH: f32 = DIALOG_WIDTH - 2. * DIALOG_PADDING;
const ROW_GAP: f32 = 18.;
const ICON_SIZE: f32 = 20.;
const BUTTON_WIDTH: f32 = 128.;
const BUTTON_HEIGHT: f32 = 28.;
/// How long the dialog waits between two readings of the permissions.
const POLL_INTERVAL: Duration = Duration::from_millis(1500);

pub fn init(app: &mut AppContext) {
    use warpui::keymap::macros::*;

    app.register_fixed_bindings([
        FixedBinding::new(
            "escape",
            PermissionSetupAction::Done,
            id!("PermissionSetupView"),
        ),
        FixedBinding::new(
            "enter",
            PermissionSetupAction::Done,
            id!("PermissionSetupView"),
        ),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionSetupAction {
    /// Asks for the permission, or opens its pane of System Settings.
    TurnOn(Permission),
    /// Closes the dialog.
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionSetupEvent {
    Closed,
}

#[derive(Default)]
struct MouseStates {
    rows: [MouseStateHandle; 5],
    done: MouseStateHandle,
    backdrop: MouseStateHandle,
}

pub struct PermissionSetupView {
    is_open: bool,
    statuses: Statuses,
    /// The permission whose list in System Settings the user was last sent to, for the hint
    /// under its row.
    sent_to_list: Option<Permission>,
    /// The next reading of the permissions, while the dialog is open.
    poll: Option<SpawnedFutureHandle>,
    /// Whether the system has been asked about notifications and has not answered yet.
    notifications_pending: bool,
    mouse_states: MouseStates,
}

impl PermissionSetupView {
    pub fn new(_ctx: &mut ViewContext<Self>) -> Self {
        Self {
            is_open: false,
            statuses: Statuses::default(),
            sent_to_list: None,
            poll: None,
            notifications_pending: false,
            mouse_states: MouseStates::default(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// Shows the dialog and starts reading the permissions.
    pub fn open(&mut self, ctx: &mut ViewContext<Self>) {
        if self.is_open {
            return;
        }
        self.is_open = true;
        self.sent_to_list = None;
        self.check_notifications(ctx);
        self.read_permissions(Duration::ZERO, ctx);
        ctx.notify();
    }

    /// Hides the dialog: it no longer opens by itself.
    fn close(&mut self, ctx: &mut ViewContext<Self>) {
        if !self.is_open {
            return;
        }
        self.is_open = false;
        if let Some(poll) = self.poll.take() {
            poll.abort();
        }
        super::mark_completed(ctx);
        ctx.emit(PermissionSetupEvent::Closed);
        ctx.notify();
    }

    /// Reads the permissions after `delay`, on a background thread, and again and again for as
    /// long as the dialog is open.
    fn read_permissions(&mut self, delay: Duration, ctx: &mut ViewContext<Self>) {
        if let Some(poll) = self.poll.take() {
            poll.abort();
        }
        let local_network = super::local_network_was_asked(ctx);
        let bundle_id = ChannelState::app_id().to_string();
        self.poll = Some(ctx.spawn(
            async move {
                Timer::after(delay).await;
                probe::probe(local_network, &bundle_id)
            },
            |me, statuses, ctx| {
                me.poll = None;
                if !me.is_open {
                    return;
                }
                for permission in Permission::ALL {
                    if permission != Permission::Notifications {
                        me.statuses.set(permission, statuses.get(permission));
                    }
                }
                if !me.statuses.get(Permission::Notifications).is_granted() {
                    me.check_notifications(ctx);
                }
                me.read_permissions(POLL_INTERVAL, ctx);
                ctx.notify();
            },
        ));
    }

    /// Whether ZapNG sends notifications at all: the system is asked about them only then.
    fn notifications_enabled(ctx: &AppContext) -> bool {
        SessionSettings::as_ref(ctx).notifications.value().mode == NotificationsMode::Enabled
    }

    /// Reads whether the system lets ZapNG notify. Asking the system answers at once when the
    /// user has decided before; ZapNG asks it as soon as its notifications are turned on, so
    /// this shows no dialog of the system's unless the user just turned them on here.
    fn check_notifications(&mut self, ctx: &mut ViewContext<Self>) {
        if !Self::notifications_enabled(ctx) {
            self.statuses
                .set(Permission::Notifications, PermissionStatus::NotGranted);
            return;
        }
        if self.notifications_pending {
            return;
        }
        self.notifications_pending = true;
        ctx.request_desktop_notification_permissions(|me, outcome, ctx| {
            me.notifications_pending = false;
            let status = match outcome {
                RequestPermissionsOutcome::Accepted => PermissionStatus::Granted,
                RequestPermissionsOutcome::PermissionsDenied => PermissionStatus::NotGranted,
                RequestPermissionsOutcome::OtherError { .. } => PermissionStatus::Unknown,
            };
            me.statuses.set(Permission::Notifications, status);
            ctx.notify();
        });
    }

    /// Whether the next press of the permission's button asks the system itself, which then
    /// shows its own dialog, rather than opening System Settings.
    fn asks_the_system(permission: Permission, ctx: &AppContext) -> bool {
        match permission {
            Permission::LocalNetwork => !super::local_network_was_asked(ctx),
            Permission::Notifications => !Self::notifications_enabled(ctx),
            Permission::Accessibility => !super::accessibility_was_asked(ctx),
            Permission::FullDiskAccess | Permission::DeveloperTools => false,
        }
    }

    fn turn_on(&mut self, permission: Permission, ctx: &mut ViewContext<Self>) {
        let url = permission.settings_url(&ChannelState::app_id().to_string());
        let asks_the_system = Self::asks_the_system(permission, ctx);
        match permission {
            Permission::FullDiskAccess => {
                ctx.open_url(&url);
                probe::reveal_app();
                self.sent_to_list = Some(permission);
            }
            Permission::DeveloperTools => {
                self.sent_to_list = Some(permission);
                // The list appears in System Settings only once spctl has asked for it.
                let _ = ctx.spawn(
                    async move { probe::show_developer_tools_pane() },
                    move |_, _, ctx| {
                        ctx.open_url(&url);
                        probe::reveal_app();
                    },
                );
            }
            Permission::LocalNetwork if asks_the_system => {
                // The next reading sends to the local network, which makes macOS ask.
                super::mark_local_network_asked(ctx);
                self.read_permissions(Duration::ZERO, ctx);
            }
            Permission::Notifications if asks_the_system => {
                SessionSettings::handle(ctx).update(ctx, |settings, ctx| {
                    let notifications = NotificationsSettings {
                        mode: NotificationsMode::Enabled,
                        ..settings.notifications.value().clone()
                    };
                    if let Err(error) = settings.notifications.set_value(notifications, ctx) {
                        log::warn!("Could not turn notifications on: {error}");
                    }
                });
                self.check_notifications(ctx);
            }
            Permission::Accessibility if asks_the_system => {
                super::mark_accessibility_asked(ctx);
                probe::ask_for_accessibility();
            }
            Permission::LocalNetwork | Permission::Notifications | Permission::Accessibility => {
                ctx.open_url(&url);
            }
        }
        ctx.notify();
    }

    fn render_title(appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        Text::new_inline(
            crate::t!("permission-setup-title"),
            appearance.ui_font_family(),
            appearance.ui_font_heading_3(),
        )
        .with_color(theme.active_ui_text_color().into())
        .with_style(Properties::default().weight(Weight::Bold))
        .finish()
    }

    /// The state of a granted permission, where its button was.
    fn render_granted(appearance: &Appearance) -> Box<dyn Element> {
        let green = appearance.theme().ui_green_color();
        Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(4.)
            .with_child(widgets::icon(Icon::Check, Fill::Solid(green), 14.))
            .with_child(
                Text::new_inline(
                    crate::t!("permission-setup-granted"),
                    appearance.ui_font_family(),
                    appearance.ui_font_size(),
                )
                .with_color(green)
                .finish(),
            )
            .finish()
    }

    fn render_button(
        &self,
        permission: Permission,
        app: &AppContext,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let label = if Self::asks_the_system(permission, app) {
            crate::t!("permission-setup-allow")
        } else {
            crate::t!("permission-setup-open-settings")
        };
        let variant = if permission.is_optional() {
            ButtonVariant::Secondary
        } else {
            ButtonVariant::Accent
        };
        appearance
            .ui_builder()
            .button(variant, self.mouse_states.rows[permission.index()].clone())
            .with_centered_text_label(label)
            .with_style(UiComponentStyles {
                width: Some(BUTTON_WIDTH),
                height: Some(BUTTON_HEIGHT),
                ..Default::default()
            })
            .build()
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(PermissionSetupAction::TurnOn(permission))
            })
            .finish()
    }

    fn render_row(
        &self,
        permission: Permission,
        app: &AppContext,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let main_text = theme.main_text_color(theme.background());
        let muted = theme.sub_text_color(theme.background());
        let granted = self.statuses.get(permission).is_granted();

        let mut title = Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(6.)
            .with_child(
                Text::new_inline(
                    permission.title(),
                    appearance.ui_font_family(),
                    appearance.ui_font_body_large(),
                )
                .with_color(main_text.into())
                .with_style(Properties::default().weight(Weight::Semibold))
                .finish(),
            );
        if permission.is_optional() {
            title.add_child(widgets::badge(
                crate::t!("permission-setup-optional"),
                appearance,
            ));
        }

        let mut text = Flex::column()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Start)
            .with_spacing(2.)
            .with_child(title.finish())
            .with_child(
                Text::new(
                    permission.description(),
                    appearance.ui_font_family(),
                    appearance.ui_font_size(),
                )
                .with_color(muted.into())
                .finish(),
            );
        // Only while the user is in that list and ZapNG is not on yet: where to find it.
        if !granted && permission.may_need_adding_to_list() && self.sent_to_list == Some(permission)
        {
            text.add_child(
                Text::new(
                    crate::t!("permission-setup-add-to-list-hint"),
                    appearance.ui_font_family(),
                    appearance.ui_font_size(),
                )
                .with_color(theme.accent().into())
                .finish(),
            );
        }

        // The state stands where the button was, so the rows keep one right edge.
        let trailing = if granted {
            ConstrainedBox::new(
                Align::new(Self::render_granted(appearance))
                    .right()
                    .finish(),
            )
            .with_width(BUTTON_WIDTH)
            .with_height(BUTTON_HEIGHT)
            .finish()
        } else {
            self.render_button(permission, app, appearance)
        };

        Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(12.)
            .with_child(widgets::icon(permission.icon(), main_text, ICON_SIZE))
            .with_child(Expanded::new(1., text.finish()).finish())
            .with_child(trailing)
            .finish()
    }

    fn render_dialog(&self, app: &AppContext, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let mut column = Flex::column()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(ROW_GAP)
            .with_child(Self::render_title(appearance));
        for permission in Permission::ALL {
            column.add_child(self.render_row(permission, app, appearance));
        }
        let done = appearance
            .ui_builder()
            .button(ButtonVariant::Secondary, self.mouse_states.done.clone())
            .with_centered_text_label(crate::t!("permission-setup-done"))
            .with_style(UiComponentStyles {
                width: Some(BUTTON_WIDTH),
                height: Some(BUTTON_HEIGHT),
                ..Default::default()
            })
            .build()
            .on_click(|ctx, _, _| ctx.dispatch_typed_action(PermissionSetupAction::Done))
            .finish();
        column.add_child(
            Container::new(
                Flex::row()
                    .with_main_axis_size(MainAxisSize::Max)
                    .with_main_axis_alignment(MainAxisAlignment::End)
                    .with_child(done)
                    .finish(),
            )
            .with_margin_top(4.)
            .finish(),
        );

        Container::new(
            ConstrainedBox::new(column.finish())
                .with_width(CONTENT_WIDTH)
                .finish(),
        )
        .with_uniform_padding(DIALOG_PADDING)
        .with_background(theme.background())
        .with_border(Border::all(1.).with_border_fill(theme.outline()))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
        .with_drop_shadow(DropShadow::default())
        .finish()
    }
}

impl Entity for PermissionSetupView {
    type Event = PermissionSetupEvent;
}

impl View for PermissionSetupView {
    fn ui_name() -> &'static str {
        "PermissionSetupView"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        if !self.is_open {
            return Flex::column().finish();
        }
        let appearance = Appearance::as_ref(app);
        let mut stack = Stack::new();
        stack.add_positioned_child(
            self.render_dialog(app, appearance),
            OffsetPositioning::offset_from_parent(
                vec2f(0., 0.),
                ParentOffsetBounds::WindowByPosition,
                ParentAnchor::Center,
                ChildAnchor::Center,
            ),
        );
        let dimmed = Container::new(Align::new(stack.finish()).finish())
            .with_background(Fill::black().with_opacity(50))
            .finish();
        // Clicks beside the dialog stop here, so the workspace under it stays as it is.
        Hoverable::new(self.mouse_states.backdrop.clone(), move |_| dimmed)
            .on_mouse_down(|_, _, _| {})
            .finish()
    }
}

impl TypedActionView for PermissionSetupView {
    type Action = PermissionSetupAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match *action {
            PermissionSetupAction::TurnOn(permission) => self.turn_on(permission, ctx),
            PermissionSetupAction::Done => self.close(ctx),
        }
    }
}

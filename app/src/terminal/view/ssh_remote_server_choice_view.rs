// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

//! Inline block view that asks the user whether they want to install
//! Warp's SSH extension on the remote host the shell just connected to,
//! or continue without installing (falling back to the existing
//! ControlMaster warpification path).
//!
//! Designed from frame 6050:2448 of the Figma file
//! [Remote session initialization](https://www.figma.com/design/r0BO9cTZCK6pDE6qerg2K0/Remote-session-initialization).
//!
//! The view owns:
//! - a child [`KeyboardNavigableButtons`] handle for the selectable cards
//!   ("Install ZapNG's SSH extension", "Continue without installing", and
//!   between them, where the host has Warp's official extension, using that),
//! - the [`SessionId`] this prompt is scoped to (used for event forwarding),
//! - the current "Remember for this host" checked state (purely local to
//!   this prompt instance; what is chosen with it ticked is remembered for
//!   the host, which is then not asked about again).
//!
//! Where the host has the SSH extension of the original Zap, the same block
//! asks whether to uninstall it and install ZapNG's: a notice above the cards
//! says that the two are not compatible and can't be installed side by side.
//!
//! Dismissing the block (on click of either option, or when the session is
//! deregistered) is the parent's responsibility.
use warp_core::ui::theme::color::internal_colors;
use warpui::elements::{
    Border, ChildView, Container, CornerRadius, CrossAxisAlignment, Flex, Hoverable,
    MainAxisAlignment, MainAxisSize, MouseStateHandle, ParentElement, Radius, Text,
};
use warpui::platform::Cursor;
use warpui::ui_components::components::{UiComponent, UiComponentStyles};
use warpui::{
    AppContext, Element, Entity, FocusContext, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};

use crate::ai::blocklist::block::keyboard_navigable_buttons::{
    rich_navigation_button, KeyboardNavigableButtons,
};
use crate::ai::blocklist::inline_action::inline_action_header::{
    HeaderConfig, INLINE_ACTION_HORIZONTAL_PADDING,
};
use crate::server::telemetry::TelemetryEvent;
use crate::settings::{SshExtensionChoice, SshSettings};
use crate::terminal::model::session::SessionId;
use crate::ui_components::blended_colors;
use crate::{send_telemetry_from_ctx, Appearance};

const PROMPT_BORDER_RADIUS: f32 = 8.;

#[derive(Clone, Debug)]
pub enum SshRemoteServerChoiceViewAction {
    Install,
    /// Use Warp's official extension, which the host has.
    UseOfficial,
    Skip,
    ToggleDoNotAskAgain,
    WarpifySettings,
}

#[derive(Clone, Debug)]
pub enum SshRemoteServerChoiceViewEvent {
    Install,
    UseOfficial,
    Skip,
    WarpifySettings,
}

/// Choice block prompting the user to install the remote-server binary on the remote host or skip.
pub struct SshRemoteServerChoiceView {
    session_id: SessionId,
    /// The host, as its choice is remembered: `user@hostname`.
    host: String,
    buttons: ViewHandle<KeyboardNavigableButtons>,
    do_not_ask_again_mouse_state: MouseStateHandle,
    do_not_ask_again_label_mouse_state: MouseStateHandle,
    manage_settings_mouse_state: MouseStateHandle,
    /// Current checked state of the "Don't ask me this again" checkbox.
    do_not_ask_again: bool,
    /// Whether the host has the SSH extension of the original Zap, which installing ZapNG's
    /// removes: the block then says so.
    legacy_zap_installed: bool,
}

impl SshRemoteServerChoiceView {
    /// `official_available` says the host has Warp's official extension, which then is
    /// offered beside installing ZapNG's own. `legacy_zap_installed` says the host has the
    /// original Zap's extension, which installing ZapNG's then removes.
    pub fn new(
        session_id: SessionId,
        host: String,
        official_available: bool,
        legacy_zap_installed: bool,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        let buttons = ctx.add_typed_action_view(|_| {
            let (install_label, install_description) = if legacy_zap_installed {
                (
                    crate::t!("ssh-remote-choice-replace-legacy-zap"),
                    crate::t!("ssh-remote-choice-replace-legacy-zap-desc"),
                )
            } else {
                (
                    crate::t!("ssh-remote-choice-install-extension"),
                    crate::t!("ssh-remote-choice-install-extension-desc"),
                )
            };
            let mut buttons = vec![rich_navigation_button(
                install_label,
                Some(install_description),
                /* recommended */ true,
                MouseStateHandle::default(),
                SshRemoteServerChoiceViewAction::Install,
            )];
            if official_available {
                buttons.push(rich_navigation_button(
                    crate::t!("ssh-remote-choice-use-official"),
                    Some(crate::t!("ssh-remote-choice-use-official-desc")),
                    /* recommended */ false,
                    MouseStateHandle::default(),
                    SshRemoteServerChoiceViewAction::UseOfficial,
                ));
            }
            buttons.push(rich_navigation_button(
                crate::t!("ssh-remote-choice-continue-without-installing"),
                Some(crate::t!(
                    "ssh-remote-choice-continue-without-installing-desc"
                )),
                /* recommended */ false,
                MouseStateHandle::default(),
                SshRemoteServerChoiceViewAction::Skip,
            ));
            KeyboardNavigableButtons::new(buttons)
        });

        Self {
            session_id,
            host,
            buttons,
            do_not_ask_again_mouse_state: MouseStateHandle::default(),
            do_not_ask_again_label_mouse_state: MouseStateHandle::default(),
            manage_settings_mouse_state: MouseStateHandle::default(),
            do_not_ask_again: false,
            legacy_zap_installed,
        }
    }

    /// With the box ticked, remembers `choice` for this host, which is then not asked about
    /// again. Settings > Warpify lists what was remembered.
    fn remember(&self, choice: SshExtensionChoice, ctx: &mut ViewContext<Self>) {
        if !self.do_not_ask_again {
            return;
        }
        let host = self.host.clone();
        SshSettings::handle(ctx).update(ctx, |settings, ctx| {
            settings.remember_extension_choice(&host, Some(choice), ctx);
        });
    }

    pub fn session_id(&self) -> SessionId {
        self.session_id
    }

    pub fn buttons(&self) -> &ViewHandle<KeyboardNavigableButtons> {
        &self.buttons
    }

    fn render_header(&self, app: &AppContext) -> Box<dyn Element> {
        // Match the Figma design: a plain title row, no icon / chevron /
        // action buttons. `HeaderConfig` without an `interaction_mode` set
        // renders exactly that.
        let title = if self.legacy_zap_installed {
            crate::t!("ssh-remote-choice-legacy-zap-title")
        } else {
            crate::t!("ssh-remote-choice-title")
        };
        HeaderConfig::new(title, app)
            .with_corner_radius_override(CornerRadius::with_top(Radius::Pixels(
                PROMPT_BORDER_RADIUS,
            )))
            .render_header(app, None)
    }

    /// Why the block asks about the original Zap's extension: it and ZapNG's are not
    /// compatible and can't be installed side by side.
    fn render_legacy_zap_notice(&self, appearance: &Appearance) -> Box<dyn Element> {
        let notice = Text::new(
            crate::t!("ssh-remote-choice-legacy-zap-notice"),
            appearance.ui_font_family(),
            appearance.monospace_font_size(),
        )
        .soft_wrap(true)
        .with_color(blended_colors::text_main(
            appearance.theme(),
            appearance.theme().background(),
        ))
        .finish();
        Container::new(notice)
            .with_padding_top(INLINE_ACTION_HORIZONTAL_PADDING)
            .with_padding_left(INLINE_ACTION_HORIZONTAL_PADDING)
            .with_padding_right(INLINE_ACTION_HORIZONTAL_PADDING)
            .finish()
    }

    fn render_buttons(&self) -> Box<dyn Element> {
        Container::new(ChildView::new(&self.buttons).finish())
            .with_uniform_padding(INLINE_ACTION_HORIZONTAL_PADDING)
            .finish()
    }

    fn render_footer(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let muted_color = internal_colors::neutral_5(theme);
        let accent_color = theme.accent().into_solid();
        let ui_font_family = appearance.ui_font_family();
        let footer_font_size = appearance.monospace_font_size() - 2.;

        let checkbox = appearance
            .ui_builder()
            .checkbox(
                self.do_not_ask_again_mouse_state.clone(),
                Some(footer_font_size),
            )
            .check(self.do_not_ask_again)
            .build()
            .on_click(|ctx, _, _| {
                ctx.dispatch_typed_action(SshRemoteServerChoiceViewAction::ToggleDoNotAskAgain);
            })
            .finish();

        let checkbox_label =
            Hoverable::new(self.do_not_ask_again_label_mouse_state.clone(), move |_| {
                Text::new(
                    crate::t!("ssh-remote-choice-remember-host"),
                    ui_font_family,
                    footer_font_size,
                )
                .with_color(muted_color)
                .finish()
            })
            .with_cursor(Cursor::PointingHand)
            .on_click(|ctx, _, _| {
                ctx.dispatch_typed_action(SshRemoteServerChoiceViewAction::ToggleDoNotAskAgain);
            })
            .finish();

        let checkbox_row = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(checkbox)
            .with_child(Container::new(checkbox_label).with_margin_left(4.).finish())
            .finish();

        // Right: "Manage Warpify settings" link.
        let manage_settings_link = appearance
            .ui_builder()
            .link(
                crate::t!("ssh-remote-choice-manage-warpify-settings"),
                None,
                Some(Box::new(|ctx| {
                    ctx.dispatch_typed_action(SshRemoteServerChoiceViewAction::WarpifySettings);
                })),
                self.manage_settings_mouse_state.clone(),
            )
            .soft_wrap(false)
            .with_style(UiComponentStyles {
                font_size: Some(footer_font_size),
                font_family_id: Some(ui_font_family),
                font_color: Some(accent_color),
                ..Default::default()
            })
            .build()
            .finish();

        let row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(checkbox_row)
            .with_child(manage_settings_link)
            .finish();

        let border_color = blended_colors::neutral_2(theme);
        Container::new(row)
            .with_padding_top(8.)
            .with_padding_bottom(8.)
            .with_padding_left(INLINE_ACTION_HORIZONTAL_PADDING)
            .with_padding_right(INLINE_ACTION_HORIZONTAL_PADDING)
            .with_border(Border::top(1.).with_border_fill(border_color))
            .finish()
    }
}

impl Entity for SshRemoteServerChoiceView {
    type Event = SshRemoteServerChoiceViewEvent;
}

impl View for SshRemoteServerChoiceView {
    fn ui_name() -> &'static str {
        "SshRemoteServerChoiceView"
    }

    // Forwards focus to the inner [`KeyboardNavigableButtons`].
    fn on_focus(&mut self, focus_ctx: &FocusContext, ctx: &mut ViewContext<Self>) {
        if !focus_ctx.is_self_focused() {
            return;
        }
        ctx.focus(&self.buttons);
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();

        let mut content = Flex::column()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(self.render_header(app));
        if self.legacy_zap_installed {
            content.add_child(self.render_legacy_zap_notice(appearance));
        }
        let content = content
            .with_child(self.render_buttons())
            .with_child(self.render_footer(appearance))
            .finish();

        let border_color = blended_colors::neutral_2(theme);
        let card = Container::new(content)
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(PROMPT_BORDER_RADIUS)))
            .with_background_color(theme.background().into_solid())
            .with_border(Border::all(1.).with_border_fill(border_color))
            .finish();

        Container::new(card)
            .with_padding_top(8.)
            .with_padding_bottom(16.)
            .with_padding_left(16.)
            .with_padding_right(16.)
            .finish()
    }
}

impl TypedActionView for SshRemoteServerChoiceView {
    type Action = SshRemoteServerChoiceViewAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            SshRemoteServerChoiceViewAction::Install => {
                self.remember(SshExtensionChoice::Zapify, ctx);
                ctx.emit(SshRemoteServerChoiceViewEvent::Install);
            }
            SshRemoteServerChoiceViewAction::UseOfficial => {
                self.remember(SshExtensionChoice::Warpify, ctx);
                ctx.emit(SshRemoteServerChoiceViewEvent::UseOfficial);
            }
            SshRemoteServerChoiceViewAction::Skip => {
                self.remember(SshExtensionChoice::None, ctx);
                ctx.emit(SshRemoteServerChoiceViewEvent::Skip);
            }
            SshRemoteServerChoiceViewAction::ToggleDoNotAskAgain => {
                self.do_not_ask_again = !self.do_not_ask_again;
                send_telemetry_from_ctx!(
                    TelemetryEvent::SshRemoteServerChoiceDoNotAskAgainToggled {
                        checked: self.do_not_ask_again,
                    },
                    ctx
                );
                ctx.notify();
            }
            SshRemoteServerChoiceViewAction::WarpifySettings => {
                ctx.emit(SshRemoteServerChoiceViewEvent::WarpifySettings);
            }
        }
    }
}

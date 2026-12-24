// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

use settings::Setting as _;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::theme::Fill;
use warpui::elements::{Align, Container, Empty, Flex, MouseStateHandle, ParentElement};
use warpui::fonts::Weight;
use warpui::keymap::FixedBinding;
use warpui::modals::{AlertDialogWithCallbacks, AppModalCallback};
use warpui::platform::Cursor;
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::ui_components::text::Span;
use warpui::{
    AppContext, Element, Entity, ModelHandle, SingletonEntity, TypedActionView, View, ViewContext,
};

use crate::terminal::general_settings::{GeneralSettings, GeneralSettingsChangedEvent};
use crate::ui_components::dialog::{Dialog, dialog_styles};

pub(super) fn init(app: &mut AppContext) {
    use warpui::keymap::macros::*;

    app.register_fixed_bindings(vec![
        FixedBinding::new("escape", NativeModalAction::Close, id!("NativeModal")),
        FixedBinding::new("enter", NativeModalAction::Confirm, id!("NativeModal")),
    ]);
}

/// Used to show a Warp-native modal dialog above a [`super::Workspace`]. The button Enter
/// presses is [`ButtonVariant::Accent`]: the first, or the last in a dangerous dialog.
pub struct NativeModal {
    alert_dialog: Option<AlertDialogWithCallbacks<AppModalCallback>>,
    dont_show_again: bool,
    /// Whether the dialog on screen offers the "Don't show again" box.
    offers_dont_show_again: bool,
    /// Whether going on in the dialog on screen does harm that can't be undone: Enter then
    /// cancels, as Escape does, and only a click goes on.
    dangerous: bool,
    modal_button_mouse_states: Vec<MouseStateHandle>,
    dont_show_again_mouse_state: MouseStateHandle,
}

#[derive(Debug)]
pub enum NativeModalAction {
    ToggleDontShowAgain,
    /// Trigger a callback registered in [`NativeModal::alert_dialog`] and reset the modal.
    TriggerButtonCallback(usize),
    /// Triggers the last button in the list, as we assume the last button is "cancel".
    Close,
    /// Triggers the highlighted button ([`NativeModal::highlighted_button`]).
    Confirm,
}

pub enum NativeModalEvent {
    Close,
}

impl NativeModal {
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        let general_settings = GeneralSettings::handle(ctx);
        let dont_show_again = !*general_settings
            .as_ref(ctx)
            .show_warning_before_quitting
            .value();
        ctx.subscribe_to_model(&general_settings, Self::handle_general_settings_event);
        NativeModal {
            alert_dialog: None,
            dont_show_again,
            offers_dont_show_again: true,
            dangerous: false,
            dont_show_again_mouse_state: Default::default(),
            modal_button_mouse_states: Default::default(),
        }
    }

    fn handle_general_settings_event(
        &mut self,
        general_settings: ModelHandle<GeneralSettings>,
        event: &GeneralSettingsChangedEvent,
        ctx: &mut ViewContext<Self>,
    ) {
        if let GeneralSettingsChangedEvent::ShowWarningBeforeQuitting { .. } = event {
            self.dont_show_again = !general_settings.read(ctx, |settings, _| {
                *settings.show_warning_before_quitting.value()
            });
            ctx.notify();
        }
    }

    pub fn set_alert_dialog(&mut self, alert_dialog: AlertDialogWithCallbacks<AppModalCallback>) {
        self.set_dialog(alert_dialog, true, false);
    }

    /// Shows a dialog without the "Don't show again" box, for a question that must be asked
    /// every time and for a notice that is the only word of something. Its `on_disable` never
    /// runs.
    pub fn set_alert_dialog_without_dont_show_again(
        &mut self,
        alert_dialog: AlertDialogWithCallbacks<AppModalCallback>,
    ) {
        self.set_dialog(alert_dialog, false, false);
    }

    /// Shows a dialog whose first button does harm that can't be undone. It has no "Don't show
    /// again" box, and Enter presses the last button, which cancels.
    pub fn set_dangerous_alert_dialog(
        &mut self,
        alert_dialog: AlertDialogWithCallbacks<AppModalCallback>,
    ) {
        self.set_dialog(alert_dialog, false, true);
    }

    fn set_dialog(
        &mut self,
        alert_dialog: AlertDialogWithCallbacks<AppModalCallback>,
        offers_dont_show_again: bool,
        dangerous: bool,
    ) {
        self.offers_dont_show_again = offers_dont_show_again;
        self.dangerous = dangerous;
        self.modal_button_mouse_states.clear();
        for _ in 0..alert_dialog.button_data.len() {
            self.modal_button_mouse_states.push(Default::default());
        }
        // The box starts unticked for every dialog: ticked, it turns that dialog off for good.
        self.dont_show_again = false;
        self.alert_dialog = Some(alert_dialog);
    }

    fn reset(&mut self) {
        self.alert_dialog = None;
        self.modal_button_mouse_states = Default::default();
    }

    /// The index of the last button, the one that cancels.
    fn cancel_button(&self) -> usize {
        self.modal_button_mouse_states.len().saturating_sub(1)
    }

    /// The index of the button that is highlighted and that Enter presses.
    fn highlighted_button(&self) -> usize {
        if self.dangerous {
            self.cancel_button()
        } else {
            0
        }
    }

    #[cfg(any(test, feature = "integration_tests"))]
    pub(super) fn has_alert_dialog(&self) -> bool {
        self.alert_dialog.is_some()
    }

    #[cfg(test)]
    pub(super) fn offers_dont_show_again(&self) -> bool {
        self.offers_dont_show_again
    }

    #[cfg(test)]
    pub(super) fn shows_dangerous_dialog(&self) -> bool {
        self.alert_dialog.is_some() && self.dangerous
    }

    fn trigger_button_callback(&mut self, idx: usize, ctx: &mut ViewContext<Self>) {
        // Once we trigger a callback from a button, we are guaranteed that the modal will close so
        // it's ok to take the alert dialog from Self.
        if let Some(mut dialog) = self.alert_dialog.take() {
            let remember = self.offers_dont_show_again
                && self.dont_show_again
                && warpui::modals::button_keeps_dont_show_again(idx, dialog.button_data.len());
            let button = dialog.button_data.remove(idx);
            // The choice is kept first: a button may quit or restart.
            if remember {
                (dialog.on_disable)(ctx);
            }
            (button.on_click)(ctx);
        }
        self.reset();
        ctx.emit(NativeModalEvent::Close);
    }
}

/// The text at the checkbox: the dialog's own, or the one all dialogs share.
fn dont_show_again_label(dialog: &AlertDialogWithCallbacks<AppModalCallback>) -> String {
    dialog
        .dont_show_again_label
        .clone()
        .unwrap_or_else(|| crate::t!("common-dont-show-again-with-period"))
}

impl Entity for NativeModal {
    type Event = NativeModalEvent;
}

impl View for NativeModal {
    fn ui_name() -> &'static str {
        "NativeModal"
    }

    fn render(&self, app: &warpui::AppContext) -> Box<dyn warpui::Element> {
        let Some(alert_dialog) = self.alert_dialog.as_ref() else {
            // 常驻 view + 按需填充,空状态 = 渲染 Empty 是合法预期分支,不打 warn。
            return Empty::new().finish();
        };
        let appearance = Appearance::as_ref(app);
        let button_style = UiComponentStyles {
            font_size: Some(14.),
            font_weight: Some(Weight::Bold),
            width: Some(240.),
            height: Some(40.),
            ..Default::default()
        };

        let dont_show_again_checkbox = appearance
            .ui_builder()
            .checkbox(self.dont_show_again_mouse_state.clone(), Some(14.))
            .with_label(Span::new(
                dont_show_again_label(alert_dialog),
                Default::default(),
            ))
            .check(self.dont_show_again)
            .build()
            .with_cursor(Cursor::PointingHand)
            .on_click(|ctx, _, _| ctx.dispatch_typed_action(NativeModalAction::ToggleDontShowAgain))
            .finish();

        let mut dialog_column_contents = Vec::new();
        if self.offers_dont_show_again {
            dialog_column_contents.push(
                Container::new(dont_show_again_checkbox)
                    .with_padding_bottom(20.)
                    .finish(),
            );
        }

        for (i, modal_button) in alert_dialog.button_data.iter().enumerate() {
            let button = Align::new(
                appearance
                    .ui_builder()
                    .button(
                        if i == self.highlighted_button() {
                            ButtonVariant::Accent
                        } else {
                            ButtonVariant::Basic
                        },
                        self.modal_button_mouse_states
                            .get(i)
                            .expect("Modal button mouse state should be set")
                            .clone(),
                    )
                    .with_centered_text_label(modal_button.title.clone())
                    .with_style(button_style)
                    .build()
                    .with_cursor(Cursor::PointingHand)
                    .on_click(move |ctx, _, _| {
                        ctx.dispatch_typed_action(NativeModalAction::TriggerButtonCallback(i))
                    })
                    .finish(),
            )
            .finish();

            dialog_column_contents.push(Container::new(button).with_padding_bottom(8.).finish());
        }

        let dialog_column = Flex::column()
            .with_children(dialog_column_contents)
            .finish();
        let dialog = Dialog::new(
            alert_dialog.message_text.clone(),
            Some(alert_dialog.info_text.clone()),
            UiComponentStyles {
                width: Some(280.),
                padding: Some(Coords::uniform(24.)),
                ..dialog_styles(appearance)
            },
        )
        .with_child(dialog_column)
        .build()
        .finish();

        // This blurs the background and makes it uninteractable.
        Container::new(Align::new(dialog).finish())
            .with_background_color(Fill::blur().into())
            .with_corner_radius(app.windows().window_corner_radius())
            .finish()
    }
}

impl TypedActionView for NativeModal {
    type Action = NativeModalAction;

    fn handle_action(&mut self, action: &NativeModalAction, ctx: &mut ViewContext<Self>) {
        match action {
            NativeModalAction::TriggerButtonCallback(idx) => {
                self.trigger_button_callback(*idx, ctx);
            }
            NativeModalAction::ToggleDontShowAgain => {
                self.dont_show_again = !self.dont_show_again;
                ctx.notify();
            }
            NativeModalAction::Close => {
                self.trigger_button_callback(self.cancel_button(), ctx);
            }
            NativeModalAction::Confirm => {
                self.trigger_button_callback(self.highlighted_button(), ctx);
            }
        }
    }
}

#[cfg(test)]
#[path = "native_modal_tests.rs"]
mod tests;

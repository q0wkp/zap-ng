// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Tells the user of a plugin that failed before the main window opened, with what a developer
//! needs to look into it: the text can be read, copied and saved. Nothing of it is sent anywhere.
//!
//! Only its Close button closes the dialog, so that a key meant for something else, or saving,
//! does not take the text away.

use std::path::PathBuf;

use instant::Instant;
use pathfinder_color::ColorU;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::Fill;
use warp_core::ui::theme::color::internal_colors;
use warpui::r#async::Timer;
use warpui::elements::{
    Align, Border, ChildView, ClippedScrollStateHandle, ClippedScrollable, ConstrainedBox,
    Container, CornerRadius, CrossAxisAlignment, Element, Flex, MainAxisAlignment, MainAxisSize,
    MouseStateHandle, ParentElement, Radius, SavePosition, ScrollbarWidth, Shrinkable, Text,
};
use warpui::fonts::Weight;
use warpui::keymap::FixedBinding;
use warpui::platform::{Cursor, SaveFilePickerConfiguration};
use warpui::text_layout::ClipConfig;
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::{
    AppContext, Entity, FocusContext, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};

use super::failure::{self, Failure};
use crate::editor::{EditorOptions, EditorView, InteractionState, TextOptions};
use crate::ssh_profiles::toolbar_reveal::{FRAME, Slide};
use crate::ssh_profiles::widgets;
use crate::ui_components::dialog::dialog_styles;
use crate::workspace::Workspace;

/// The most room it takes; a small window leaves it less.
const SIZE: (f32, f32) = (600., 460.);
const PADDING: f32 = 24.;
/// Kept free around it.
const MARGIN: f32 = 16.;
const BUTTON_HEIGHT: f32 = 40.;
const ICON_SIZE: f32 = 16.;
/// The message's first line is a little taller than the icon; this puts the icon in its middle.
const ICON_TOP: f32 = 2.;

pub(crate) const FAILURE_TEXT_POSITION_ID: &str = "plugin_failure_dialog_text";
pub(crate) const FAILURE_SAVE_BUTTON_POSITION_ID: &str = "plugin_failure_dialog_save";
pub(crate) const FAILURE_CLOSE_BUTTON_POSITION_ID: &str = "plugin_failure_dialog_close";

pub fn init(app: &mut AppContext) {
    use warpui::keymap::macros::*;

    app.register_fixed_bindings(["escape", "enter", "numpadenter"].map(|key| {
        FixedBinding::new(
            key,
            PluginFailureDialogAction::KeepOpen,
            id!(PluginFailureDialog::ui_name()),
        )
    }));
}

/// Tells of the plugins that failed before this window, the first one, opened.
pub fn tell_of_failures(ctx: &mut ViewContext<Workspace>) {
    if !failure::is_any() {
        return;
    }
    // One dialog is enough for a start.
    super::zap_import::do_not_offer_on_this_start();
    // The window can't show anything while it is being made.
    ctx.spawn(async {}, |workspace, (), ctx| {
        workspace.show_plugin_failures(ctx)
    });
}

pub struct PluginFailureDialog {
    failure: Failure,
    text: ViewHandle<EditorView>,
    scroll_state: ClippedScrollStateHandle,
    save_button_state: MouseStateHandle,
    close_button_state: MouseStateHandle,
    /// The system's dialog that asks where to save is open.
    is_asking_where: bool,
    /// Where the text was saved last, or why it could not be.
    saved: Option<Result<PathBuf, String>>,
    /// The way of `saved` into view.
    saved_shown: Slide,
}

#[derive(Clone, Copy, Debug)]
pub enum PluginFailureDialogAction {
    Save,
    Close,
    /// What Esc and Enter do.
    KeepOpen,
}

pub enum PluginFailureDialogEvent {
    Closed,
}

impl PluginFailureDialog {
    /// The dialog for the next failure to tell of, if there is one.
    pub fn next(ctx: &mut ViewContext<Workspace>) -> Option<ViewHandle<Self>> {
        let failure = failure::take()?;
        Some(ctx.add_typed_action_view(|ctx| Self::new(failure, ctx)))
    }

    pub(super) fn new(failure: Failure, ctx: &mut ViewContext<Self>) -> Self {
        let text = ctx.add_typed_action_view(|ctx| {
            let mut editor = EditorView::new(
                EditorOptions {
                    text: TextOptions {
                        font_size_override: Some(Appearance::as_ref(ctx).ui_font_size()),
                        ..Default::default()
                    },
                    // The scrollable around it moves it.
                    autogrow: true,
                    soft_wrap: true,
                    ..Default::default()
                },
                ctx,
            );
            editor.system_reset_buffer_text(&failure.details, ctx);
            editor.set_interaction_state(InteractionState::Selectable, ctx);
            editor
        });
        Self {
            failure,
            text,
            scroll_state: Default::default(),
            save_button_state: Default::default(),
            close_button_state: Default::default(),
            is_asking_where: false,
            saved: None,
            saved_shown: Slide::default(),
        }
    }

    fn save(&mut self, ctx: &mut ViewContext<Self>) {
        let name = self.failure.file_name(chrono::Local::now());
        let directory = dirs::download_dir()
            .filter(|directory| directory.is_dir())
            .or_else(dirs::home_dir);
        if !can_ask_where() {
            // Better where a download goes than nowhere: the dialog says where that is.
            match directory {
                Some(directory) => self.save_to(directory.join(name), ctx),
                None => self.show_saved(Err(crate::t!("plugins-failure-save-no-folder")), ctx),
            }
            return;
        }
        self.is_asking_where = true;
        ctx.notify();
        let mut configuration = SaveFilePickerConfiguration::new().with_default_filename(name);
        if let Some(directory) = directory {
            configuration = configuration.with_default_directory(directory);
        }
        ctx.open_save_file_picker(
            |path, dialog, ctx| dialog.save_where_told(path.map(PathBuf::from), ctx),
            configuration,
        );
    }

    /// The system's dialog was closed, with a file or without one.
    pub(crate) fn save_where_told(&mut self, path: Option<PathBuf>, ctx: &mut ViewContext<Self>) {
        self.is_asking_where = false;
        if let Some(path) = path {
            self.save_to(path, ctx);
        }
        ctx.notify();
    }

    fn save_to(&mut self, path: PathBuf, ctx: &mut ViewContext<Self>) {
        let saved = match std::fs::write(&path, &self.failure.details) {
            Ok(()) => Ok(path),
            Err(error) => {
                log::warn!("Can't save what the plugin's failure is about: {error}");
                Err(save_error(&error))
            }
        };
        self.show_saved(saved, ctx);
    }

    fn show_saved(&mut self, saved: Result<PathBuf, String>, ctx: &mut ViewContext<Self>) {
        self.saved = Some(saved);
        // Also a second time: that it was saved again is news.
        self.saved_shown = Slide::default();
        self.saved_shown.set_shown(true, true, Instant::now());
        Self::draw_next_frame(ctx);
    }

    fn draw_next_frame(ctx: &mut ViewContext<Self>) {
        ctx.notify();
        let _ = ctx.spawn(async { Timer::after(FRAME).await }, |dialog, _, ctx| {
            if dialog.saved_shown.is_moving(Instant::now()) {
                Self::draw_next_frame(ctx);
            } else {
                ctx.notify();
            }
        });
    }

    /// The line that says how saving went; empty before.
    fn saved_line(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let (text, color) = match &self.saved {
            None => (String::new(), ColorU::transparent_black()),
            Some(Ok(path)) => (
                crate::t!(
                    "plugins-failure-saved",
                    path = warp_core::paths::home_relative_path(path)
                ),
                internal_colors::text_sub(theme, theme.surface_1()),
            ),
            Some(Err(error)) => (
                crate::t!("plugins-failure-not-saved", error = error.as_str()),
                theme.ui_error_color(),
            ),
        };
        let shown = self.saved_shown.position(Instant::now());
        Text::new_inline(text, appearance.ui_font_family(), appearance.ui_font_size())
            .with_color(ColorU {
                a: (f32::from(color.a) * shown).round() as u8,
                ..color
            })
            // The end of a path says more than its beginning.
            .with_clip(ClipConfig::start())
            .finish()
    }

    #[cfg(feature = "integration_tests")]
    pub(crate) fn is_asking_where(&self) -> bool {
        self.is_asking_where
    }

    #[cfg(feature = "integration_tests")]
    pub(crate) fn saved(&self) -> Option<&Result<PathBuf, String>> {
        self.saved.as_ref()
    }
}

/// Whether the system has a dialog that asks where to save a file. On Linux that is a program of
/// its own, one of these.
fn can_ask_where() -> bool {
    if cfg!(target_os = "macos") {
        return true;
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    has_program(&path, &["zenity", "kdialog"])
}

fn has_program(path: &std::ffi::OsStr, programs: &[&str]) -> bool {
    std::env::split_paths(path).any(|directory| {
        programs
            .iter()
            .any(|program| directory.join(program).is_file())
    })
}

/// Why a file could not be written, in the interface's language where the reason is a common one.
fn save_error(error: &std::io::Error) -> String {
    use std::io::ErrorKind;
    match error.kind() {
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => {
            crate::t!("plugins-failure-save-no-permission")
        }
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => {
            crate::t!("plugins-failure-save-disk-full")
        }
        ErrorKind::NotFound | ErrorKind::NotADirectory => {
            crate::t!("plugins-failure-save-no-folder")
        }
        _ => error.to_string(),
    }
}

impl Entity for PluginFailureDialog {
    type Event = PluginFailureDialogEvent;
}

impl TypedActionView for PluginFailureDialog {
    type Action = PluginFailureDialogAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            PluginFailureDialogAction::Save => self.save(ctx),
            PluginFailureDialogAction::Close => ctx.emit(PluginFailureDialogEvent::Closed),
            PluginFailureDialogAction::KeepOpen => {}
        }
    }
}

impl View for PluginFailureDialog {
    fn ui_name() -> &'static str {
        "PluginFailureDialog"
    }

    /// The text has the focus, so that it can be selected and copied at once.
    fn on_focus(&mut self, focus: &FocusContext, ctx: &mut ViewContext<Self>) {
        if focus.is_self_focused() {
            ctx.focus(&self.text);
        }
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let styles = dialog_styles(appearance);

        let message = appearance
            .ui_builder()
            .paragraph(self.failure.message())
            .with_style(UiComponentStyles {
                font_family_id: styles.font_family_id,
                font_size: styles.font_size,
                font_color: styles.font_color,
                font_weight: styles.font_weight,
                ..Default::default()
            })
            .build()
            .finish();
        let icon = widgets::icon(
            Icon::AlertTriangle,
            Fill::Solid(theme.ui_error_color()),
            ICON_SIZE,
        );
        let message = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Start)
            .with_spacing(10.)
            .with_child(Container::new(icon).with_margin_top(ICON_TOP).finish())
            .with_child(Shrinkable::new(1., message).finish())
            .finish();
        let text = ClippedScrollable::vertical(
            self.scroll_state.clone(),
            Container::new(ChildView::new(&self.text).finish())
                .with_uniform_padding(12.)
                .finish(),
            ScrollbarWidth::Auto,
            theme.nonactive_ui_detail().into(),
            theme.active_ui_detail().into(),
            warpui::elements::Fill::None,
        )
        .finish();
        let text = Container::new(text)
            .with_background(theme.surface_2())
            .with_border(Border::all(1.).with_border_color(internal_colors::neutral_4(theme)))
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
            .finish();

        let button = |variant, state: &MouseStateHandle, label| {
            appearance
                .ui_builder()
                .button(variant, state.clone())
                .with_centered_text_label(label)
                .with_style(UiComponentStyles {
                    font_size: Some(14.),
                    font_weight: Some(Weight::Bold),
                    height: Some(BUTTON_HEIGHT),
                    padding: Some(Coords {
                        left: 16.,
                        right: 16.,
                        top: 0.,
                        bottom: 0.,
                    }),
                    ..Default::default()
                })
        };
        let save = button(
            ButtonVariant::Basic,
            &self.save_button_state,
            crate::t!("plugins-failure-save"),
        );
        let save = if self.is_asking_where {
            save.disabled().build().finish()
        } else {
            save.build()
                .with_cursor(Cursor::PointingHand)
                .on_click(|ctx, _, _| ctx.dispatch_typed_action(PluginFailureDialogAction::Save))
                .finish()
        };
        let close = button(
            ButtonVariant::Accent,
            &self.close_button_state,
            crate::t!("common-close"),
        )
        .build()
        .with_cursor(Cursor::PointingHand)
        .on_click(|ctx, _, _| ctx.dispatch_typed_action(PluginFailureDialogAction::Close))
        .finish();
        let buttons = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::End)
            .with_child(SavePosition::new(save, FAILURE_SAVE_BUTTON_POSITION_ID).finish())
            .with_child(
                Container::new(SavePosition::new(close, FAILURE_CLOSE_BUTTON_POSITION_ID).finish())
                    .with_margin_left(8.)
                    .finish(),
            )
            .finish();

        let content = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(message)
            .with_child(
                Shrinkable::new(
                    1.,
                    Container::new(SavePosition::new(text, FAILURE_TEXT_POSITION_ID).finish())
                        .with_margin_top(16.)
                        .finish(),
                )
                .finish(),
            )
            .with_child(
                Container::new(
                    // Its room is there from the start, so that nothing moves when it comes.
                    ConstrainedBox::new(self.saved_line(appearance))
                        .with_height(appearance.ui_font_size() * 1.5)
                        .finish(),
                )
                .with_margin_top(8.)
                .with_margin_bottom(8.)
                .finish(),
            )
            .with_child(buttons)
            .finish();
        let mut dialog = Container::new(content)
            .with_uniform_padding(PADDING)
            .with_background(theme.surface_1());
        if let Some(radius) = styles.border_radius {
            dialog = dialog.with_corner_radius(radius);
        }
        if let Some(color) = styles.border_color {
            dialog = dialog.with_border(Border::all(1.).with_border_fill(color));
        }
        let dialog = ConstrainedBox::new(dialog.finish())
            .with_max_width(SIZE.0)
            .with_max_height(SIZE.1)
            .finish();

        // What is behind it is dimmed and takes no clicks.
        Container::new(
            Align::new(Container::new(dialog).with_uniform_margin(MARGIN).finish()).finish(),
        )
        .with_background_color(Fill::blur().into())
        .with_corner_radius(app.windows().window_corner_radius())
        .finish()
    }
}

#[cfg(test)]
#[path = "failure_dialog_tests.rs"]
mod tests;

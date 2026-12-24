// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The dialog that puts ssh's questions to the user: whether to trust a host key, a
//! password, a key's passphrase, what a server asks on its own, and, before a connection
//! starts, who to log in as when the profile names nobody; and, after ssh refused a host
//! whose key changed, whether to accept the new key. One question is shown at a
//! time, centred over the dimmed workspace; the next appears when it is answered.

use std::collections::VecDeque;

use pathfinder_color::ColorU;
use pathfinder_geometry::vector::vec2f;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::Fill;
use warpui::elements::{
    Align, Border, ChildAnchor, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment,
    DropShadow, Flex, Hoverable, MainAxisAlignment, MainAxisSize, MouseStateHandle,
    OffsetPositioning, ParentAnchor, ParentElement, ParentOffsetBounds, Radius, Shrinkable, Stack,
    Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::keymap::FixedBinding;
use warpui::platform::Cursor;
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::{
    AppContext, Element, Entity, FocusContext, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};
use zap_ng_ssh_manager::profiles::{
    ChangedHostKeyChoice, Profile, PromptChoice, PromptInput, Question, REMEMBER_BY_DEFAULT,
    SshPrompt, links_in, offers_remember, prompt_input, saved_secret_was_rejected,
};

use super::{ChangedHostKeyQuestion, SshAskpass, SshAskpassEvent, SshLaunchPlacement, widgets};
use crate::editor::{
    EditorView, Event as EditorEvent, SingleLineEditorOptions, TextColors, TextOptions,
};

const DIALOG_WIDTH: f32 = 460.;
const DIALOG_PADDING: f32 = 24.;
const CONTENT_WIDTH: f32 = DIALOG_WIDTH - 2. * DIALOG_PADDING;
const SECTION_GAP: f32 = 12.;
const STACKED_BUTTON_HEIGHT: f32 = 32.;
const ROW_BUTTON_WIDTH: f32 = 88.;
const ROW_BUTTON_HEIGHT: f32 = 30.;

pub fn init(app: &mut AppContext) {
    use warpui::keymap::macros::*;

    app.register_fixed_bindings([
        FixedBinding::new("enter", SshPromptAction::KeyEnter, id!("SshPromptView")),
        FixedBinding::new("escape", SshPromptAction::KeyEscape, id!("SshPromptView")),
    ]);
}

/// A profile about to be connected to that names no user: who to log in as is asked first.
#[derive(Clone, Debug)]
pub struct UsernameRequest {
    pub profile: Profile,
    /// Passed back with the answer: whether the launch counts among the recent ones.
    pub note_recent: bool,
    /// Passed back with the answer: where the session opens.
    pub placement: SshLaunchPlacement,
    /// The profile's name and host, for the dialog.
    pub profile_name: String,
    pub host: String,
}

/// What the dialog is showing.
#[derive(Clone, Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "Keep the existing by-value variant types."
)]
enum Shown {
    Username(UsernameRequest),
    Question(Question),
    /// A host whose key is no longer the one known: ssh has refused it already.
    ChangedHostKey(ChangedHostKeyQuestion),
}

impl Shown {
    fn input(&self) -> PromptInput {
        match self {
            Shown::Username(_) => PromptInput::Plain,
            Shown::Question(question) => prompt_input(&question.prompt),
            Shown::ChangedHostKey(_) => PromptInput::None,
        }
    }

    fn profile_name(&self) -> &str {
        match self {
            Shown::Username(request) => &request.profile_name,
            Shown::Question(question) => &question.profile_name,
            Shown::ChangedHostKey(question) => &question.profile_name,
        }
    }

    fn title(&self) -> String {
        match self {
            Shown::Username(_) => crate::t!("ssh-profiles-prompt-username-title"),
            Shown::ChangedHostKey(_) => crate::t!("ssh-profiles-prompt-host-key-title"),
            Shown::Question(question) => match &question.prompt {
                SshPrompt::HostKey { .. } => crate::t!("ssh-profiles-prompt-host-key-title"),
                SshPrompt::Password { .. } => crate::t!("ssh-profiles-prompt-password-title"),
                SshPrompt::Passphrase { .. } => crate::t!("ssh-profiles-prompt-passphrase-title"),
                SshPrompt::Confirm { .. } => crate::t!("ssh-profiles-prompt-confirm-title"),
                SshPrompt::Other { .. } => crate::t!("ssh-profiles-prompt-interactive-title"),
                SshPrompt::SecurityKeyTouch { .. } => {
                    crate::t!("ssh-profiles-prompt-security-key-title")
                }
            },
        }
    }

    /// The text inside the empty field.
    fn placeholder(&self) -> String {
        match self {
            Shown::Username(request) => crate::t!(
                "ssh-profiles-prompt-username-placeholder",
                host = request.host.clone()
            ),
            Shown::Question(question) => match &question.prompt {
                SshPrompt::Password { user, host } if user.is_empty() => crate::t!(
                    "ssh-profiles-prompt-password-placeholder-no-user",
                    host = host.clone()
                ),
                SshPrompt::Password { user, host } => crate::t!(
                    "ssh-profiles-prompt-password-placeholder",
                    user = user.clone(),
                    host = host.clone()
                ),
                SshPrompt::Passphrase { .. } => crate::t!("ssh-profiles-prompt-passphrase-title"),
                SshPrompt::Other { .. } => crate::t!("ssh-profiles-prompt-response"),
                SshPrompt::HostKey { .. }
                | SshPrompt::Confirm { .. }
                | SshPrompt::SecurityKeyTouch { .. } => String::new(),
            },
            Shown::ChangedHostKey(_) => String::new(),
        }
    }

    /// Why the question is asked again, when a saved secret was tried first.
    fn rejected_notice(&self) -> Option<String> {
        let Shown::Question(question) = self else {
            return None;
        };
        if !saved_secret_was_rejected(question) {
            return None;
        }
        Some(match question.prompt {
            SshPrompt::Passphrase { .. } => {
                crate::t!("ssh-profiles-prompt-saved-passphrase-rejected")
            }
            _ => crate::t!("ssh-profiles-prompt-saved-password-rejected"),
        })
    }

    /// The label of the box that saves the answer, when the dialog has one.
    fn remember_label(&self) -> Option<String> {
        let Shown::Question(question) = self else {
            return None;
        };
        if !offers_remember(question) {
            return None;
        }
        Some(match question.prompt {
            // The server's own question for a password, as in Tabby's panel for it.
            SshPrompt::Other { .. } => crate::t!("ssh-profiles-prompt-save-password"),
            _ => crate::t!("ssh-profiles-prompt-remember"),
        })
    }

    /// The web addresses in the server's text, offered as links.
    fn links(&self) -> Vec<String> {
        match self {
            Shown::Question(Question {
                prompt: SshPrompt::Other { text } | SshPrompt::Confirm { text },
                ..
            }) => links_in(text),
            _ => Vec::new(),
        }
    }

    /// What Enter chooses in a dialog without a field: its first button. A changed host
    /// key is accepted by a click alone, so Enter chooses nothing there.
    fn first_button(&self) -> Option<PromptChoice> {
        match self {
            Shown::Question(Question {
                prompt: SshPrompt::HostKey { .. },
                ..
            }) => Some(PromptChoice::AcceptAndRemember),
            Shown::Question(Question {
                prompt: SshPrompt::Confirm { .. },
                ..
            }) => Some(PromptChoice::Yes),
            // Its one button hides it.
            Shown::Question(Question {
                prompt: SshPrompt::SecurityKeyTouch { .. },
                ..
            }) => Some(PromptChoice::Decline),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum SshPromptEvent {
    /// A dialog appeared, or another took its place.
    Changed,
    /// The last dialog was answered: nothing is shown any more.
    Closed,
    /// The user said who to log in as; `None` when they declined or named nobody.
    Username {
        request: Box<UsernameRequest>,
        user: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SshPromptAction {
    /// Enter and Escape pressed while no field has the focus. With a field, the field
    /// reports them itself.
    KeyEnter,
    KeyEscape,
    Submit,
    Cancel,
    AcceptAndRemember,
    AcceptOnce,
    Yes,
    ToggleRemember,
}

#[derive(Default)]
struct MouseStates {
    backdrop: MouseStateHandle,
    first_button: MouseStateHandle,
    second_button: MouseStateHandle,
    third_button: MouseStateHandle,
    remember_box: MouseStateHandle,
    remember_label: MouseStateHandle,
    links: Vec<MouseStateHandle>,
}

pub struct SshPromptView {
    shown: Option<Shown>,
    /// Profiles waiting to be asked for their user, after the dialog now shown.
    usernames: VecDeque<UsernameRequest>,
    /// Whether the box that saves the answer is ticked, for the dialog now shown.
    remember: bool,
    /// The field that hides what is typed and the one that shows it; a dialog uses one.
    secret_editor: ViewHandle<EditorView>,
    plain_editor: ViewHandle<EditorView>,
    mouse_states: MouseStates,
}

fn make_editor(is_password: bool, ctx: &mut ViewContext<SshPromptView>) -> ViewHandle<EditorView> {
    let editor = ctx.add_typed_action_view(move |ctx| {
        let options = {
            let appearance = Appearance::as_ref(ctx);
            let theme = appearance.theme();
            SingleLineEditorOptions {
                is_password,
                text: TextOptions {
                    font_size_override: Some(appearance.ui_font_size()),
                    font_family_override: Some(appearance.ui_font_family()),
                    text_colors_override: Some(TextColors {
                        default_color: theme.active_ui_text_color(),
                        disabled_color: theme.disabled_ui_text_color(),
                        hint_color: theme.disabled_ui_text_color(),
                    }),
                    ..Default::default()
                },
                ..Default::default()
            }
        };
        EditorView::single_line(options, ctx)
    });
    ctx.subscribe_to_view(&editor, |me, _, event, ctx| match event {
        EditorEvent::Enter => me.choose(SshPromptAction::Submit, ctx),
        EditorEvent::Escape => me.choose(SshPromptAction::Cancel, ctx),
        _ => {}
    });
    editor
}

/// The text of ssh's yes-or-no question as the parts drawn one under the other, each with
/// whether it is a key's fingerprint: a fingerprint (`SHA256:...`, `MD5:...`) is taken out
/// of its line, without the full stop ssh ends the sentence with.
pub(super) fn confirm_parts(text: &str) -> Vec<(String, bool)> {
    let mut parts: Vec<(String, bool)> = Vec::new();
    for line in text.lines() {
        let mut plain: Vec<&str> = Vec::new();
        let mut fingerprints = Vec::new();
        for word in line.split_whitespace() {
            if word.starts_with("SHA256:") || word.starts_with("MD5:") {
                fingerprints.push(word.trim_end_matches('.').to_string());
            } else {
                plain.push(word);
            }
        }
        if !plain.is_empty() {
            parts.push((plain.join(" "), false));
        }
        parts.extend(
            fingerprints
                .into_iter()
                .map(|fingerprint| (fingerprint, true)),
        );
    }
    parts
}

impl SshPromptView {
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        ctx.subscribe_to_model(&SshAskpass::handle(ctx), |me, _, event, ctx| match event {
            SshAskpassEvent::PendingChanged => me.sync(ctx),
            // The answer is for whoever connects again.
            SshAskpassEvent::ChangedHostKeyAnswered { .. } => {}
        });
        let mut view = Self {
            shown: None,
            usernames: VecDeque::new(),
            remember: REMEMBER_BY_DEFAULT,
            secret_editor: make_editor(true, ctx),
            plain_editor: make_editor(false, ctx),
            mouse_states: MouseStates::default(),
        };
        // A question may already be waiting when this window opens.
        view.sync(ctx);
        view
    }

    /// Whether a dialog is to be drawn.
    pub fn is_showing(&self) -> bool {
        self.shown.is_some()
    }

    /// The question of ssh's now shown, if the dialog is for one.
    #[cfg(feature = "integration_tests")]
    pub fn shown_question(&self) -> Option<&SshPrompt> {
        match self.shown.as_ref()? {
            Shown::Question(question) => Some(&question.prompt),
            Shown::Username(_) | Shown::ChangedHostKey(_) => None,
        }
    }

    /// The title of the dialog now shown.
    #[cfg(feature = "integration_tests")]
    pub fn shown_title(&self) -> Option<String> {
        self.shown.as_ref().map(Shown::title)
    }

    /// Asks who to log in as, once the dialogs before this one are answered.
    pub fn ask_username(&mut self, request: UsernameRequest, ctx: &mut ViewContext<Self>) {
        self.usernames.push_back(request);
        self.sync(ctx);
    }

    /// The profile whose user name is being asked for.
    #[cfg(test)]
    pub(crate) fn shown_username_request(&self) -> Option<&UsernameRequest> {
        match self.shown.as_ref()? {
            Shown::Username(request) => Some(request),
            _ => None,
        }
    }

    fn editor(&self) -> Option<&ViewHandle<EditorView>> {
        match self.shown.as_ref()?.input() {
            PromptInput::None => None,
            PromptInput::Masked => Some(&self.secret_editor),
            PromptInput::Plain => Some(&self.plain_editor),
        }
    }

    /// Keeps the dialog on its question while that one still waits, so that what is typed
    /// into it survives other questions arriving; moves on to the next one when it was
    /// answered, here or in another window.
    fn sync(&mut self, ctx: &mut ViewContext<Self>) {
        let still_waiting = match &self.shown {
            Some(Shown::Username(_)) => true,
            Some(Shown::Question(question)) => SshAskpass::as_ref(ctx).is_pending(question.id),
            Some(Shown::ChangedHostKey(question)) => {
                SshAskpass::as_ref(ctx).is_changed_host_key_pending(question.id)
            }
            None => false,
        };
        if still_waiting {
            return;
        }
        let was_showing = self.shown.is_some();
        let next = match self.usernames.pop_front() {
            Some(request) => Some(Shown::Username(request)),
            None => {
                let askpass = SshAskpass::as_ref(ctx);
                askpass
                    .first_pending()
                    .cloned()
                    .map(Shown::Question)
                    .or_else(|| {
                        askpass
                            .first_changed_host_key()
                            .cloned()
                            .map(Shown::ChangedHostKey)
                    })
            }
        };
        self.show(next, ctx);
        if self.shown.is_some() {
            ctx.emit(SshPromptEvent::Changed);
        } else if was_showing {
            ctx.emit(SshPromptEvent::Closed);
        }
        ctx.notify();
    }

    /// Starts a dialog afresh: empty fields (nothing typed for one question reaches the
    /// next), the saved secret filled in when it was rejected, the box at its default, and
    /// the focus on the field or, without one, on the dialog for its keys.
    fn show(&mut self, next: Option<Shown>, ctx: &mut ViewContext<Self>) {
        self.shown = next;
        self.remember = REMEMBER_BY_DEFAULT;
        for editor in [&self.secret_editor, &self.plain_editor] {
            editor.update(ctx, |editor, ctx| {
                editor.clear_buffer_and_reset_undo_stack(ctx);
            });
        }
        let Some(shown) = &self.shown else {
            self.mouse_states.links.clear();
            return;
        };
        self.mouse_states
            .links
            .resize_with(shown.links().len(), MouseStateHandle::default);
        let placeholder = shown.placeholder();
        let prefill = match shown {
            Shown::Question(question) => question.prefill.clone(),
            Shown::Username(_) | Shown::ChangedHostKey(_) => None,
        };
        match self.editor().cloned() {
            Some(editor) => {
                editor.update(ctx, |editor, ctx| {
                    editor.set_placeholder_text(placeholder, ctx);
                    if let Some(prefill) = &prefill {
                        editor.set_buffer_text(prefill, ctx);
                        // Typing replaces the rejected secret.
                        editor.select_all(ctx);
                    }
                });
                ctx.focus(&editor);
            }
            None => ctx.focus_self(),
        }
    }

    fn typed_text(&self, app: &AppContext) -> String {
        self.editor()
            .map(|editor| editor.as_ref(app).buffer_text(app))
            .unwrap_or_default()
    }

    fn choose(&mut self, action: SshPromptAction, ctx: &mut ViewContext<Self>) {
        let Some(shown) = self.shown.clone() else {
            return;
        };
        let has_field = shown.input() != PromptInput::None;
        let choice = match action {
            SshPromptAction::ToggleRemember => {
                self.remember = !self.remember;
                ctx.notify();
                return;
            }
            SshPromptAction::KeyEnter if has_field => return,
            SshPromptAction::KeyEscape if has_field => return,
            SshPromptAction::KeyEnter => match shown.first_button() {
                Some(choice) => choice,
                None => return,
            },
            SshPromptAction::KeyEscape | SshPromptAction::Cancel => PromptChoice::Decline,
            SshPromptAction::Submit => PromptChoice::Submit(self.typed_text(ctx)),
            SshPromptAction::AcceptAndRemember => PromptChoice::AcceptAndRemember,
            SshPromptAction::AcceptOnce => PromptChoice::AcceptOnce,
            SshPromptAction::Yes => PromptChoice::Yes,
        };
        match shown {
            Shown::Username(request) => {
                let user = match choice {
                    PromptChoice::Submit(text) => {
                        Some(text.trim().to_string()).filter(|user| !user.is_empty())
                    }
                    _ => None,
                };
                self.shown = None;
                ctx.emit(SshPromptEvent::Username {
                    request: Box::new(request),
                    user,
                });
            }
            Shown::Question(question) => {
                let remember = self.remember;
                SshAskpass::handle(ctx).update(ctx, |askpass, ctx| {
                    askpass.choose(question.id, &choice, remember, ctx);
                });
            }
            Shown::ChangedHostKey(question) => {
                let choice = match choice {
                    PromptChoice::AcceptAndRemember => ChangedHostKeyChoice::AcceptAndRemember,
                    PromptChoice::AcceptOnce => ChangedHostKeyChoice::AcceptOnce,
                    PromptChoice::Decline => ChangedHostKeyChoice::Disconnect,
                    // The dialog has no such button.
                    PromptChoice::Yes | PromptChoice::Submit(_) => return,
                };
                SshAskpass::handle(ctx).update(ctx, |askpass, ctx| {
                    askpass.choose_changed_host_key(question.id, choice, ctx);
                });
            }
        }
        self.sync(ctx);
    }

    fn render_header(&self, shown: &Shown, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let title = Text::new_inline(
            shown.title(),
            appearance.ui_font_family(),
            appearance.ui_font_heading_3(),
        )
        .with_color(theme.active_ui_text_color().into())
        .with_style(Properties::default().weight(Weight::Bold))
        .finish();
        let mut row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(SECTION_GAP)
            .with_child(title);
        let profile_name = shown.profile_name();
        if !profile_name.is_empty() {
            // The profile the question belongs to, as a chip of its own beside the title.
            let muted = theme.sub_text_color(theme.surface_2());
            let chip = Flex::row()
                .with_main_axis_size(MainAxisSize::Min)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(6.)
                .with_child(widgets::icon(Icon::Server01, muted, 14.))
                .with_child(
                    Shrinkable::new(
                        1.,
                        Text::new_inline(
                            profile_name.to_string(),
                            appearance.ui_font_family(),
                            appearance.ui_font_size(),
                        )
                        .with_color(muted.into())
                        .finish(),
                    )
                    .finish(),
                )
                .finish();
            row.add_child(
                Shrinkable::new(
                    1.,
                    Align::new(
                        Container::new(chip)
                            .with_vertical_padding(3.)
                            .with_horizontal_padding(8.)
                            .with_background(theme.surface_2())
                            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
                            .finish(),
                    )
                    .right()
                    .finish(),
                )
                .finish(),
            );
        }
        row.finish()
    }

    fn paragraph(text: &str, color: Fill, appearance: &Appearance) -> Box<dyn Element> {
        Text::new(
            text.to_string(),
            appearance.ui_font_family(),
            appearance.ui_font_size(),
        )
        .with_color(color.into())
        .finish()
    }

    fn monospace(text: &str, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        Text::new(
            text.to_string(),
            appearance.monospace_font_family(),
            appearance.ui_font_size(),
        )
        .with_color(theme.main_text_color(theme.background()).into())
        .finish()
    }

    /// A key's type in a badge of `color`, and its fingerprint, under `label`.
    fn render_fingerprint(
        label: String,
        key_type: &str,
        fingerprint: &str,
        color: ColorU,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let badge = Container::new(
            Text::new_inline(
                key_type.to_string(),
                appearance.ui_font_family(),
                appearance.ui_font_footnote(),
            )
            .with_color(color)
            .with_style(Properties::default().weight(Weight::Bold))
            .finish(),
        )
        .with_vertical_padding(2.)
        .with_horizontal_padding(6.)
        .with_background(Fill::Solid(color).with_opacity(15))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
        .finish();
        // The key's type stands beside the label, so the fingerprint has the whole width
        // of the dialog and stays on one line.
        let heading = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_child(Self::paragraph(
                &label,
                theme.sub_text_color(theme.background()),
                appearance,
            ))
            .with_child(badge)
            .finish();
        Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(6.)
            .with_child(heading)
            .with_child(Self::monospace(fingerprint, appearance))
            .finish()
    }

    fn render_host_name(host: &str, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        Text::new(
            host.to_string(),
            appearance.ui_font_family(),
            appearance.ui_font_subheading(),
        )
        .with_color(theme.main_text_color(theme.background()).into())
        .finish()
    }

    /// The host and its key: what the user compares before trusting it.
    fn render_host_key(
        &self,
        host: &str,
        key_type: &str,
        fingerprint: &str,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(6.)
            .with_child(Self::render_host_name(host, appearance))
            .with_child(Self::render_fingerprint(
                crate::t!("ssh-profiles-prompt-host-key-current"),
                key_type,
                fingerprint,
                appearance.theme().ui_green_color(),
                appearance,
            ))
            .finish()
    }

    /// A host whose key changed: the warning, the key known until now and the key the
    /// host sent, for the user to compare.
    fn render_changed_host_key(
        &self,
        question: &ChangedHostKeyQuestion,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let red = theme.ui_error_color();
        let warning = Text::new(
            crate::t!("ssh-profiles-prompt-host-key-changed-warning"),
            appearance.ui_font_family(),
            appearance.ui_font_size(),
        )
        .with_color(red)
        .with_style(Properties::default().weight(Weight::Bold))
        .finish();
        let alert = Container::new(
            Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Start)
                .with_spacing(10.)
                .with_child(widgets::icon(Icon::AlertTriangle, Fill::Solid(red), 16.))
                .with_child(
                    Shrinkable::new(
                        1.,
                        Flex::column()
                            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                            .with_spacing(4.)
                            .with_child(warning)
                            .with_child(Self::paragraph(
                                &crate::t!("ssh-profiles-prompt-host-key-changed-explanation"),
                                theme.main_text_color(theme.background()),
                                appearance,
                            ))
                            .finish(),
                    )
                    .finish(),
                )
                .finish(),
        )
        .with_uniform_padding(12.)
        .with_background(Fill::Solid(red).with_opacity(15))
        .with_border(Border::all(1.).with_border_color(red))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
        .finish();

        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(SECTION_GAP)
            .with_child(alert)
            .with_child(Self::render_host_name(&question.changed.host, appearance));
        if let Some(known) = &question.last_known {
            column.add_child(Self::render_fingerprint(
                crate::t!("ssh-profiles-prompt-host-key-last-known"),
                &known.key_type,
                &known.fingerprint,
                red,
                appearance,
            ));
        }
        column
            .with_child(Self::render_fingerprint(
                crate::t!("ssh-profiles-prompt-host-key-current"),
                &question.changed.key_type,
                &question.changed.fingerprint,
                theme.ui_green_color(),
                appearance,
            ))
            .finish()
    }

    fn render_field(
        &self,
        editor: &ViewHandle<EditorView>,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        appearance
            .ui_builder()
            .text_input(editor.clone())
            .with_style(widgets::input_styles(theme, false))
            .build()
            .finish()
    }

    fn render_remember(&self, label: String, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let checkbox = appearance
            .ui_builder()
            .checkbox(self.mouse_states.remember_box.clone(), Some(12.))
            .with_style(UiComponentStyles {
                margin: Some(Coords::uniform(0.)),
                ..Default::default()
            })
            .check(self.remember)
            .build()
            .with_cursor(Cursor::PointingHand)
            .on_click(|ctx, _, _| ctx.dispatch_typed_action(SshPromptAction::ToggleRemember))
            .finish();
        let label = Text::new_inline(
            label,
            appearance.ui_font_family(),
            appearance.ui_font_size(),
        )
        .with_color(theme.main_text_color(theme.background()).into())
        .finish();
        // The label ticks the box too.
        let label = Hoverable::new(self.mouse_states.remember_label.clone(), move |_| label)
            .with_cursor(Cursor::PointingHand)
            .on_click(|ctx, _, _| ctx.dispatch_typed_action(SshPromptAction::ToggleRemember))
            .finish();
        Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_child(checkbox)
            .with_child(label)
            .finish()
    }

    fn stacked_button(
        variant: ButtonVariant,
        state: &MouseStateHandle,
        label: String,
        action: SshPromptAction,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        appearance
            .ui_builder()
            .button(variant, state.clone())
            .with_centered_text_label(label)
            .with_style(UiComponentStyles {
                width: Some(CONTENT_WIDTH),
                height: Some(STACKED_BUTTON_HEIGHT),
                ..Default::default()
            })
            .build()
            .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action))
            .finish()
    }

    /// A button of a dialog's closing row.
    fn row_button(
        variant: ButtonVariant,
        state: &MouseStateHandle,
        label: String,
        action: SshPromptAction,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        appearance
            .ui_builder()
            .button(variant, state.clone())
            .with_centered_text_label(label)
            .with_style(UiComponentStyles {
                width: Some(ROW_BUTTON_WIDTH),
                height: Some(ROW_BUTTON_HEIGHT),
                ..Default::default()
            })
            .build()
            .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action))
            .finish()
    }

    /// The closing row of a dialog: the declining button, then the accepting one.
    fn button_row(
        &self,
        decline: String,
        accept: String,
        accept_action: SshPromptAction,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::End)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_child(Self::row_button(
                ButtonVariant::Secondary,
                &self.mouse_states.second_button,
                decline,
                SshPromptAction::Cancel,
                appearance,
            ))
            .with_child(Self::row_button(
                ButtonVariant::Accent,
                &self.mouse_states.first_button,
                accept,
                accept_action,
                appearance,
            ))
            .finish()
    }

    fn render_dialog(&self, shown: &Shown, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let main_text = theme.main_text_color(theme.background());
        let mut column = Flex::column()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(SECTION_GAP)
            .with_child(self.render_header(shown, appearance));

        // What is asked, above the field or the buttons.
        if let Shown::Question(question) = shown {
            match &question.prompt {
                SshPrompt::HostKey {
                    host,
                    key_type,
                    fingerprint,
                } => {
                    column.add_child(self.render_host_key(host, key_type, fingerprint, appearance))
                }
                SshPrompt::Passphrase { key } => column.add_child(Self::monospace(key, appearance)),
                SshPrompt::Confirm { text } => {
                    // ssh's question, with a key's fingerprint set apart as in the host
                    // key dialog.
                    for (part, is_fingerprint) in confirm_parts(text) {
                        column.add_child(if is_fingerprint {
                            Self::monospace(&part, appearance)
                        } else {
                            Self::paragraph(&part, main_text, appearance)
                        });
                    }
                }
                SshPrompt::Other { text } => {
                    // The server's text as it is.
                    column.add_child(Self::paragraph(text, main_text, appearance));
                }
                SshPrompt::SecurityKeyTouch {
                    key_type,
                    fingerprint,
                } => column.add_child(Self::render_fingerprint(
                    crate::t!("ssh-profiles-prompt-security-key-fingerprint"),
                    key_type,
                    fingerprint,
                    theme.ui_green_color(),
                    appearance,
                )),
                SshPrompt::Password { .. } => {}
            }
        }
        if let Shown::ChangedHostKey(question) = shown {
            column.add_child(self.render_changed_host_key(question, appearance));
        }
        for (link, state) in shown.links().into_iter().zip(&self.mouse_states.links) {
            column.add_child(
                Align::new(
                    appearance
                        .ui_builder()
                        .link(link.clone(), Some(link), None, state.clone())
                        .soft_wrap(true)
                        .build()
                        .finish(),
                )
                .left()
                .finish(),
            );
        }
        if let Some(notice) = shown.rejected_notice() {
            column.add_child(
                Text::new(
                    notice,
                    appearance.ui_font_family(),
                    appearance.ui_font_size(),
                )
                .with_color(theme.ui_error_color())
                .finish(),
            );
        }
        if let Some(editor) = self.editor() {
            column.add_child(self.render_field(editor, appearance));
        }
        if let Some(label) = shown.remember_label() {
            column.add_child(
                Align::new(self.render_remember(label, appearance))
                    .left()
                    .finish(),
            );
        }

        let buttons = match shown {
            // The same three buttons as for a host seen for the first time, drawn the other
            // way round in weight: accepting is the dangerous answer here.
            Shown::ChangedHostKey(_) => Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_spacing(8.)
                .with_child(Self::stacked_button(
                    ButtonVariant::Error,
                    &self.mouse_states.first_button,
                    crate::t!("ssh-profiles-prompt-host-key-accept-remember"),
                    SshPromptAction::AcceptAndRemember,
                    appearance,
                ))
                .with_child(Self::stacked_button(
                    ButtonVariant::Secondary,
                    &self.mouse_states.second_button,
                    crate::t!("ssh-profiles-prompt-host-key-accept-once"),
                    SshPromptAction::AcceptOnce,
                    appearance,
                ))
                .with_child(Self::stacked_button(
                    ButtonVariant::Accent,
                    &self.mouse_states.third_button,
                    crate::t!("ssh-profiles-prompt-host-key-disconnect"),
                    SshPromptAction::Cancel,
                    appearance,
                ))
                .finish(),
            Shown::Question(Question {
                prompt: SshPrompt::HostKey { .. },
                ..
            }) => Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_spacing(8.)
                .with_child(Self::stacked_button(
                    ButtonVariant::Accent,
                    &self.mouse_states.first_button,
                    crate::t!("ssh-profiles-prompt-host-key-accept-remember"),
                    SshPromptAction::AcceptAndRemember,
                    appearance,
                ))
                .with_child(Self::stacked_button(
                    ButtonVariant::Secondary,
                    &self.mouse_states.second_button,
                    crate::t!("ssh-profiles-prompt-host-key-accept-once"),
                    SshPromptAction::AcceptOnce,
                    appearance,
                ))
                .with_child(Self::stacked_button(
                    ButtonVariant::Error,
                    &self.mouse_states.third_button,
                    crate::t!("ssh-profiles-prompt-host-key-disconnect"),
                    SshPromptAction::Cancel,
                    appearance,
                ))
                .finish(),
            Shown::Question(Question {
                prompt: SshPrompt::Confirm { .. },
                ..
            }) => self.button_row(
                crate::t!("common-no"),
                crate::t!("common-yes"),
                SshPromptAction::Yes,
                appearance,
            ),
            // ssh waits for the key alone: there is nothing to answer.
            Shown::Question(Question {
                prompt: SshPrompt::SecurityKeyTouch { .. },
                ..
            }) => Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_main_axis_alignment(MainAxisAlignment::End)
                .with_child(Self::row_button(
                    ButtonVariant::Secondary,
                    &self.mouse_states.first_button,
                    crate::t!("common-hide"),
                    SshPromptAction::Cancel,
                    appearance,
                ))
                .finish(),
            _ => self.button_row(
                crate::t!("common-cancel"),
                crate::t!("common-ok"),
                SshPromptAction::Submit,
                appearance,
            ),
        };
        column.add_child(Container::new(buttons).with_margin_top(4.).finish());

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

impl Entity for SshPromptView {
    type Event = SshPromptEvent;
}

impl View for SshPromptView {
    fn ui_name() -> &'static str {
        "SshPromptView"
    }

    fn on_focus(&mut self, focus_ctx: &FocusContext, ctx: &mut ViewContext<Self>) {
        // The keys of a dialog with a field belong to the field.
        if focus_ctx.is_self_focused()
            && let Some(editor) = self.editor().cloned()
        {
            ctx.focus(&editor);
        }
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let Some(shown) = &self.shown else {
            return Flex::column().finish();
        };
        let appearance = Appearance::as_ref(app);
        let mut stack = Stack::new();
        stack.add_positioned_child(
            self.render_dialog(shown, appearance),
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
        // Clicks beside the dialog stop here: the workspace under it stays as it is until
        // the question is answered.
        Hoverable::new(self.mouse_states.backdrop.clone(), move |_| dimmed)
            .on_mouse_down(|_, _, _| {})
            .finish()
    }
}

impl TypedActionView for SshPromptView {
    type Action = SshPromptAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        self.choose(*action, ctx);
    }
}

#[cfg(test)]
#[path = "prompt_view_tests.rs"]
mod tests;

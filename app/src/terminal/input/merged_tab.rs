// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Tab when it both accepts autosuggestions and completes. The autosuggestion and the
//! completions make one list of candidates; the first that goes on from what is typed is shown as
//! gray text, a short press of Tab takes it and a long press opens the menu. The rules, the steps
//! a press goes through and the states are in `docs/design/tab-key.md`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use futures::stream::AbortHandle;
use instant::Instant;
use string_offset::ByteOffset;
use vim::vim::VimMode;
use warp_completer::completer::{
    self, CompleterOptions, CompletionsFallbackStrategy, MatchStrategy, MatchType,
    PreparedSuggestion, Priority, Suggestion, SuggestionResults, SuggestionType,
};
use warp_completer::meta::Span;
use warp_features::FeatureFlag;
use warpui::r#async::Timer;
use warpui::keymap::Keystroke;
use warpui::{AppContext, Event, SingletonEntity, ViewContext, WeakViewHandle};

use super::{
    CompletionSources, CompletionsTrigger, Executing, Input, InputSuggestionsMode,
    TabCompletionsMenuPosition, TerminalAction, is_tab_for_autosuggestions_and_completions,
    native_shell_suggestion_results, resolve_completion_sources,
};
use crate::completer::SessionContext;
use crate::editor::{
    AutosuggestionLocation, AutosuggestionType, EditOrigin, PlainTextEditorViewAction,
};
use crate::input_suggestions::TabCompletionsPreselectOption;
use crate::settings::InputSettings;

/// How long after the last edit the candidates are computed again.
pub(super) const DEBOUNCE: Duration = Duration::from_millis(50);

/// How long a Tab pressed before the candidates are ready waits for them.
pub(super) const WAIT_FOR_CANDIDATES: Duration = Duration::from_millis(300);

// --- The Tab key -------------------------------------------------------------------------------

#[derive(Default)]
struct TabKeyState {
    /// Whether Tab is down.
    held: bool,
    /// Whether the last press of Tab was the system's repeat of a held key.
    repeat: bool,
    /// The input that waits for Tab to be released, to take the gray text.
    waiting: Option<WeakViewHandle<Input>>,
}

thread_local! {
    static TAB_KEY: RefCell<TabKeyState> = RefCell::default();
}

fn is_plain_tab(keystroke: &Keystroke) -> bool {
    keystroke.key == "tab"
        && !keystroke.shift
        && !keystroke.ctrl
        && !keystroke.alt
        && !keystroke.cmd
        && !keystroke.meta
}

/// Follows the presses and releases of Tab. The app's event munger passes every window event
/// here before a key press is matched against keybindings, so the press is known when the input
/// handles Tab.
pub fn observe_key_event(event: &Event, ctx: &mut AppContext) {
    match event {
        Event::KeyDown {
            keystroke, details, ..
        } if is_plain_tab(keystroke) => {
            TAB_KEY.with_borrow_mut(|state| {
                state.held = true;
                state.repeat = details.is_repeat;
            });
        }
        Event::KeyUp { keystroke } if keystroke.key == "tab" => {
            let waiting = TAB_KEY.with_borrow_mut(|state| {
                state.held = false;
                state.repeat = false;
                state.waiting.take()
            });
            if let Some(input) = waiting.and_then(|input| input.upgrade(ctx)) {
                input.try_update(ctx, |input, ctx| input.merged_tab_released(ctx));
            }
        }
        _ => {}
    }
}

fn tab_press_is_repeat() -> bool {
    TAB_KEY.with_borrow(|state| state.held && state.repeat)
}

fn tab_is_held() -> bool {
    TAB_KEY.with_borrow(|state| state.held)
}

fn wait_for_tab_release(input: WeakViewHandle<Input>) {
    TAB_KEY.with_borrow_mut(|state| state.waiting = Some(input));
}

// --- Candidates ----------------------------------------------------------------------------------

/// One thing Tab can take.
#[derive(Clone, Debug)]
pub(super) struct Candidate {
    /// Where the text it replaces starts; the replaced text ends at the cursor.
    pub replacement_start: usize,
    /// The text that replaces the buffer from `replacement_start` to the cursor.
    pub replacement: String,
    /// Whether this is the autosuggestion, which is accepted through the editor.
    pub is_autosuggestion: bool,
    /// Whether `replacement` starts with what is typed of the word, so that it can be gray text.
    pub extends_typed: bool,
    /// The row it is shown as in the menu.
    pub prepared: PreparedSuggestion,
}

/// Where the word that ends at the cursor starts: after the last whitespace before it.
pub(super) fn word_start(before_cursor: &str) -> usize {
    before_cursor
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(index, c)| index + c.len_utf8())
}

/// The candidates for the text before the cursor: the autosuggestion first, given as the whole
/// text it would leave, when the cursor is at the end; then the completions that go on from what
/// is typed of the word, in the engine's order; then the others (another case, fuzzy matches).
/// A completion that would leave the same text as the autosuggestion is dropped.
pub(super) fn build_candidates(
    before_cursor: &str,
    at_end: bool,
    autosuggestion: Option<&str>,
    results: Option<&SuggestionResults>,
    path_separators: &[char],
) -> Vec<Candidate> {
    let replacement_start = results
        .map(|results| results.replacement_span.start())
        .filter(|start| before_cursor.is_char_boundary(*start))
        .unwrap_or_else(|| word_start(before_cursor));
    let typed = &before_cursor[replacement_start..];
    let kept = &before_cursor[..replacement_start];
    let autosuggestion = autosuggestion.filter(|full| {
        at_end && full.len() > before_cursor.len() && full.starts_with(before_cursor)
    });

    let mut candidates = Vec::new();
    if let Some(full) = autosuggestion {
        let replacement = full[replacement_start..].to_owned();
        candidates.push(Candidate {
            replacement_start,
            prepared: PreparedSuggestion {
                suggestion: Suggestion::with_same_display_and_replacement(
                    replacement.as_str(),
                    None,
                    SuggestionType::Argument,
                    Priority::default(),
                ),
                match_type: MatchType::Prefix {
                    is_case_sensitive: true,
                },
                matching_indices: Vec::new(),
            },
            replacement,
            is_autosuggestion: true,
            extends_typed: true,
        });
    }

    let Some(results) = results else {
        return candidates;
    };
    let (extending, others): (Vec<_>, Vec<_>) = results
        .prepare_for_query(typed, path_separators)
        .into_iter()
        // A completion that is the word as typed would change nothing but add a space.
        .filter(|prepared| prepared.suggestion.replacement.as_str() != typed)
        .filter(|prepared| {
            autosuggestion.is_none_or(|full| {
                let replacement = prepared.suggestion.replacement.as_str();
                full.len() != kept.len() + replacement.len()
                    || !full.starts_with(kept)
                    || !full.ends_with(replacement)
            })
        })
        .partition(|prepared| prepared.suggestion.replacement.starts_with(typed));
    for (prepared, extends_typed) in extending
        .into_iter()
        .map(|prepared| (prepared, true))
        .chain(others.into_iter().map(|prepared| (prepared, false)))
    {
        candidates.push(Candidate {
            replacement_start,
            replacement: prepared.suggestion.replacement.to_string(),
            is_autosuggestion: false,
            extends_typed,
            prepared,
        });
    }
    candidates
}

/// The candidate shown as gray text: the first that goes on past what is typed of the word.
pub(super) fn gray_index(candidates: &[Candidate], before_cursor: &str) -> Option<usize> {
    candidates.iter().position(|candidate| {
        candidate.extends_typed
            && candidate.replacement.len() > before_cursor.len() - candidate.replacement_start
    })
}

/// What a press of Tab with the cursor at the end does, once the candidates are known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PressAction {
    /// No candidates: the command is left as it is.
    Nothing,
    /// One candidate: it is taken as Tab goes down.
    Accept(usize),
    /// Several, one of them shown as gray text: released in time, Tab takes it; held, Tab opens
    /// the menu.
    TakeGrayOrHold(usize),
    /// Several and none shown as gray text, or one that only the menu shows.
    OpenMenu,
}

pub(super) fn press_action(candidates: &[Candidate], before_cursor: &str) -> PressAction {
    match candidates {
        [] => PressAction::Nothing,
        [only] if only.extends_typed => PressAction::Accept(0),
        _ => match gray_index(candidates, before_cursor) {
            Some(index) => PressAction::TakeGrayOrHold(index),
            None => PressAction::OpenMenu,
        },
    }
}

/// Whether accepting leaves a space after the text: the cursor is then at the end, and the text
/// does not end where more of a path or an option's value follows.
pub(super) fn takes_trailing_space(text: &str, path_separator: char) -> bool {
    !text.is_empty() && !text.ends_with(path_separator) && !text.ends_with('=')
}

// --- State ---------------------------------------------------------------------------------------

/// The input's text and cursor, which candidates are computed for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct EditorKey {
    pub text: String,
    pub cursor: usize,
}

impl EditorKey {
    fn before_cursor(&self) -> &str {
        &self.text[..self.cursor]
    }
}

struct Completions {
    key: EditorKey,
    results: Option<SuggestionResults>,
    /// Whether the specs gave nothing and the shell, not asked yet, can still be asked.
    shell_askable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waiting {
    Nothing,
    /// For the completions being computed, at most [`WAIT_FOR_CANDIDATES`].
    Candidates,
    /// For the shell's answer, which has no time limit; an edit drops it.
    Shell,
}

struct TabPress {
    id: u64,
    key: EditorKey,
    pressed_at: Instant,
    released: bool,
    waiting: Waiting,
}

struct MergedMenu {
    key: EditorKey,
    candidates: Vec<Candidate>,
    /// Whether it shows that the candidates are still being computed.
    loading: bool,
}

struct CompletionRequest {
    context: SessionContext,
    env_vars: Option<HashMap<String, String>>,
    sources: CompletionSources,
}

#[derive(Default)]
pub(super) struct MergedTabState {
    completions: Option<Completions>,
    computation: Option<(EditorKey, AbortHandle)>,
    /// Counts edits, so that a debounce started before the last edit does nothing.
    edit_generation: u64,
    debounce_pending: bool,
    /// The autosuggestion, as the whole text it would leave.
    autosuggestion: Option<String>,
    /// The gray text this mode put in the editor for a completion or a menu row, as the whole
    /// text it would leave.
    shown_gray: Option<String>,
    press: Option<TabPress>,
    next_press_id: u64,
    menu: Option<MergedMenu>,
    /// The state the menu was last closed in; the menu does not open by itself for it again.
    dismissed: Option<EditorKey>,
    last_edit_typed: bool,
    #[cfg(test)]
    pub(super) test_source: Option<TestSource>,
    #[cfg(test)]
    pub(super) computations_started: usize,
}

/// Completions for the text before the cursor, given by a test.
#[cfg(test)]
pub(super) type TestCompletions = Box<dyn Fn(&str) -> Option<SuggestionResults>>;

/// Completions for tests, given in place of the completer and the shell.
#[cfg(test)]
pub(super) struct TestSource {
    pub completions: TestCompletions,
    pub shell: Option<TestCompletions>,
    pub delay: Duration,
}

#[cfg(test)]
pub(super) fn reset_tab_key_for_test() {
    TAB_KEY.with_borrow_mut(|state| *state = TabKeyState::default());
}

// --- The input -----------------------------------------------------------------------------------

impl Input {
    /// Whether Tab is handled here: both bindings are on Tab, no workflow is loaded, Vim is not
    /// in normal or visual mode, and no menu other than this mode's completions menu is open.
    pub(super) fn merged_tab_applies(&self, ctx: &AppContext) -> bool {
        is_tab_for_autosuggestions_and_completions(ctx)
            && self.workflows_state.selected_workflow_state.is_none()
            && !matches!(
                self.editor.as_ref(ctx).vim_mode(ctx),
                Some(VimMode::Normal | VimMode::Visual(_))
            )
            && match self.suggestions_mode_model.as_ref(ctx).mode() {
                InputSuggestionsMode::Closed => true,
                InputSuggestionsMode::CompletionSuggestions { .. } => {
                    self.merged_tab.menu.is_some()
                }
                _ => false,
            }
    }

    fn merged_key(&self, ctx: &AppContext) -> EditorKey {
        let editor = self.editor.as_ref(ctx);
        EditorKey {
            text: editor.buffer_text(ctx),
            cursor: editor.start_byte_index_of_last_selection(ctx).as_usize(),
        }
    }

    fn merged_is_command(&self, ctx: &AppContext) -> bool {
        !self.ai_input_model.as_ref(ctx).input_type().is_ai()
    }

    fn merged_at_end(&self, ctx: &AppContext) -> bool {
        self.editor
            .as_ref(ctx)
            .single_cursor_at_buffer_end(false, ctx)
    }

    pub(super) fn merged_menu_is_open(&self, ctx: &AppContext) -> bool {
        self.merged_tab.menu.is_some()
            && matches!(
                self.suggestions_mode_model.as_ref(ctx).mode(),
                InputSuggestionsMode::CompletionSuggestions { .. }
            )
    }

    /// Whether this mode's menu is open and was filled for the text and cursor as they are.
    pub(super) fn merged_menu_is_current(&self, ctx: &AppContext) -> bool {
        self.merged_menu_is_open(ctx)
            && self
                .merged_tab
                .menu
                .as_ref()
                .is_some_and(|menu| !menu.loading && menu.key == self.merged_key(ctx))
    }

    /// Whether the candidates for the input as it is are known, with no computation pending.
    #[cfg(test)]
    pub(super) fn merged_candidates_settled(&self, ctx: &AppContext) -> bool {
        self.merged_tab.computation.is_none()
            && !self.merged_tab.debounce_pending
            && self.merged_ready(&self.merged_key(ctx)).is_some()
    }

    /// Whether completions are being computed.
    #[cfg(test)]
    pub(super) fn merged_is_computing(&self) -> bool {
        self.merged_tab.computation.is_some()
    }

    fn merged_ready(&self, key: &EditorKey) -> Option<&Completions> {
        self.merged_tab
            .completions
            .as_ref()
            .filter(|completions| completions.key == *key)
    }

    fn merged_candidates(&self, key: &EditorKey, ctx: &AppContext) -> Vec<Candidate> {
        let at_end = key.cursor == key.text.len() && self.merged_at_end(ctx);
        build_candidates(
            key.before_cursor(),
            at_end,
            self.merged_tab.autosuggestion.as_deref(),
            self.merged_ready(key)
                .and_then(|completions| completions.results.as_ref()),
            self.path_separators(ctx).all,
        )
    }

    /// The gray text the editor shows, as the whole text it would leave.
    fn merged_editor_gray(&self, ctx: &AppContext) -> Option<String> {
        let editor = self.editor.as_ref(ctx);
        editor
            .active_autosuggestion()
            .then(|| editor.current_autosuggestion_text())
            .flatten()
            .map(|rest| format!("{}{rest}", editor.buffer_text(ctx)))
    }

    fn merged_set_gray(&mut self, full: &str, ctx: &mut ViewContext<Self>) {
        let text = self.editor.as_ref(ctx).buffer_text(ctx);
        let Some(rest) = full
            .strip_prefix(text.as_str())
            .filter(|rest| !rest.is_empty())
        else {
            return;
        };
        if self.merged_editor_gray(ctx).as_deref() != Some(full) {
            self.editor.update(ctx, |editor, ctx| {
                editor.set_autosuggestion(
                    rest,
                    AutosuggestionLocation::EndOfBuffer,
                    AutosuggestionType::Command {
                        was_intelligent_autosuggestion: false,
                    },
                    ctx,
                );
            });
        }
    }

    fn merged_clear_gray(&mut self, ctx: &mut ViewContext<Self>) {
        if self.editor.as_ref(ctx).active_autosuggestion() {
            self.editor
                .update(ctx, |editor, ctx| editor.clear_autosuggestion(ctx));
        }
        self.merged_tab.shown_gray = None;
    }

    fn merged_set_pill(&mut self, count: Option<usize>, ctx: &mut ViewContext<Self>) {
        self.editor
            .update(ctx, |editor, ctx| editor.set_more_candidates(count, ctx));
    }

    /// Takes the editor's gray text as the autosuggestion when it was not put there by this
    /// mode, and forgets an autosuggestion that no longer goes on from the text.
    fn merged_capture_autosuggestion(&mut self, ctx: &AppContext) {
        let text = self.editor.as_ref(ctx).buffer_text(ctx);
        if let Some(full) = self.merged_editor_gray(ctx)
            && self.merged_tab.shown_gray.as_ref() != Some(&full)
            && !self.merged_menu_is_open(ctx)
        {
            self.merged_tab.autosuggestion = Some(full);
        }
        if self
            .merged_tab
            .autosuggestion
            .as_ref()
            .is_some_and(|full| full.len() <= text.len() || !full.starts_with(&text))
        {
            self.merged_tab.autosuggestion = None;
        }
    }

    /// Shows the first candidate that goes on from what is typed as gray text, and the count of
    /// the others after it, while the cursor is at the end of a command and no menu is open.
    pub(super) fn merged_refresh_gray(&mut self, ctx: &mut ViewContext<Self>) {
        if !self.merged_is_command(ctx) {
            self.merged_set_pill(None, ctx);
            return;
        }
        self.merged_capture_autosuggestion(ctx);
        if self.merged_menu_is_open(ctx) {
            self.merged_set_pill(None, ctx);
            return;
        }
        if !self.merged_at_end(ctx) {
            self.merged_set_pill(None, ctx);
            return;
        }
        let key = self.merged_key(ctx);
        let candidates = self.merged_candidates(&key, ctx);
        match gray_index(&candidates, &key.text) {
            Some(index) => {
                let candidate = &candidates[index];
                let full = format!(
                    "{}{}",
                    &key.text[..candidate.replacement_start],
                    candidate.replacement
                );
                self.merged_set_gray(&full, ctx);
                self.merged_tab.shown_gray = (!candidate.is_autosuggestion).then_some(full);
                let count = self
                    .merged_ready(&key)
                    .map(|_| candidates.len() - 1)
                    .filter(|count| *count > 0);
                self.merged_set_pill(count, ctx);
            }
            None => {
                if self.merged_editor_gray(ctx).is_some()
                    && self.merged_editor_gray(ctx) != self.merged_tab.autosuggestion
                {
                    self.merged_clear_gray(ctx);
                }
                self.merged_tab.shown_gray = None;
                self.merged_set_pill(None, ctx);
            }
        }
    }

    // --- Edits and computation -------------------------------------------------------------------

    /// Follows an edit of the input: drops a press and a computation made for the text before,
    /// closes the menu unless it opens by itself as you type, and computes the candidates again
    /// after [`DEBOUNCE`], or at once after an accept.
    pub(super) fn merged_tab_on_edit(&mut self, origin: EditOrigin, ctx: &mut ViewContext<Self>) {
        let state = &mut self.merged_tab;
        state.edit_generation += 1;
        state.press = None;
        if let Some((_, handle)) = state.computation.take() {
            handle.abort();
        }
        state.last_edit_typed = origin == EditOrigin::UserTyped;
        state.autosuggestion = None;
        self.merged_capture_autosuggestion(ctx);
        self.merged_set_pill(None, ctx);

        let accepted = matches!(
            self.editor.as_ref(ctx).get_last_action(ctx),
            Some(
                PlainTextEditorViewAction::AcceptCompletionSuggestion
                    | PlainTextEditorViewAction::AutoSuggestion
            )
        );
        if self.merged_menu_is_open(ctx)
            && (accepted || !self.is_completions_while_typing_turned_on(ctx))
        {
            self.merged_close_menu(ctx);
        }
        if accepted {
            self.merged_compute(ctx);
        } else {
            self.merged_schedule(ctx);
        }
    }

    fn merged_schedule(&mut self, ctx: &mut ViewContext<Self>) {
        let generation = self.merged_tab.edit_generation;
        self.merged_tab.debounce_pending = true;
        let _ = ctx.spawn(
            async move { Timer::after(DEBOUNCE).await },
            move |me, _, ctx| {
                if me.merged_tab.edit_generation == generation {
                    me.merged_tab.debounce_pending = false;
                    me.merged_compute(ctx);
                }
            },
        );
    }

    /// Follows a move of the cursor. Returns whether this mode's menu was open, in which case
    /// the move is not handled further: the menu closes when the cursor moved without an edit.
    pub(super) fn merged_tab_on_selection_changed(&mut self, ctx: &mut ViewContext<Self>) -> bool {
        let key = self.merged_key(ctx);
        let menu_was_open = self.merged_menu_is_open(ctx);
        if let Some(menu) = self.merged_tab.menu.as_ref()
            && menu_was_open
            && menu.key.text == key.text
            && menu.key.cursor != key.cursor
        {
            self.merged_close_menu(ctx);
        }
        // Candidates for a cursor moved to the end are computed when it lands there; mid-line
        // they are computed when Tab asks for them. A change that came with an edit is left to
        // the edit's debounce.
        let moved_without_edit = !self.merged_tab.debounce_pending
            && self
                .merged_tab
                .completions
                .as_ref()
                .is_some_and(|completions| completions.key.text == key.text);
        if moved_without_edit && self.merged_is_command(ctx) && self.merged_at_end(ctx) {
            self.merged_compute(ctx);
        }
        self.merged_refresh_gray(ctx);
        menu_was_open
    }

    /// Follows a change of the menu shown: when this mode's menu has closed, the gray text shows
    /// the first candidate again.
    pub(super) fn merged_tab_on_mode_changed(&mut self, ctx: &mut ViewContext<Self>) {
        if self.merged_tab.menu.is_some() && !self.merged_menu_is_open(ctx) {
            if let Some(menu) = self.merged_tab.menu.take() {
                self.merged_tab.dismissed = Some(menu.key);
            }
            self.merged_refresh_gray(ctx);
        }
    }

    /// Takes the autosuggestion the editor received, and shows the gray text and count again.
    pub(super) fn merged_tab_on_autosuggestion(&mut self, ctx: &mut ViewContext<Self>) {
        if !self.merged_menu_is_open(ctx) {
            self.merged_tab.shown_gray = None;
        }
        self.merged_refresh_gray(ctx);
    }

    /// Whether the gray text shown was put there by this mode, so that the autosuggestion is
    /// still to be looked for.
    pub(super) fn merged_shows_own_gray(&self, ctx: &AppContext) -> bool {
        self.merged_tab.shown_gray.is_some()
            && self.merged_editor_gray(ctx) == self.merged_tab.shown_gray
    }

    fn merged_request(
        &self,
        key: &EditorKey,
        ctx: &ViewContext<Self>,
    ) -> Option<CompletionRequest> {
        if !self.can_run_completions(ctx) {
            return None;
        }
        let context = self.completion_session_context(ctx)?;
        let session_id = self.completer_data().active_block_session_id()?;
        let env_vars = self.sessions.read(ctx, |sessions, _| {
            sessions.get_env_vars_for_session(session_id)
        });
        let settings = InputSettings::as_ref(ctx);
        let sources = resolve_completion_sources(
            FeatureFlag::NativeShellCompletions.is_enabled(),
            false,
            key.text.contains('\n'),
            CompletionsTrigger::Keybinding,
            *settings.warp_completions_enabled,
            *settings.native_shell_completions_enabled,
        );
        Some(CompletionRequest {
            context,
            env_vars,
            sources,
        })
    }

    /// Computes the completions for the text and cursor as they are, unless they are known or
    /// being computed already.
    fn merged_compute(&mut self, ctx: &mut ViewContext<Self>) {
        if !is_tab_for_autosuggestions_and_completions(ctx) {
            return;
        }
        let key = self.merged_key(ctx);
        if self.merged_ready(&key).is_some()
            || self
                .merged_tab
                .computation
                .as_ref()
                .is_some_and(|(computing, _)| *computing == key)
        {
            return;
        }
        if let Some((_, handle)) = self.merged_tab.computation.take() {
            handle.abort();
        }
        #[cfg(test)]
        {
            self.merged_tab.computations_started += 1;
        }
        if !self.merged_is_command(ctx) || !self.cursor_positioned_for_completion(ctx) {
            self.merged_deliver(key, None, false, ctx);
            return;
        }
        let ask_shell_now = *InputSettings::as_ref(ctx).shell_completions_while_typing;

        #[cfg(test)]
        if let Some(source) = &self.merged_tab.test_source {
            let mut results = (source.completions)(key.before_cursor());
            let specs_empty = results
                .as_ref()
                .is_none_or(|results| results.suggestions.is_empty());
            let mut shell_askable = specs_empty && source.shell.is_some();
            if shell_askable && ask_shell_now {
                results = source
                    .shell
                    .as_ref()
                    .and_then(|shell| shell(key.before_cursor()));
                shell_askable = false;
            }
            self.merged_deliver_later(key, results, shell_askable, source.delay, ctx);
            return;
        }

        let Some(request) = self.merged_request(&key, ctx) else {
            self.merged_deliver(key, None, false, ctx);
            return;
        };
        match request.sources {
            CompletionSources::None => self.merged_deliver(key, None, false, ctx),
            CompletionSources::NativeOnly if ask_shell_now => {
                self.merged_ask_shell(key, request, ctx)
            }
            CompletionSources::NativeOnly => self.merged_deliver(key, None, true, ctx),
            CompletionSources::WarpOnly | CompletionSources::WarpThenNative => {
                self.merged_run_specs(key, request, ask_shell_now, ctx)
            }
        }
    }

    #[cfg(test)]
    fn merged_deliver_later(
        &mut self,
        key: EditorKey,
        results: Option<SuggestionResults>,
        shell_askable: bool,
        delay: Duration,
        ctx: &mut ViewContext<Self>,
    ) {
        let deliver_key = key.clone();
        let handle = ctx
            .spawn_abortable(
                async move {
                    Timer::after(delay).await;
                    results
                },
                move |me, results, ctx| me.merged_deliver(deliver_key, results, shell_askable, ctx),
                |_, _| {},
            )
            .abort_handle();
        self.merged_tab.computation = Some((key, handle));
    }

    fn merged_run_specs(
        &mut self,
        key: EditorKey,
        request: CompletionRequest,
        ask_shell_after: bool,
        ctx: &mut ViewContext<Self>,
    ) {
        let sources = request.sources;
        let uses_native = sources.uses_native();
        let before_cursor = key.before_cursor().to_owned();
        let cursor = key.cursor;
        let CompletionRequest {
            context, env_vars, ..
        } = request;
        let session = context.session.clone();
        let deliver_key = key.clone();
        let handle = ctx
            .spawn_abortable(
                async move {
                    let results = completer::suggestions(
                        &before_cursor,
                        cursor,
                        env_vars.as_ref(),
                        CompleterOptions {
                            match_strategy: MatchStrategy::Fuzzy,
                            fallback_strategy: if uses_native {
                                CompletionsFallbackStrategy::None
                            } else {
                                CompletionsFallbackStrategy::FilePaths
                            },
                            suggest_file_path_completions_only: false,
                            parse_quotes_as_literals: false,
                        },
                        &context,
                    )
                    .await;
                    (results, context, env_vars)
                },
                move |me, (results, context, env_vars), ctx| {
                    let empty = results
                        .as_ref()
                        .is_none_or(|results| results.suggestions.is_empty());
                    if empty && uses_native && ask_shell_after {
                        me.merged_tab.computation = None;
                        if me.merged_key(ctx) == deliver_key {
                            me.merged_ask_shell(
                                deliver_key,
                                CompletionRequest {
                                    context,
                                    env_vars,
                                    sources,
                                },
                                ctx,
                            );
                        }
                    } else {
                        me.merged_deliver(deliver_key, results, empty && uses_native, ctx);
                    }
                },
                move |_, _| session.cancel_active_commands(),
            )
            .abort_handle();
        self.merged_tab.computation = Some((key, handle));
    }

    fn merged_ask_shell_for(&mut self, key: EditorKey, ctx: &mut ViewContext<Self>) {
        #[cfg(test)]
        if let Some(source) = &self.merged_tab.test_source {
            let results = source
                .shell
                .as_ref()
                .and_then(|shell| shell(key.before_cursor()));
            let delay = source.delay;
            self.merged_deliver_later(key, results, false, delay, ctx);
            return;
        }
        match self.merged_request(&key, ctx) {
            Some(request) => self.merged_ask_shell(key, request, ctx),
            None => self.merged_deliver(key, None, false, ctx),
        }
    }

    /// Asks the shell for its completions; when it has none, files and folders are offered.
    fn merged_ask_shell(
        &mut self,
        key: EditorKey,
        request: CompletionRequest,
        ctx: &mut ViewContext<Self>,
    ) {
        let before_cursor = key.before_cursor().to_owned();
        let cursor = key.cursor;
        let (results_tx, results_rx) = async_channel::unbounded();
        ctx.dispatch_typed_action(&TerminalAction::RunNativeShellCompletions {
            buffer_text: before_cursor.clone(),
            results_tx,
        });
        let CompletionRequest {
            context, env_vars, ..
        } = request;
        let session = context.session.clone();
        let deliver_key = key.clone();
        let handle = ctx
            .spawn_abortable(
                async move {
                    let answer = results_rx.recv().await.ok().map(|(results, span)| {
                        native_shell_suggestion_results(results, span, &before_cursor, cursor)
                    });
                    match answer {
                        Some(answer) if answer.suggestions.is_empty() => {
                            completer::suggestions(
                                &before_cursor,
                                cursor,
                                env_vars.as_ref(),
                                CompleterOptions {
                                    match_strategy: MatchStrategy::Fuzzy,
                                    fallback_strategy: CompletionsFallbackStrategy::FilePaths,
                                    suggest_file_path_completions_only: true,
                                    parse_quotes_as_literals: false,
                                },
                                &context,
                            )
                            .await
                        }
                        answer => answer,
                    }
                },
                move |me, results, ctx| me.merged_deliver(deliver_key, results, false, ctx),
                move |_, _| session.cancel_active_commands(),
            )
            .abort_handle();
        self.merged_tab.computation = Some((key, handle));
    }

    /// Takes the completions computed for `key`. They are dropped when the text or cursor has
    /// changed since, so that a late result never changes the command.
    pub(super) fn merged_deliver(
        &mut self,
        key: EditorKey,
        results: Option<SuggestionResults>,
        shell_askable: bool,
        ctx: &mut ViewContext<Self>,
    ) {
        if self
            .merged_tab
            .computation
            .as_ref()
            .is_some_and(|(computing, _)| *computing == key)
        {
            self.merged_tab.computation = None;
        }
        if self.merged_key(ctx) != key {
            return;
        }
        self.merged_tab.completions = Some(Completions {
            key: key.clone(),
            results,
            shell_askable,
        });

        let waiting = self
            .merged_tab
            .press
            .as_ref()
            .filter(|press| press.key == key)
            .map(|press| press.waiting);
        match waiting {
            Some(Waiting::Candidates) => self.merged_apply_press(ctx),
            Some(Waiting::Shell) => self.merged_apply_shell_answer(ctx),
            Some(Waiting::Nothing) | None => {}
        }

        if self.merged_menu_is_open(ctx) {
            let (loading, stale) = self
                .merged_tab
                .menu
                .as_ref()
                .map_or((false, false), |menu| (menu.loading, menu.key != key));
            if loading || stale {
                let candidates = self.merged_candidates(&key, ctx);
                if candidates.is_empty() && shell_askable && !stale {
                    self.merged_ask_shell_for(key.clone(), ctx);
                } else if candidates.is_empty() && stale {
                    self.merged_close_menu(ctx);
                } else {
                    self.merged_show_menu(key.clone(), candidates, false, ctx);
                }
            }
        } else if self.merged_tab.last_edit_typed
            && self.merged_tab.dismissed.as_ref() != Some(&key)
            && self.merged_tab.press.is_none()
            && self.merged_is_command(ctx)
            && self.should_show_completions_while_typing(ctx)
        {
            let candidates = self.merged_candidates(&key, ctx);
            if !candidates.is_empty() {
                self.merged_show_menu(key, candidates, false, ctx);
            }
        }
        self.merged_refresh_gray(ctx);
    }

    // --- Tab -------------------------------------------------------------------------------------

    /// Handles a press of Tab while [`Self::merged_tab_applies`].
    pub(super) fn merged_tab_pressed(&mut self, ctx: &mut ViewContext<Self>) {
        if tab_press_is_repeat() {
            return;
        }
        if self.merged_menu_is_open(ctx) {
            if self.merged_menu_is_current(ctx) {
                if self
                    .input_suggestions
                    .as_ref(ctx)
                    .get_selected_item()
                    .is_some()
                {
                    self.input_suggestions
                        .update(ctx, |suggestions, ctx| suggestions.confirm(ctx));
                }
                return;
            }
            let key = self.merged_key(ctx);
            if self
                .merged_tab
                .menu
                .as_ref()
                .is_some_and(|menu| menu.loading && menu.key == key)
            {
                return;
            }
            // A menu filled for an earlier text: the press starts afresh.
            self.merged_close_menu(ctx);
        }

        if !self.editor.as_ref(ctx).is_single_cursor_only(ctx) {
            // Text is selected, or there are several cursors: a command is left as it is.
            if !self.merged_is_command(ctx) {
                self.editor
                    .update(ctx, |editor, ctx| editor.handle_tab(ctx));
            }
            return;
        }
        let at_end = self.merged_at_end(ctx);
        if !self.merged_is_command(ctx) {
            // A message to the agent: the autosuggestion is its only candidate.
            if at_end && self.editor.as_ref(ctx).active_autosuggestion() {
                self.merged_accept_editor_autosuggestion(Executing::No, ctx);
            } else {
                self.editor
                    .update(ctx, |editor, ctx| editor.handle_tab(ctx));
            }
            return;
        }
        if !at_end {
            self.merged_open_menu_mid_line(ctx);
            return;
        }

        let key = self.merged_key(ctx);
        self.merged_tab.next_press_id += 1;
        let id = self.merged_tab.next_press_id;
        // Without a key press seen (a synthetic Tab), the press counts as released at once.
        let released = !tab_is_held();
        if !released {
            wait_for_tab_release(ctx.handle());
        }
        self.merged_tab.press = Some(TabPress {
            id,
            key: key.clone(),
            pressed_at: Instant::now(),
            released,
            waiting: Waiting::Candidates,
        });
        if self.merged_ready(&key).is_none() {
            self.merged_compute(ctx);
        }
        let still_waiting = self
            .merged_tab
            .press
            .as_ref()
            .is_some_and(|press| press.id == id && press.waiting == Waiting::Candidates);
        if !still_waiting {
            return;
        }
        if self.merged_ready(&key).is_some() {
            self.merged_apply_press(ctx);
            return;
        }
        // Wait for the candidates, but not for long: past that, a late result changes nothing.
        let _ = ctx.spawn(
            async move { Timer::after(WAIT_FOR_CANDIDATES).await },
            move |me, _, _| {
                if me
                    .merged_tab
                    .press
                    .as_ref()
                    .is_some_and(|press| press.id == id && press.waiting == Waiting::Candidates)
                {
                    me.merged_tab.press = None;
                }
            },
        );
    }

    /// Applies the table for a press at the end, now that the candidates are known.
    fn merged_apply_press(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(press) = self.merged_tab.press.as_mut() else {
            return;
        };
        press.waiting = Waiting::Nothing;
        let (id, key, released, pressed_at) = (
            press.id,
            press.key.clone(),
            press.released,
            press.pressed_at,
        );
        let candidates = self.merged_candidates(&key, ctx);
        match press_action(&candidates, key.before_cursor()) {
            PressAction::Nothing => {
                if self
                    .merged_ready(&key)
                    .is_some_and(|completions| completions.shell_askable)
                {
                    if let Some(press) = self.merged_tab.press.as_mut() {
                        press.waiting = Waiting::Shell;
                    }
                    self.merged_ask_shell_for(key, ctx);
                } else {
                    self.merged_tab.press = None;
                }
            }
            PressAction::Accept(index) => {
                self.merged_tab.press = None;
                self.merged_accept(&candidates[index], Executing::No, ctx);
            }
            PressAction::OpenMenu => {
                self.merged_tab.press = None;
                self.merged_show_menu(key, candidates, false, ctx);
            }
            PressAction::TakeGrayOrHold(index) => {
                let long_press = InputSettings::as_ref(ctx).tab_long_press();
                let held_for = pressed_at.elapsed();
                if released {
                    self.merged_tab.press = None;
                    self.merged_accept(&candidates[index], Executing::No, ctx);
                } else if held_for >= long_press {
                    self.merged_tab.press = None;
                    self.merged_show_menu(key, candidates, false, ctx);
                } else {
                    let _ = ctx.spawn(
                        async move { Timer::after(long_press - held_for).await },
                        move |me, _, ctx| me.merged_long_press(id, ctx),
                    );
                }
            }
        }
    }

    fn merged_long_press(&mut self, id: u64, ctx: &mut ViewContext<Self>) {
        let Some(press) = self.merged_tab.press.as_ref() else {
            return;
        };
        if press.id != id || press.released || press.waiting != Waiting::Nothing {
            return;
        }
        let key = press.key.clone();
        self.merged_tab.press = None;
        if self.merged_key(ctx) != key {
            return;
        }
        let candidates = self.merged_candidates(&key, ctx);
        if !candidates.is_empty() {
            self.merged_show_menu(key, candidates, false, ctx);
        }
    }

    /// Tab was released: a press held for less than the long-press time takes the gray text.
    pub(super) fn merged_tab_released(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(press) = self.merged_tab.press.as_mut() else {
            return;
        };
        press.released = true;
        if press.waiting != Waiting::Nothing {
            return;
        }
        let key = press.key.clone();
        self.merged_tab.press = None;
        if self.merged_key(ctx) != key {
            return;
        }
        let candidates = self.merged_candidates(&key, ctx);
        if let PressAction::TakeGrayOrHold(index) = press_action(&candidates, key.before_cursor()) {
            self.merged_accept(&candidates[index], Executing::No, ctx);
        }
    }

    /// The shell answered a press at the end: one result is accepted, several open the menu.
    fn merged_apply_shell_answer(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(press) = self.merged_tab.press.take() else {
            return;
        };
        let candidates = self.merged_candidates(&press.key, ctx);
        match candidates.as_slice() {
            [] => {}
            [only] if only.extends_typed => {
                let only = only.clone();
                self.merged_accept(&only, Executing::No, ctx);
            }
            _ => self.merged_show_menu(press.key, candidates, false, ctx),
        }
    }

    /// Tab with the cursor inside a command opens the menu, whatever the number of candidates.
    fn merged_open_menu_mid_line(&mut self, ctx: &mut ViewContext<Self>) {
        if !self.cursor_positioned_for_completion(ctx) {
            return;
        }
        let key = self.merged_key(ctx);
        let Some(completions) = self.merged_ready(&key) else {
            self.merged_show_menu(key, Vec::new(), true, ctx);
            self.merged_compute(ctx);
            return;
        };
        let shell_askable = completions.shell_askable;
        let candidates = self.merged_candidates(&key, ctx);
        if candidates.is_empty() && shell_askable {
            self.merged_show_menu(key.clone(), Vec::new(), true, ctx);
            self.merged_ask_shell_for(key, ctx);
        } else {
            self.merged_show_menu(key, candidates, false, ctx);
        }
    }

    // --- The menu --------------------------------------------------------------------------------

    fn merged_show_menu(
        &mut self,
        key: EditorKey,
        candidates: Vec<Candidate>,
        loading: bool,
        ctx: &mut ViewContext<Self>,
    ) {
        let before_cursor = key.before_cursor().to_owned();
        let replacement_start = candidates.first().map_or_else(
            || word_start(&before_cursor),
            |candidate| candidate.replacement_start,
        );
        let rows = candidates
            .iter()
            .map(|candidate| candidate.prepared.clone())
            .collect::<Vec<_>>();
        let empty_text = candidates.is_empty().then(|| {
            if loading {
                crate::t!("input-completions-loading")
            } else {
                crate::t!("input-completions-none")
            }
        });
        let cursor = before_cursor.len();
        self.merged_tab.menu = Some(MergedMenu {
            key,
            candidates,
            loading,
        });
        self.suggestions_mode_model.update(ctx, |model, ctx| {
            model.set_mode(
                InputSuggestionsMode::CompletionSuggestions {
                    replacement_start,
                    buffer_text_original: before_cursor,
                    completion_results: SuggestionResults {
                        replacement_span: Span::new(replacement_start, cursor),
                        suggestions: Vec::new(),
                        match_strategy: MatchStrategy::Fuzzy,
                    },
                    trigger: CompletionsTrigger::Keybinding,
                    menu_position: TabCompletionsMenuPosition::AtLastCursor,
                },
                ctx,
            );
        });
        self.input_suggestions
            .update(ctx, |suggestions, ctx| match empty_text {
                Some(text) => suggestions.show_empty_text(text, ctx),
                None => suggestions.set_prepared_tab_completions(
                    rows,
                    TabCompletionsPreselectOption::First,
                    ctx,
                ),
            });
        self.merged_set_pill(None, ctx);
        ctx.notify();
    }

    fn merged_close_menu(&mut self, ctx: &mut ViewContext<Self>) {
        if let Some(menu) = self.merged_tab.menu.take() {
            self.merged_tab.dismissed = Some(menu.key);
        }
        self.suggestions_mode_model.update(ctx, |model, ctx| {
            model.set_mode(InputSuggestionsMode::Closed, ctx);
        });
        self.merged_refresh_gray(ctx);
    }

    /// With the cursor at the end, the selected row is shown as the gray text.
    pub(super) fn merged_on_menu_select(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(menu) = self.merged_tab.menu.as_ref() else {
            return;
        };
        let key = self.merged_key(ctx);
        if menu.key != key || !self.merged_at_end(ctx) {
            return;
        }
        let selected = self
            .input_suggestions
            .as_ref(ctx)
            .selected_index()
            .and_then(|index| menu.candidates.get(index))
            .cloned();
        match selected {
            Some(candidate)
                if candidate.extends_typed
                    && candidate.replacement.len() > key.cursor - candidate.replacement_start =>
            {
                let full = format!(
                    "{}{}",
                    &key.text[..candidate.replacement_start],
                    candidate.replacement
                );
                self.merged_set_gray(&full, ctx);
                self.merged_tab.shown_gray = Some(full);
            }
            _ => self.merged_clear_gray(ctx),
        }
    }

    /// Accepts the row selected in this mode's menu. Returns whether it did: not when the menu
    /// is still loading or was filled for an earlier text.
    pub(super) fn merged_accept_selected(
        &mut self,
        executing: Executing,
        ctx: &mut ViewContext<Self>,
    ) -> bool {
        if !self.merged_menu_is_current(ctx) {
            return false;
        }
        let Some(candidate) = self.merged_tab.menu.as_ref().and_then(|menu| {
            self.input_suggestions
                .as_ref(ctx)
                .selected_index()
                .and_then(|index| menu.candidates.get(index))
                .cloned()
        }) else {
            return false;
        };
        self.merged_accept(&candidate, executing, ctx);
        true
    }

    // --- Accepting -------------------------------------------------------------------------------

    /// An autosuggestion is appended, a completion replaces the word; a space follows as
    /// [`takes_trailing_space`] says, and the candidates are computed again at once.
    fn merged_accept(
        &mut self,
        candidate: &Candidate,
        executing: Executing,
        ctx: &mut ViewContext<Self>,
    ) {
        let text = self.editor.as_ref(ctx).buffer_text(ctx);
        if candidate.is_autosuggestion {
            let full = format!(
                "{}{}",
                &text[..candidate.replacement_start],
                candidate.replacement
            );
            // The editor may show another row as gray text while the menu is open.
            self.merged_set_gray(&full, ctx);
            self.merged_tab.shown_gray = None;
            self.merged_accept_editor_autosuggestion(executing, ctx);
        } else {
            if self.merged_shows_own_gray(ctx) {
                self.merged_clear_gray(ctx);
            }
            self.insert_completion_result_into_editor(
                &candidate.replacement,
                candidate.replacement_start,
                executing,
                ctx,
            );
        }
    }

    fn merged_accept_editor_autosuggestion(
        &mut self,
        executing: Executing,
        ctx: &mut ViewContext<Self>,
    ) {
        self.editor
            .update(ctx, |editor, ctx| editor.insert_full_autosuggestion(ctx));
        let path_separator = self.path_separators(ctx).main;
        self.editor.update(ctx, |editor, ctx| {
            let text = editor.buffer_text(ctx);
            if executing == Executing::No
                && editor.single_cursor_at_buffer_end(false, ctx)
                && takes_trailing_space(&text, path_separator)
            {
                let end = ByteOffset::from(text.len());
                editor.select_and_replace(
                    " ",
                    [end..end],
                    PlainTextEditorViewAction::AutoSuggestion,
                    ctx,
                );
            }
        });
    }
}

#[cfg(test)]
#[path = "merged_tab_tests.rs"]
mod tests;

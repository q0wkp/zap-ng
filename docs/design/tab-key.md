# Tab in the command input

<p align="right">
    <strong>English</strong> | <a href="../zh_CN/design/tab-key.md">中文</a>
</p>

This page describes how Tab merges autosuggestions and completions in the input, for whoever works on that code.
How to use it is in [The terminal](../terminal.md).

## When it applies

Merged mode is on while both `editor_view:insert_autosuggestion` (accept autosuggestion) and
`input:open_completion_suggestions` (open completions menu) are bound to Tab. Settings > Features > Tab key behavior
has a choice, Accept autosuggestion or complete, that binds both; binding them by hand turns it on as well. With
either binding on another key, Tab behaves as in Warp, except for Shift-Tab in the completions menu (below).

## Candidates

- The candidates are the autosuggestion, then the completions in the order the completion engine gives them; a
  completion that would leave the same text as the autosuggestion is dropped.
- The autosuggestion exists only with the cursor at the end of the input. Completions replace the word at the cursor.
- Completions whose text does not start with the typed word (other case, fuzzy matches) come after the others and
  appear only in the menu, never as gray text.
- They are computed again after each edit, 50 ms after the last one, in local and SSH sessions alike; an edit
  cancels a computation still running. After a candidate is accepted they are computed at once.
- The shell's own completions are asked for while typing only when Settings > Features > Ask the shell for
  completions as you type is on (off by default). Otherwise, when ZapNG's specs give nothing, a Tab asks the shell:
  one result is accepted, several open the menu.

## Gray text

- With the cursor at the end, the gray text shows the first candidate that starts with what is typed. For a
  completion, it shows the rest of the word at the cursor.
- After it, a pill shows how many more candidates there are (`+3`), when there are any. It is drawn like the
  accept-keybinding hint beside it, so that it cannot be read as part of the suggestion.
- With the cursor elsewhere, there is no gray text and no pill.

## Tab with the cursor at the end

| Candidates | Command | Message to the agent |
|---|---|---|
| None | Nothing happens | Indents by four spaces |
| One | Accepted as Tab goes down | Accepted as Tab goes down |
| Several, Tab released before the long-press time | The gray text is accepted on release | The same |
| Several, Tab held past the long-press time | The menu opens, its first item selected | The same |

- The long-press time is set in Settings > Features (150 to 1000 ms, 300 ms by default), shown only in merged mode.
- Key repeats while Tab is held are ignored.
- When Tab goes down before the candidates are ready, ZapNG waits for them for up to 300 ms and then applies the
  table; when they are not ready by then, Tab does nothing, so that a late result never changes the command.

## Tab with the cursor elsewhere

- In a command, Tab opens the menu whatever the number of candidates. With none, the menu shows one row, No
  completions; while they are being computed, it shows Loading. The next Tab accepts the selected item.
- In a message to the agent, Tab indents by four spaces.

## The menu

| Key | Effect |
|---|---|
| Tab, Enter | Accepts the selected item without running the command |
| ↑ ↓ | Moves the selection |
| Shift-Tab | Nothing, in every Tab mode |
| Esc | Closes the menu; the gray text shows the first candidate again |
| ← → | Closes the menu and moves the cursor |
| Typing | Closes the menu |

- With the cursor at the end, the selected item is shown as the gray text.
- With Settings > Features > Open completions menu as you type on, the menu opens by itself while typing and lists
  the same candidates; typing then refreshes it instead of closing it. After Esc, ↑ ↓ go through the history again.

## Accepting a candidate

- The autosuggestion is appended; a completion replaces the word at the cursor.
- In merged mode, a space follows when the cursor is then at the end and the text does not end with `/` or `=`,
  for completions and autosuggestions alike. Outside it, completions keep Warp's rule: the same, except with the
  menu opening as you type (and classic completions off), where no space is added.
- The cursor stays after the accepted text, and the candidates are computed again at once.

## Unchanged

- With text selected, Tab does nothing in a command.
- The `@` context menu, workflow arguments and the history menu keep Tab while they are open.
- Vim's normal mode does not take part.
- While a command runs or a full-screen program is shown, keys go to the program.

## Edge cases settled

- In a message to the agent, the only candidate is the editor's autosuggestion, so Tab never waits there. Why: the agent input has no completions to compute.
- Several candidates with no gray text (none of them extends the typed word) open the menu at once, and so does a single candidate that only the menu may show. Why: a short press has nothing to take, and accepting a fuzzy match would change the word unseen.
- A completion that is the word as typed is no candidate, so Tab after a word typed in full adds no space. Why: Tab never types a space on its own; the space key does.
- Readiness counts the completions only; the history autosuggestion is read from the editor when the press is applied. Why: it comes from another source with its own timing, and waiting for it would hold every press.
- Asking the shell on Tab has no 300 ms limit, and any edit drops it. Why: the user asked for it with this press, and an edit is the only thing that makes its answer stale.
- Tab while the menu is loading, or with no row selected, does nothing; Tab on a menu filled for an earlier text closes it and runs the press afresh. Why: a late or stale row must never go into the command.
- Enter on a loading or stale menu runs the command as typed.
- The pill hides on each edit until the candidates are known again. Why: a count for the text before would be wrong.
- A cursor moved without an edit computes the candidates only when it lands at the end; mid-line they are computed when Tab asks. Why: gray text and pill exist only at the end.
- A Tab without a key press seen (a synthetic one) counts as released at once.
- With a workflow loaded or Vim in normal or visual mode, Tab works as in Warp.
- A menu closed for any reason does not reopen by itself for the same text and cursor.
- The completer's history fallback for autosuggestions is off in this mode. Why: completions are already candidates of their own.

## Constants

| Name | Value |
|---|---|
| Long-press time | 300 ms by default, 150 to 1000 ms |
| Debounce of the computation | 50 ms |
| Wait for candidates on Tab | 300 ms |

## Parts

| File | Type or function | What it does |
|---|---|---|
| `crates/warpui_core/src/event.rs` | `Event::KeyUp`, `KeyEventDetails::is_repeat` | A key release, and whether a press is the system's repeat of a held key. Keybindings never match a release. |
| `crates/warpui/src/platform/mac/objc/host_view.m`, `crates/warpui/src/platform/mac/event.rs` | `keyUp:`, the `KeyUp` arm | Pass macOS key releases and `isARepeat` on. |
| `crates/warpui/src/windowing/winit/event_loop/key_events.rs` | `key_up_event` | Turns a winit release into `Event::KeyUp`; presses carry `repeat`. |
| `app/src/lib.rs` | the event munger | Hands every window event to `observe_tab_key_event` before keybindings see it. |
| `app/src/terminal/input/merged_tab.rs` | `observe_key_event`, `TAB_KEY` | Knows whether Tab is down and whether the press is a repeat; on release, tells the input that waits for it. |
| same | `build_candidates`, `gray_index`, `press_action`, `takes_trailing_space`, `word_start` | The pure rules: the candidates and their order, which one is gray text, what a press at the end does, whether a space follows. |
| same | `MergedTabState` (field `merged_tab` of `Input`) | The completions known for a text and cursor (`Completions`), the computation running, the debounce, the press (`TabPress`), the menu (`MergedMenu`) and the key of the last menu closed. |
| same | `Input::merged_tab_on_edit`, `merged_schedule`, `merged_compute`, `merged_run_specs`, `merged_ask_shell`, `merged_deliver` | Compute the completions after an edit and take the result only if the text and cursor are still the same. |
| same | `Input::merged_refresh_gray`, `merged_set_pill` | Show the first candidate that extends the text as gray text, and the `+N` pill. |
| same | `Input::merged_tab_pressed`, `merged_apply_press`, `merged_long_press`, `merged_tab_released`, `merged_apply_shell_answer`, `merged_open_menu_mid_line` | What a Tab does. |
| same | `Input::merged_show_menu`, `merged_close_menu`, `merged_on_menu_select`, `merged_accept_selected`, `merged_accept` | The menu in this mode and accepting a candidate. |
| `app/src/terminal/input.rs` | `input_tab`, `input_shift_tab`, the editor event handler, `confirm_suggestion_internal`, `insert_completion_result_into_editor` | Route Tab, edits, cursor moves, menu selection and Enter to the parts above; Shift-Tab in a completions menu does nothing; the trailing space after a completion. |
| `app/src/editor/view/mod.rs` | `insert_autosuggestion_from_action`, `set_more_candidates` | Sends Tab to the input when both bindings are on it; holds the pill's count. |
| `app/src/editor/view/element.rs`, `app/src/editor/accept_autosuggestion_keybinding_view.rs` | `with_input_editor_icons`, `render_more_candidates_pill` | Draw the pill beside the accept-keybinding hint. |
| `app/src/input_suggestions.rs` | `show_empty_text` | The menu's single row of text: No completions, or Loading. |
| `app/src/settings/input.rs` | `TabLongPressMs`, `ShellCompletionsWhileTyping`, `InputSettings::tab_long_press` | The two settings of this mode. |
| `app/src/settings_view/features_page.rs` | `render_merged_tab_settings` | Shows the two settings under Tab key behavior when this mode is chosen. |
| `crates/warpui_core/src/platform/mod.rs`, `crates/warpui/src/platform/mac/window.rs`, `crates/warpui/src/platform/mac/event.rs` | `Window::deliver_key_event`, `native_key_event` | For integration tests. On macOS, builds the native event of a press, repeat or release of Tab or Shift-Tab and sends it to the window, whose host view converts it as it does the keyboard's. Other keys, and other platforms, return false. |
| `crates/warpui_core/src/integration/step.rs` | `TestStep::with_key_down`, `with_key_repeat`, `with_key_up`, `with_key_press`, `with_key_held`, `with_pause` | Integration test steps that press, repeat, hold and release a key, through `deliver_key_event` where the platform takes it and as the app's own key events otherwise. |

## A press, step by step

1. Tab goes down. The munger passes the event to `observe_key_event`, which records that Tab is held and whether the press is a repeat.
2. The keybinding runs `input_tab` (or `insert_autosuggestion_from_action`, which calls it). `merged_tab_applies` checks that the mode is on, no workflow is loaded, Vim is not in normal or visual mode, and no other menu is open.
3. `merged_tab_pressed` ignores a repeat. With this mode's menu open and filled for the text as it is, it accepts the selected row; with the menu loading, it does nothing; with a menu filled for an earlier text, it closes it and goes on.
4. With text selected or several cursors, a command is left alone and a message is indented. In a message to the agent, the editor's autosuggestion is accepted, or else the text is indented. With the cursor inside a command, `merged_open_menu_mid_line` opens the menu.
5. At the end of a command, a `TabPress` is recorded with the text, cursor and time. When Tab is held, the input registers to hear its release.
6. When the completions for this text and cursor are not known, `merged_compute` starts them at once. When they are known, `merged_apply_press` runs now; otherwise a 300 ms timer drops the press if they have not come by then, and `merged_deliver` runs `merged_apply_press` when they come in time.
7. `merged_apply_press` applies `press_action`. None: when the specs gave nothing and the shell can be asked, the press waits for the shell and `merged_apply_shell_answer` accepts one result or opens the menu for several; otherwise nothing. One that extends the text: accepted. Several: accepted if Tab was already released, the menu opened if it has been held past the long-press time, or else a timer for the rest of the long-press time is set. Candidates that only the menu shows: the menu opens.
8. Tab is released. `observe_key_event` calls `merged_tab_released`, which accepts the gray text when the press is still waiting for its release.
9. The long-press timer fires. `merged_long_press` opens the menu when the press was neither released nor dropped and the text is unchanged.
10. Accepting edits the text. `merged_tab_on_edit` drops the press, aborts any computation, closes the menu and computes the candidates for the new text at once.

## States

| State | What holds | What the user sees |
|---|---|---|
| Idle | Completions known for the text and cursor | Gray text and the `+N` pill when the cursor is at the end; nothing mid-line |
| Computing | An edit less than 50 ms ago (`debounce_pending`) or a computation running | The autosuggestion alone, if any, without the pill |
| Waiting for candidates on Tab | A `TabPress` waiting for completions, at most 300 ms, or for the shell | Nothing changes until they come |
| Held | A `TabPress` with the candidates known, Tab not yet released, before the long-press time | Gray text and pill as in Idle |
| Menu open | `MergedMenu` set and the suggestions mode is completions | The menu with the first row selected, or one row saying No completions or Loading; at the end, the selected row as gray text |

## Tests

| What | Where |
|---|---|
| The word at the cursor | `merged_tab_tests.rs`: `word_start_is_after_the_last_whitespace` |
| Order of the candidates, the autosuggestion first, duplicates dropped, none mid-line | `merged_tab_tests.rs`: `the_autosuggestion_comes_first_then_completions_in_the_engine_order`, `a_completion_leaving_the_autosuggestion_text_is_dropped`, `the_autosuggestion_exists_only_with_the_cursor_at_the_end`, `an_autosuggestion_that_does_not_go_on_from_the_text_is_ignored`, `without_completions_the_autosuggestion_replaces_from_the_word_start` |
| Other-case completions last and never gray; which candidate is gray | `merged_tab_tests.rs`: `completions_of_another_case_come_last_and_are_never_gray`, `the_gray_text_is_the_first_candidate_that_goes_on_past_the_typed_word` |
| The table for a press at the end | `merged_tab_tests.rs`: `press_at_the_end_follows_the_table`, `candidates_only_the_menu_shows_open_it`, `a_word_typed_in_full_is_no_candidate` |
| The trailing space | `merged_tab_tests.rs`: `a_space_follows_unless_a_path_or_value_goes_on`; `input_tests.rs`: `merged_tab_accepts_the_autosuggestion_with_a_trailing_space`, `merged_tab_leaves_no_space_after_a_path_or_an_option_value`, `completions_take_no_trailing_space_with_the_menu_opening_as_you_type` |
| Gray text and pill | `input_tests.rs`: `merged_tab_shows_the_first_candidate_as_gray_text_with_the_count_of_the_others` |
| Short press, long press, one candidate, none | `input_tests.rs`: `merged_tab_short_press_takes_the_gray_text_on_release`, `merged_tab_long_press_opens_the_menu_with_the_first_row_selected`, `merged_tab_takes_a_single_candidate_as_tab_goes_down`, `merged_tab_with_no_candidates_leaves_a_command_as_it_is` |
| Key repeats | `input_tests.rs`: `merged_tab_ignores_key_repeats` |
| The 300 ms wait | `input_tests.rs`: `merged_tab_waits_for_candidates_not_yet_ready`, `merged_tab_does_nothing_when_the_candidates_come_after_300_ms` |
| Debounce and cancelling | `input_tests.rs`: `merged_tab_computes_once_after_the_last_edit`, `merged_tab_an_edit_drops_the_computation_running` |
| Mid-line | `input_tests.rs`: `merged_tab_mid_line_opens_the_menu_whatever_the_number_of_candidates`, `merged_tab_mid_line_shows_loading_until_the_candidates_come` |
| The menu's keys, Shift-Tab included | `input_tests.rs`: `merged_menu_keys`, `merged_menu_esc_shows_the_first_candidate_as_gray_text_again`; Shift-Tab in the other modes: `test_tab_completion`, `test_tab_completion_with_spaces` |
| The shell | `input_tests.rs`: `merged_tab_asks_the_shell_when_the_specs_give_nothing`, `merged_tab_asks_the_shell_as_you_type_when_set_to` |
| Menu as you type | `input_tests.rs`: `merged_tab_opens_the_menu_as_you_type_when_set_to` |
| Selection, and the agent's four spaces | `input_tests.rs`: `merged_tab_with_text_selected_leaves_a_command_and_indents_a_message` |
| Key releases from winit | `key_events_tests.rs`: `key_up_event_names_the_released_key`, `key_up_event_carries_the_modifiers_held` |
| Native Tab events on macOS: press, repeat flag, release, Shift-Tab, no other key | `crates/warpui/src/platform/mac/event_tests.rs`: `a_native_tab_press_converts_to_a_key_down`, `a_native_repeat_of_tab_keeps_its_repeat_flag`, `a_native_release_of_tab_converts_to_a_key_up`, `a_native_shift_tab_converts_to_shift_tab`, `only_tab_has_a_native_form` |
| Gray text and count, short press, long press then Tab in the menu, repeats while held, in the running app with a real shell | `crates/integration/src/test/merged_tab.rs`: `test_merged_tab_short_and_long_press` |
| One candidate taken as Tab goes down, none leaving a command unchanged, four spaces in a message to a CLI agent | `crates/integration/src/test/merged_tab.rs`: `test_merged_tab_single_and_no_candidates` |
| Mid-line menu, Shift-Tab in it, accepting without a space, No completions | `crates/integration/src/test/merged_tab.rs`: `test_merged_tab_mid_line` |
| The long-press time setting as the threshold | `crates/integration/src/test/merged_tab.rs`: `test_merged_tab_long_press_time_setting` |

On macOS the integration tests send Tab as native events through the window, so the host view's `keyDown:` and
`keyUp:`, `from_native` and `isARepeat` take part; what they leave out is the system's own keyboard handling before an
event reaches the window. On Linux they dispatch the app's own key events: winit's `KeyEvent` has a field private to
winit and no constructor, so its conversion is tested only through `key_up_event`.

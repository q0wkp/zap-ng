# 输入框里的 Tab

<p align="right">
    <a href="../../design/tab-key.md">English</a> | <strong>中文</strong>
</p>

本页写的是 Tab 在输入框里怎样把自动建议和补全合在一起，给改这部分代码的人看。怎么用见[终端](../terminal.md)。

## 什么时候生效

`editor_view:insert_autosuggestion`（接受自动建议）和 `input:open_completion_suggestions`（打开补全菜单）都绑在 Tab
上时，进入合并模式。“设置 > 功能 > Tab 键行为”里的“接受自动建议或补全”会把两者都绑上；手动绑也一样生效。只要有一个
绑在别的键上，Tab 就和 Warp 一样，只有补全菜单里的 Shift-Tab 例外（见下文）。

## 候选

- 候选依次是自动建议和补全，补全按补全引擎给的顺序排；结果和自动建议相同的补全去掉。
- 自动建议只在光标位于末尾时才有。补全替换光标所在的词。
- 不以已输入的词开头的补全（大小写不同、模糊匹配）排在其他补全后面，只出现在菜单里，不做灰色文字。
- 每次编辑后，停顿 50 ms 再重新计算，本机和 SSH 会话都一样；新的编辑会取消还在进行的计算。采用一个候选后立即重新计算。
- 只有打开“设置 > 功能 > 输入时获取 Shell 补全”（默认关闭），输入时才会去要 Shell 自己的补全。否则在 ZapNG 的规格什么
  都没给时，按 Tab 才去问 Shell：只有一个结果就直接采用，有多个就打开菜单。

## 灰色文字

- 光标在末尾时，灰色文字显示第一个以已输入内容开头的候选。如果是补全，显示光标所在的词还没输入的部分。
- 后面跟一个胶囊，显示还有几个别的候选（`+3`），没有就不显示。它和旁边“接受快捷键”的提示画法相同，不会被看成建议
  内容的一部分。
- 光标不在末尾时，没有灰色文字，也没有胶囊。

## 光标在末尾时按 Tab

| 候选 | 命令 | 给 agent 的消息 |
|---|---|---|
| 没有 | 什么都不做 | 缩进 4 个空格 |
| 一个 | 按下就采用 | 按下就采用 |
| 多个，在长按时间之前松开 | 松开时采用灰色文字 | 同左 |
| 多个，按住超过长按时间 | 打开菜单，选中第一项 | 同左 |

- 长按时间在“设置 > 功能”里设，范围 150 到 1000 ms，默认 300 ms，只在合并模式下显示。
- 按住 Tab 时的自动重复全部忽略。
- 按下 Tab 时候选还没算好，ZapNG 最多等 300 ms，然后按上表处理；到时还没算好就什么都不做，免得晚到的结果改掉命令。

## 光标不在末尾时按 Tab

- 在命令里，不管有几个候选，Tab 都打开菜单。一个都没有时，菜单里只有一行“没有补全”；还在计算时显示“正在获取…”。
  再按一次 Tab 采用选中的一项。
- 在给 agent 的消息里，Tab 缩进 4 个空格。

## 菜单

| 按键 | 效果 |
|---|---|
| Tab、Enter | 采用选中的一项，不运行命令 |
| ↑ ↓ | 移动选中项 |
| Shift-Tab | 什么都不做，所有 Tab 模式都一样 |
| Esc | 关闭菜单，灰色文字恢复显示第一个候选 |
| ← → | 关闭菜单并移动光标 |
| 打字 | 关闭菜单 |

- 光标在末尾时，选中的一项显示为灰色文字。
- 打开“设置 > 功能 > 输入时自动打开补全菜单”后，菜单在打字时自己弹出，列的是同样的候选；这时打字会刷新菜单，不会关掉
  它。按 Esc 关掉以后，↑ ↓ 又回到翻命令历史。

## 采用候选

- 自动建议接在末尾；补全替换光标所在的词。
- 合并模式下，采用后光标在末尾、而且文字不以 `/` 或 `=` 结尾时，后面加一个空格，补全和自动建议都这样。不在合并模式时，
  补全沿用 Warp 的规则：条件相同，只是在输入时自动打开菜单（且没开经典补全）的情况下不加空格。
- 光标停在采用的文字后面，候选立即重新计算。

## 不变的情况

- 选中了文字时，Tab 在命令里什么都不做。
- `@` 上下文菜单、工作流参数和历史菜单打开时，Tab 仍归它们。
- Vim 普通模式不参与。
- 命令在运行或全屏程序占着屏幕时，按键交给程序。

## 定下的边界情况

- 给 agent 的消息里唯一的候选是编辑器的自动建议，所以 Tab 在那里从不等待。原因：agent 输入框没有要计算的补全。
- 有多个候选但没有灰色文字（没有一个接着已输入的词）时，直接打开菜单；只有一个、而且只能在菜单里显示的候选也一样。
  原因：短按没有可采用的东西，而采用模糊匹配会在用户看不到的情况下改掉这个词。
- 和已输入的词完全相同的补全不算候选，所以把词输完整后按 Tab 不会加空格。原因：Tab 从不单独输入空格，空格用空格键。
- “候选已算好”只看补全；历史来的自动建议在处理按键时从编辑器读取。原因：它来自另一个来源，有自己的时机，等它会拖慢
  每一次按键。
- 按 Tab 去问 Shell 没有 300 ms 的限制，任何编辑都会丢弃它。原因：是这次按键要的，只有编辑才会让它的回答过时。
- 菜单还在加载、或没有选中项时，Tab 什么都不做；菜单是按之前的文字算的，Tab 会关掉它，重新处理这次按键。原因：晚到或
  过时的一项绝不能进命令。
- 菜单还在加载或已过时时按 Enter，按输入的样子运行命令。
- 每次编辑后胶囊先隐藏，等候选重新算好再显示。原因：按之前的文字算的个数是错的。
- 光标移动而没有编辑时，只有落在末尾才计算候选；在行中间要等按 Tab 时才算。原因：灰色文字和胶囊只在末尾出现。
- 没有看到按下的 Tab（合成的按键）算作立即松开。
- 载入了工作流，或 Vim 处于普通或可视模式时，Tab 和 Warp 一样。
- 菜单无论因为什么关掉，同样的文字和光标位置下不会自己再打开。
- 合并模式下，自动建议只取自历史，不取自补全引擎。原因：补全本身已经是候选。

## 常量

| 名称 | 值 |
|---|---|
| 长按时间 | 默认 300 ms，范围 150 到 1000 ms |
| 计算的防抖 | 50 ms |
| 按 Tab 时等候选 | 300 ms |

## 组成部分

| 文件 | 类型或函数 | 作用 |
|---|---|---|
| `crates/warpui_core/src/event.rs` | `Event::KeyUp`、`KeyEventDetails::is_repeat` | 按键松开，以及一次按下是不是系统对按住的键的自动重复。快捷键从不匹配松开。 |
| `crates/warpui/src/platform/mac/objc/host_view.m`、`crates/warpui/src/platform/mac/event.rs` | `keyUp:`、`KeyUp` 分支 | 把 macOS 的按键松开和 `isARepeat` 传上来。 |
| `crates/warpui/src/windowing/winit/event_loop/key_events.rs` | `key_up_event` | 把 winit 的松开转成 `Event::KeyUp`；按下带上 `repeat`。 |
| `app/src/lib.rs` | 事件 munger | 在快捷键之前把每个窗口事件交给 `observe_tab_key_event`。 |
| `app/src/terminal/input/merged_tab.rs` | `observe_key_event`、`TAB_KEY` | 记住 Tab 是否按着、这次按下是不是重复；松开时通知在等它的输入框。 |
| 同上 | `build_candidates`、`gray_index`、`press_action`、`takes_trailing_space`、`word_start` | 纯规则：候选和顺序、哪个做灰色文字、在末尾按下做什么、后面要不要加空格。 |
| 同上 | `MergedTabState`（`Input` 的字段 `merged_tab`） | 某个文字和光标位置下已知的补全（`Completions`）、正在进行的计算、防抖、这次按键（`TabPress`）、菜单（`MergedMenu`）和上次关掉的菜单的位置。 |
| 同上 | `Input::merged_tab_on_edit`、`merged_schedule`、`merged_compute`、`merged_run_specs`、`merged_ask_shell`、`merged_deliver` | 编辑后计算补全，只有文字和光标都没变时才收下结果。 |
| 同上 | `Input::merged_refresh_gray`、`merged_set_pill` | 把第一个接着已输入文字的候选显示成灰色文字，以及 `+N` 胶囊。 |
| 同上 | `Input::merged_tab_pressed`、`merged_apply_press`、`merged_long_press`、`merged_tab_released`、`merged_apply_shell_answer`、`merged_open_menu_mid_line` | 按 Tab 做什么。 |
| 同上 | `Input::merged_show_menu`、`merged_close_menu`、`merged_on_menu_select`、`merged_accept_selected`、`merged_accept` | 这个模式下的菜单，以及采用候选。 |
| `app/src/terminal/input.rs` | `input_tab`、`input_shift_tab`、编辑器事件处理、`confirm_suggestion_internal`、`insert_completion_result_into_editor` | 把 Tab、编辑、光标移动、菜单选择和 Enter 转给上面这些；补全菜单里的 Shift-Tab 什么都不做；补全后的空格。 |
| `app/src/editor/view/mod.rs` | `insert_autosuggestion_from_action`、`set_more_candidates` | 两个快捷键都在 Tab 上时把 Tab 交给输入框；保存胶囊的个数。 |
| `app/src/editor/view/element.rs`、`app/src/editor/accept_autosuggestion_keybinding_view.rs` | `with_input_editor_icons`、`render_more_candidates_pill` | 在“接受快捷键”提示旁画胶囊。 |
| `app/src/input_suggestions.rs` | `show_empty_text` | 菜单里唯一的一行文字：“没有补全”或“正在获取…”。 |
| `app/src/settings/input.rs` | `TabLongPressMs`、`ShellCompletionsWhileTyping`、`InputSettings::tab_long_press` | 这个模式的两个设置。 |
| `app/src/settings_view/features_page.rs` | `render_merged_tab_settings` | 选中这个模式时，在“Tab 键行为”下面显示这两个设置。 |
| `crates/warpui_core/src/platform/mod.rs`、`crates/warpui/src/platform/mac/window.rs`、`crates/warpui/src/platform/mac/event.rs` | `Window::deliver_key_event`、`native_key_event` | 给集成测试用。在 macOS 上为 Tab 或 Shift-Tab 的按下、重复或松开构造原生事件，发给窗口，由 host view 像处理键盘的事件一样转换。其他键和其他平台返回 false。 |
| `crates/warpui_core/src/integration/step.rs` | `TestStep::with_key_down`、`with_key_repeat`、`with_key_up`、`with_key_press`、`with_key_held`、`with_pause` | 集成测试里按下、重复、按住和松开一个键的步骤；平台能接收时走 `deliver_key_event`，否则发应用自己的按键事件。 |

## 一次按键的经过

1. Tab 按下。munger 把事件交给 `observe_key_event`，记下 Tab 按着，以及这次是不是重复。
2. 快捷键运行 `input_tab`（或调用它的 `insert_autosuggestion_from_action`）。`merged_tab_applies` 检查：模式已打开、
   没有载入工作流、Vim 不在普通或可视模式、没有别的菜单开着。
3. `merged_tab_pressed` 忽略重复。这个模式的菜单开着、而且是按现在的文字算的，就采用选中项；菜单还在加载，就什么都不做；
   菜单是按之前的文字算的，就关掉它继续往下走。
4. 选中了文字或有多个光标时，命令不动，消息缩进。在给 agent 的消息里，采用编辑器的自动建议，没有就缩进。光标在命令中间时，
   `merged_open_menu_mid_line` 打开菜单。
5. 在命令末尾，记下一个 `TabPress`，带上文字、光标和时间。Tab 按着时，输入框登记等它松开。
6. 这个文字和光标位置下的补全还不知道时，`merged_compute` 立即开始算。已经知道就马上运行 `merged_apply_press`；否则设一个
   300 ms 的计时器，到时还没来就丢掉这次按键，按时来了由 `merged_deliver` 运行 `merged_apply_press`。
7. `merged_apply_press` 按 `press_action` 处理。没有候选：规格什么都没给、又能问 Shell 时，等 Shell 回答，
   `merged_apply_shell_answer` 收到一个结果就采用，多个就打开菜单；否则什么都不做。一个接着已输入文字的候选：采用。多个：
   Tab 已经松开就采用，按住超过长按时间就打开菜单，否则设一个计时器等到长按时间。只能在菜单里显示的候选：打开菜单。
8. Tab 松开。`observe_key_event` 调用 `merged_tab_released`，如果这次按键还在等松开，就采用灰色文字。
9. 长按计时器到时。这次按键既没松开也没被丢掉、文字也没变时，`merged_long_press` 打开菜单。
10. 采用候选改动了文字。`merged_tab_on_edit` 丢掉这次按键，中止所有计算，关掉菜单，并立即为新文字计算候选。

## 状态

| 状态 | 条件 | 用户看到的 |
|---|---|---|
| 空闲 | 这个文字和光标位置下的补全已知 | 光标在末尾时有灰色文字和 `+N` 胶囊；在行中间什么都没有 |
| 计算中 | 上次编辑不到 50 ms（`debounce_pending`），或有计算在进行 | 只有自动建议（如果有），没有胶囊 |
| 按 Tab 后等候选 | 有一个 `TabPress` 在等补全（最多 300 ms）或等 Shell | 结果来之前什么都不变 |
| 按住 | 候选已知、Tab 还没松开、没到长按时间的 `TabPress` | 灰色文字和胶囊，和空闲时一样 |
| 菜单打开 | 设了 `MergedMenu`，候选模式是补全 | 菜单，选中第一项；或者只有一行“没有补全”或“正在获取…”；在末尾时选中项显示为灰色文字 |

## 测试

| 测什么 | 在哪里 |
|---|---|
| 光标所在的词 | `merged_tab_tests.rs`：`word_start_is_after_the_last_whitespace` |
| 候选顺序、自动建议排第一、去重、行中间没有自动建议 | `merged_tab_tests.rs`：`the_autosuggestion_comes_first_then_completions_in_the_engine_order`、`a_completion_leaving_the_autosuggestion_text_is_dropped`、`the_autosuggestion_exists_only_with_the_cursor_at_the_end`、`an_autosuggestion_that_does_not_go_on_from_the_text_is_ignored`、`without_completions_the_autosuggestion_replaces_from_the_word_start` |
| 大小写不同的补全排最后、不做灰色文字；哪个候选做灰色文字 | `merged_tab_tests.rs`：`completions_of_another_case_come_last_and_are_never_gray`、`the_gray_text_is_the_first_candidate_that_goes_on_past_the_typed_word` |
| 在末尾按下的那张表 | `merged_tab_tests.rs`：`press_at_the_end_follows_the_table`、`candidates_only_the_menu_shows_open_it`、`a_word_typed_in_full_is_no_candidate` |
| 后面的空格 | `merged_tab_tests.rs`：`a_space_follows_unless_a_path_or_value_goes_on`；`input_tests.rs`：`merged_tab_accepts_the_autosuggestion_with_a_trailing_space`、`merged_tab_leaves_no_space_after_a_path_or_an_option_value`、`completions_take_no_trailing_space_with_the_menu_opening_as_you_type` |
| 灰色文字和胶囊 | `input_tests.rs`：`merged_tab_shows_the_first_candidate_as_gray_text_with_the_count_of_the_others` |
| 短按、长按、一个候选、没有候选 | `input_tests.rs`：`merged_tab_short_press_takes_the_gray_text_on_release`、`merged_tab_long_press_opens_the_menu_with_the_first_row_selected`、`merged_tab_takes_a_single_candidate_as_tab_goes_down`、`merged_tab_with_no_candidates_leaves_a_command_as_it_is` |
| 自动重复 | `input_tests.rs`：`merged_tab_ignores_key_repeats` |
| 300 ms 的等待 | `input_tests.rs`：`merged_tab_waits_for_candidates_not_yet_ready`、`merged_tab_does_nothing_when_the_candidates_come_after_300_ms` |
| 防抖和取消 | `input_tests.rs`：`merged_tab_computes_once_after_the_last_edit`、`merged_tab_an_edit_drops_the_computation_running` |
| 行中间 | `input_tests.rs`：`merged_tab_mid_line_opens_the_menu_whatever_the_number_of_candidates`、`merged_tab_mid_line_shows_loading_until_the_candidates_come` |
| 菜单里的按键，含 Shift-Tab | `input_tests.rs`：`merged_menu_keys`、`merged_menu_esc_shows_the_first_candidate_as_gray_text_again`；其他模式下的 Shift-Tab：`test_tab_completion`、`test_tab_completion_with_spaces` |
| Shell | `input_tests.rs`：`merged_tab_asks_the_shell_when_the_specs_give_nothing`、`merged_tab_asks_the_shell_as_you_type_when_set_to` |
| 输入时自动打开菜单 | `input_tests.rs`：`merged_tab_opens_the_menu_as_you_type_when_set_to` |
| 选中文字，以及 agent 的 4 个空格 | `input_tests.rs`：`merged_tab_with_text_selected_leaves_a_command_and_indents_a_message` |
| winit 的按键松开 | `key_events_tests.rs`：`key_up_event_names_the_released_key`、`key_up_event_carries_the_modifiers_held` |
| macOS 上的原生 Tab 事件：按下、重复标志、松开、Shift-Tab，以及其他键没有原生形式 | `crates/warpui/src/platform/mac/event_tests.rs`：`a_native_tab_press_converts_to_a_key_down`、`a_native_repeat_of_tab_keeps_its_repeat_flag`、`a_native_release_of_tab_converts_to_a_key_up`、`a_native_shift_tab_converts_to_shift_tab`、`only_tab_has_a_native_form` |
| 在运行的应用和真实 Shell 里：灰色文字和个数、短按、长按后在菜单里按 Tab、按住时的自动重复 | `crates/integration/src/test/merged_tab.rs`：`test_merged_tab_short_and_long_press` |
| 一个候选在按下时采用，没有候选时命令不变，给 CLI agent 的消息里缩进 4 个空格 | `crates/integration/src/test/merged_tab.rs`：`test_merged_tab_single_and_no_candidates` |
| 行中间的菜单、菜单里的 Shift-Tab、采用时不加空格、“没有补全” | `crates/integration/src/test/merged_tab.rs`：`test_merged_tab_mid_line` |
| 长按时间的设置决定短按和长按的界限 | `crates/integration/src/test/merged_tab.rs`：`test_merged_tab_long_press_time_setting` |

在 macOS 上，集成测试把 Tab 作为原生事件经窗口发出，所以 host view 的 `keyDown:` 和 `keyUp:`、`from_native` 和
`isARepeat` 都参与其中；没有覆盖的是事件到达窗口之前系统自己对键盘的处理。在 Linux 上，集成测试发的是应用自己的按键事件，
因为 winit 的 `KeyEvent` 有一个只有 winit 能访问的字段，也没有构造函数，所以它的转换只通过 `key_up_event` 测试。

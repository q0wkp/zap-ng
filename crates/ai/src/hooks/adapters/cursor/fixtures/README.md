# Cursor adapter fixtures

The adapter's tests load these files with `include_str!`. The field shapes follow Cursor's hooks
reference, which documents fields and no full payloads.

| File | Holds |
| --- | --- |
| `full_config.json` | Every event name and every per-definition option. |
| `invalid_matcher.json` | A definition whose matcher does not compile beside one that does. |
| `unknown_event.json` | An event name Cursor does not document beside a known one. |
| `prompt_hook.json` | A `type: "prompt"` definition beside a command hook. |
| `claude_shape_output.json` | Claude's nested `hookSpecificOutput` for `preToolUse`, and the nested and flat `decision: "block"` shapes for `stop`. |

Each event ZapNG fires has a directory (`EVENT_FIXTURES` in `../test_support.rs`): `sessionStart`,
`preToolUse`, `postToolUse`, `postToolUseFailure`, `subagentStart`, `beforeShellExecution`,
`afterShellExecution`, `beforeMCPExecution`, `afterMCPExecution`, `beforeSubmitPrompt`, `stop`,
`afterAgentResponse` and `afterAgentThought`. It holds three files:

| File | Holds |
| --- | --- |
| `hooks.json` | A configuration that binds the event. |
| `stdin.json` | What ZapNG encodes for the fixed test envelope (`fixture_envelope`). |
| `stdout.json` | The output shape Cursor documents for the event, with concrete text. |

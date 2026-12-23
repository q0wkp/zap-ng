Send text or control bytes to the stdin / PTY of a shell command that is still running: any command for which `run_shell_command` returned a `LongRunningCommandSnapshot` (`status: "running"`).

You will need the `command_id` from the `LongRunningCommandSnapshot` returned by the original `run_shell_command` call.

Common uses:
- Send input to an interactive REPL (Python/Node/bun shell, `dotenv` prompts, etc.).
- Reply to a TUI prompt.
- Quit a pager or a full-screen program that a command opened (`q`, `<ESC>`, `:q` and the like).
- Terminate the process: send Ctrl-C, or Ctrl-D / EOF when appropriate.

Set `mode="raw"` to send input without an added newline. In raw mode, control-key tokens such as `<ESC>`, `<ENTER>`, and `<CTRL-C>` are expanded before writing. Otherwise the input is treated as a line — a newline is appended automatically.

After sending, follow up with `read_shell_command_output` to read the response.

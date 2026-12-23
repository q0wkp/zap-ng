Read the latest stdout snapshot of a shell command that is still running: any command for which `run_shell_command` returned a `LongRunningCommandSnapshot` (`status: "running"`), whether it was started with `wait_until_complete=false` or came back before it finished.

You will need the `command_id` from the original `LongRunningCommandSnapshot`. This tool needs no approval from the user.

Without `delay_seconds` the call waits for the command to finish, for at most two minutes, and then returns the current snapshot; call it again to keep waiting.

The returned snapshot contains:
- `output` — current stdout buffer.
- `is_alt_screen_active` — true when the underlying program is using the terminal's alternate screen (vim, htop, less, full-screen TUIs). When this is true, `output` may not reflect what the user visually sees.
- `command_id` — same id, returned for convenience.
- `activity` — when present, what the command's processes have done since the last snapshot: `since_last_activity_ms` (how long they have been idle) and their CPU time. A command that prints nothing but uses CPU is working, not stuck.

Typical loop:
1. Start a server / watcher with `run_shell_command(wait_until_complete=false)`.
2. Use this tool to poll output until you see a "ready"-style line.
3. Move on to running the next step (tests, requests, etc.) in parallel.

A slow command (a long build) that `run_shell_command` returned still running: call this tool without `delay_seconds`, repeatedly, until the result is `status: "completed"`. Never start the command a second time.

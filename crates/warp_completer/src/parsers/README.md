# Command parsers

These modules turn a command line into the structures the completer works on, in two steps.

## 1. Split the line into commands (`simple`)

`simple::Lexer` yields the line's tokens (`simple/token.rs`) and `simple::Parser` groups them into commands. A command ends at `|`, `||`, `&`, `&&`, `;`, a newline, a parenthesis or a curly bracket; `<` and `>` are skipped and only recorded as redirection. Quotes, the shell's escape character and subshells (`$(...)`, backticks) are followed.

The entry points are in `simple/mod.rs`. Each takes the source and the shell's `EscapeChar`:

| Function | Returns |
| --- | --- |
| `parse_for_completions` | The command being typed: the last command, or the last one inside its unclosed subshell. Takes `parse_quotes_as_literals` too. |
| `command_at_cursor_position` | The innermost command that contains the byte offset `pos`. |
| `all_parsed_commands` | Every command outside subshells, without its leading `KEY=VALUE` assignments. |
| `top_level_command` | The name of the first command, after its leading assignments. |
| `command_without_leading_env_vars` | The first command's text without its leading assignments. |
| `decompose_command` | The text of every command, subshell and nested command, and whether the line has a redirection. |

The first three return `LiteCommand` (`mod.rs`):

```rust
pub struct LiteCommand {
    pub parts: Vec<Spanned<String>>,
    pub post_whitespace: Option<Span>,
}
```

`parts` holds the command's name and arguments, a subshell standing as the placeholder `$(...)`. `post_whitespace` is the span between the last part and the end of the command, if any.

## 2. Classify a command (`classify_command`)

`classify_command(lite_command, tokens, command_registry, command_case_sensitivity)` matches a `LiteCommand` against the signatures in the `CommandRegistry`. It moves the leading `KEY=VALUE` assignments out of `tokens` and returns a `ClassifiedCommand`:

| Field | Holds |
| --- | --- |
| `command` | `hir::Command::Classified(ShellCommand)`, with flags and positionals, when a signature matches; otherwise `hir::Command::Unclassified(ExternalCommand)`, where every argument is a positional. |
| `env_vars` | The assignments removed, each as `KEY=VALUE`. |
| `error` | The first `ParseError`, if any. |

## Spans

Every part carries a `Span` (`../meta.rs`), a range of byte offsets into the source, wrapped with its value in `Spanned<T>`:

```rust
let source = "warp -p --disable-telemetry";
let flag = Span::new(5, 7);

assert_eq!(flag.slice(source), "-p");
assert_eq!(flag.until(Span::new(0, source.len())), Span::new(5, 27));

let name = String::from("warp").spanned(Span::new(0, 4));
assert_eq!(name.item, "warp");
assert_eq!(name.span, Span::new(0, 4));
```

use super::bytes_look_like_shell_prompt;

fn matches(input: &str) -> bool {
    bytes_look_like_shell_prompt(input.as_bytes())
}

#[test]
fn matches_dollar_prompt() {
    assert!(matches("user@host:~$ "));
    assert!(matches("$ "));
}

#[test]
fn matches_hash_root_prompt() {
    assert!(matches("root@host:~# "));
    assert!(matches("# "));
}

#[test]
fn matches_powershell_prompt() {
    assert!(matches("PS C:\\Users\\u> "));
    assert!(matches("> "));
}

#[test]
fn matches_powerline_prompts() {
    assert!(matches("❯ "));
    assert!(matches("▶ "));
    assert!(matches("» "));
    assert!(matches("λ "));
    assert!(matches("→ "));
}

#[test]
fn does_not_match_partial_prompt_chars() {
    // 缺空格不算 prompt
    assert!(!matches("$"));
    assert!(!matches("#"));
    assert!(!matches(">"));
    assert!(!matches("❯"));
}

#[test]
fn does_not_match_random_output() {
    assert!(!matches("hello world"));
    assert!(!matches("error: connection refused\n"));
}

#[test]
fn matches_with_long_preceding_output() {
    // tail 只看 256 字节,前面有 1KB 输出,只要末尾是 prompt 仍命中
    let mut s = "x".repeat(1024);
    s.push_str("$ ");
    assert!(matches(&s));
}

#[test]
fn does_not_match_quoted_prompt_in_middle() {
    // prompt 字符出现在末尾以外位置不应该误命中
    assert!(!matches("$ foo"));
    assert!(!matches("# comment"));
}

#[test]
fn matches_zsh_default_prompt() {
    assert!(matches("mws% "));
    assert!(matches("suroot@mws ~ % "));
}

#[test]
fn matches_prompts_followed_by_escape_sequences() {
    // prompt 前后夹着颜色、窗口标题、bracketed paste 等控制序列
    assert!(matches("\x1b[32muser@host\x1b[0m:~$ \x1b[0m"));
    assert!(matches("mws% \x1b[?2004h"));
    assert!(matches("\x1b]0;user@host: ~\x07user@host:~$ \x1b[K"));
    assert!(matches("\x1b]2;title\x1b\\❯ \x1b[?1h\x1b="));
}

#[test]
fn escape_sequences_alone_are_not_a_prompt() {
    assert!(!matches("Last login: today\r\n\x1b[?2004h"));
    assert!(!matches("50% \x1b[2K\rdownloading"));
}

#[test]
fn matches_a_prompt_with_no_known_ending_once_the_line_editor_waits() {
    // zsh 5.9.2 画 oh-my-zsh 默认主题(robbyrussell)的 prompt 时输出的字节
    let prompt = "\x1b[1m\x1b[7m%\x1b[27m\x1b[1m\x1b[0m     \r \r\r\x1b[0m\x1b[27m\x1b[24m\x1b[J\
                  \x1b[01;32m➜ \x1b[36m ~\x1b[00m \x1b[K";
    assert!(!matches(prompt));
    assert!(matches(&format!("{prompt}\x1b[?2004h")));
    // 用户已经打了字,或命令已经开始
    assert!(!matches(&format!("{prompt}\x1b[?2004hls")));
    assert!(!matches(&format!(
        "{prompt}\x1b[?2004hls\x1b[?2004l\r\r\nfile"
    )));
}

#[test]
fn does_not_match_a_line_editor_before_its_prompt() {
    // bash 先打开 bracketed paste,再画 prompt
    assert!(!matches("Last login: today\r\n\x1b[?2004h"));
    assert!(!matches("Last login: today\r\n\x1b]0;~\x07  \x1b[?2004h"));
}

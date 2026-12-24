//! Shell prompt 检测。供 SSH 注入器(`su_password_injector`)在等待登录完成、shell 就绪后再触发动作。
//!
//! 仅看 buffer 尾部 256 字节,去掉其中的终端控制序列(颜色、光标、标题、bracketed paste 等)后,
//! 匹配若干常见 prompt 末尾:
//! - ASCII: `$ ` / `# ` / `> ` / `% `(zsh 默认)
//! - 常见 powerline / Starship 符号: ❯  ▶  »  λ  →
//!
//! 不以这些符号结尾的 prompt(如 oh-my-zsh 默认主题的 `➜  ~ `)靠行编辑器辨认:zsh 画完
//! prompt、开始读命令行时打开 bracketed paste。

const TAIL_BYTES: usize = 256;

/// 打开 bracketed paste 的控制序列。
const BRACKETED_PASTE_ON: &[u8] = b"\x1b[?2004h";

/// 检查缓冲区末尾是否匹配 shell prompt 模式。
pub fn bytes_look_like_shell_prompt(bytes: &[u8]) -> bool {
    let raw_tail = if bytes.len() > TAIL_BYTES {
        &bytes[bytes.len() - TAIL_BYTES..]
    } else {
        bytes
    };
    let text = without_escape_sequences(raw_tail);
    let tail = text.as_slice();
    if tail.ends_with(b"$ ")
        || tail.ends_with(b"# ")
        || tail.ends_with(b"> ")
        || tail.ends_with(b"% ")
    {
        return true;
    }
    // 多字节 prompt 符号 + 空格
    if tail.ends_with(&[0xe2, 0x9d, 0xaf, 0x20])  // ❯
        || tail.ends_with(&[0xe2, 0x96, 0xb6, 0x20])  // ▶
        || tail.ends_with(&[0xc2, 0xbb, 0x20])  // »
        || tail.ends_with(&[0xce, 0xbb, 0x20])  // λ
        || tail.ends_with(&[0xe2, 0x86, 0x92, 0x20])
    // →
    {
        return true;
    }
    line_editor_waits_after_prompt(raw_tail)
}

/// 末尾是否是一行 prompt 后打开 bracketed paste:该序列之后没有文字,之前的最后一行不为空。
/// 单独一个序列不算,bash 在画 prompt 之前就打开它。
fn line_editor_waits_after_prompt(tail: &[u8]) -> bool {
    let Some(at) = tail
        .windows(BRACKETED_PASTE_ON.len())
        .rposition(|window| window == BRACKETED_PASTE_ON)
    else {
        return false;
    };
    let after = without_escape_sequences(&tail[at + BRACKETED_PASTE_ON.len()..]);
    let before = without_escape_sequences(&tail[..at]);
    let line = before
        .rsplit(|byte| matches!(byte, b'\n' | b'\r'))
        .next()
        .unwrap_or_default();
    after.is_empty() && !line.trim_ascii().is_empty()
}

/// `bytes` 去掉 ESC 开头的控制序列:CSI(`ESC [ … 终止字节`)、OSC/DCS 等字符串序列
/// (到 BEL 或 `ESC \` 为止)和两字节的 `ESC X`。序列被截断时,剩下的部分一并去掉。
fn without_escape_sequences(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != 0x1b {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        match bytes.get(i + 1) {
            Some(b'[') => {
                i += 2;
                while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                    i += 1;
                }
                i += 1;
            }
            Some(b']' | b'P' | b'_' | b'^' | b'X') => {
                i += 2;
                while i < bytes.len() {
                    if bytes[i] == 0x07 {
                        i += 1;
                        break;
                    }
                    if bytes[i] == 0x1b && bytes.get(i + 1) == Some(&b'\\') {
                        i += 2;
                        break;
                    }
                    i += 1;
                }
            }
            Some(_) => i += 2,
            None => i += 1,
        }
    }
    out
}

#[cfg(test)]
#[path = "shell_prompt_tests.rs"]
mod tests;

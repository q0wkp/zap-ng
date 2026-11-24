// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: removed a mention of USERPROFILE from a test comment, as Windows is no longer supported; renamed the Warp and Zap names to ZapNG.

//! `~/.ssh/config` → `SshConfigCandidate` 解析器与一次性加载器。
//!
//! 设计与边界见 `specs/gh-110-ssh-config-import/{PRODUCT,TECH}.md`(对应 GitHub
//! issue #110):只支持 5 个字段(`Host` / `HostName` / `User` / `Port` /
//! `IdentityFile`),跳过通配符 / 否定 `Host`、忽略 `Match` 块、`Include` 仅
//! warn 不递归、`Port` 非法返 `None` 而不是静默填 22。
//!
//! 解析器是纯函数(`parse_ssh_config(&str) -> Vec<_>`),不碰 IO、env、tokio,
//! 单元测试用字面量驱动。`load_candidates()` 是顶层 IO 包装,返回的
//! `LoadResult` 把"路径"和"结果"分开,让 UI 在 NotFound / Error 情况也能告诉
//! 用户实际尝试读的是哪个路径。

use std::path::PathBuf;

/// 一条可导入候选,来自 `~/.ssh/config` 中一个有效的 `Host` 块。
///
/// 字段是 OpenSSH `ssh_config` 的子集 —— PRODUCT.md decision I/J/K 选定
/// 的最小集。`alias` 是 `Host` 行上的字面别名,导入到 `SshServerInfo`
/// 时作为 `host` 字段使用,这样后续从 ZapNG 启动 `ssh` 时 OpenSSH 仍能
/// 应用 `~/.ssh/config` 里这个别名对应的高级指令(`ProxyJump` 等)。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshConfigCandidate {
    pub alias: String,
    pub hostname: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub identity_file: Option<PathBuf>,
}

/// 解析 `ssh_config` 文件正文,返回有序的候选列表。
///
/// 顺序按文件中 `Host` 块出现的顺序;`Host a b c` 一行展开成 3 条
/// 共享 body 的候选。具体边界规则见 `PRODUCT.md` 第 4 节(F-L)。
pub fn parse_ssh_config(content: &str) -> Vec<SshConfigCandidate> {
    let mut out = Vec::new();
    let mut state = ParseState::Outside;

    for line in content.lines() {
        // 行内 `#` 之后一律视为注释截断。OpenSSH 实际语义对引号外/内的 `#`
        // 处理有边角差异,但 PRODUCT.md decision 范围内的 5 个字段都不会
        // 在合理输入中含 `#`,naive 截断对用户预期是对的。
        let no_comment = match line.find('#') {
            Some(idx) => &line[..idx],
            None => line,
        };
        let trimmed = no_comment.trim();
        if trimmed.is_empty() {
            continue;
        }

        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let keyword = parts.next().unwrap_or("");
        let value = parts.next().unwrap_or("").trim();

        if keyword.eq_ignore_ascii_case("Host") {
            flush(&mut state, &mut out);
            let aliases = parse_host_aliases(value);
            state = if aliases.is_empty() {
                // 整行都是 wildcard / 否定模式 —— 不开新块,但要"消费"后续
                // 字段行,免得它们漏到下一个有效 Host。InMatch 状态正好就是
                // "丢弃直到下一个 Host"的语义,这里复用。
                ParseState::InMatch
            } else {
                ParseState::InHost {
                    aliases,
                    body: BodyFields::default(),
                }
            };
        } else if keyword.eq_ignore_ascii_case("Match") {
            // PRODUCT.md decision H:Match 块整段忽略,与"全 wildcard Host"
            // 走同一条 InMatch 路径。
            flush(&mut state, &mut out);
            state = ParseState::InMatch;
        } else if keyword.eq_ignore_ascii_case("Include") {
            // PRODUCT.md decision F:MVP 不递归,只 warn。状态不变,后续
            // 行仍归属当前 Host 块(若有)—— 这与 OpenSSH 的 Include 语义
            // 一致(Include 不结束当前 Host 上下文)。
            log::warn!(
                "Include directive in ssh_config is not supported by importer; \
                 hosts in `{value}` will not be imported"
            );
        } else if let ParseState::InHost { body, .. } = &mut state {
            apply_body_field(body, keyword, value);
        }
        // InMatch / Outside 下的其他 keyword:忽略。
    }

    flush(&mut state, &mut out);
    out
}

// ---------------------------------------------------------------------------
// 内部辅助
// ---------------------------------------------------------------------------

enum ParseState {
    /// 还没遇到任何 Host / Match。
    Outside,
    /// 当前在一个有效 Host 块内。`aliases` 是去掉 wildcard 后剩下的别名。
    InHost {
        aliases: Vec<String>,
        body: BodyFields,
    },
    /// 当前在被忽略的块内(`Match` 或全 wildcard 的 `Host`),消费字段直到
    /// 下一个 `Host` 或 EOF。
    InMatch,
}

#[derive(Default, Clone)]
struct BodyFields {
    hostname: Option<String>,
    user: Option<String>,
    port: Option<u16>,
    identity_file: Option<PathBuf>,
}

fn flush(state: &mut ParseState, out: &mut Vec<SshConfigCandidate>) {
    let prev = std::mem::replace(state, ParseState::Outside);
    if let ParseState::InHost { aliases, body } = prev {
        for alias in aliases {
            out.push(SshConfigCandidate {
                alias,
                hostname: body.hostname.clone(),
                user: body.user.clone(),
                port: body.port,
                identity_file: body.identity_file.clone(),
            });
        }
    }
}

/// 把 `Host a *.prod b !bad` 这样的行解析成 `["a", "b"]`。
fn parse_host_aliases(value: &str) -> Vec<String> {
    value
        .split_whitespace()
        .filter(|tok| !tok.contains('*') && !tok.contains('?') && !tok.contains('!'))
        .map(|s| s.to_string())
        .collect()
}

/// 在当前 Host 块的 body 上应用一个字段。**首次出现胜出**(匹配 OpenSSH 语义)。
fn apply_body_field(body: &mut BodyFields, keyword: &str, value: &str) {
    if keyword.eq_ignore_ascii_case("HostName") {
        if body.hostname.is_none() {
            body.hostname = Some(value.to_string());
        }
    } else if keyword.eq_ignore_ascii_case("User") {
        if body.user.is_none() {
            body.user = Some(value.to_string());
        }
    } else if keyword.eq_ignore_ascii_case("Port") {
        // 注意:首次"声明"胜出,而不是首次"有效"胜出 —— 但因为 Port 解析
        // 失败时我们填 None(PRODUCT.md decision K),first-wins 的"已声明"
        // 状态在这里和"值非 None"等价。简单起见用 is_none 守卫。
        if body.port.is_none() {
            body.port = value.parse::<u16>().ok();
        }
    } else if keyword.eq_ignore_ascii_case("IdentityFile") && body.identity_file.is_none() {
        let unquoted = strip_surrounding_quotes(value);
        body.identity_file = Some(expand_tilde(unquoted));
    }
    // 其余 keyword:忽略(MVP 只支持 5 个字段)。
}

fn strip_surrounding_quotes(s: &str) -> &str {
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

fn expand_tilde(s: &str) -> PathBuf {
    if let Some(rest) = s.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(s)
}

/// 当前用户的默认 `~/.ssh/config` 路径,跨平台。
///
/// 找不到 home 目录(罕见)时返回 `None`。
pub fn default_ssh_config_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".ssh").join("config"))
}

/// 解析结果及其来源路径,供 UI 用于错误/空状态展示。
#[derive(Debug)]
pub struct LoadResult {
    /// 实际尝试读取的路径。`None` 表示连 home 目录都拿不到。
    pub path: Option<PathBuf>,
    pub outcome: LoadOutcome,
}

#[derive(Debug)]
pub enum LoadOutcome {
    /// 文件成功读取并解析(可能列表为空)。
    Loaded(Vec<SshConfigCandidate>),
    /// 路径不存在 —— 干净状态,UI 显示"未找到"提示而不是 error。
    NotFound,
    /// IO 错误(权限、编码、磁盘 etc.)。`String` 是给用户看的可读消息。
    Error(String),
}

/// 一次性加载默认路径的 `~/.ssh/config`,返回路径 + 结果。
///
/// 设计为同步 + 无 panic:UI 在面板首次打开时调一次,典型 config <10KB,
/// 同步 IO 足够快。fs 读不存在 / 权限失败时分别走 `NotFound` / `Error`,
/// 不向上抛错。
pub fn load_candidates() -> LoadResult {
    match default_ssh_config_path() {
        Some(p) => load_candidates_from(&p),
        None => LoadResult {
            path: None,
            outcome: LoadOutcome::Error("Could not determine home directory".into()),
        },
    }
}

/// 同 [`load_candidates`],但允许调用方显式指定路径 —— 主要给单元测试用
/// (tempfile),也为未来"自定义 config 路径"设置项留接口。
pub fn load_candidates_from(path: &std::path::Path) -> LoadResult {
    let outcome = match std::fs::read_to_string(path) {
        Ok(s) => LoadOutcome::Loaded(parse_ssh_config(&s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => LoadOutcome::NotFound,
        Err(e) => LoadOutcome::Error(format!("{e}")),
    };
    LoadResult {
        path: Some(path.to_path_buf()),
        outcome,
    }
}

#[cfg(test)]
#[path = "ssh_config_parser_tests.rs"]
mod tests;

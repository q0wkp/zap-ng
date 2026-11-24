// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

/// 测试用快捷构造器,默认全 `None`,只填用例关心的字段。
fn cand(alias: &str) -> SshConfigCandidate {
    SshConfigCandidate {
        alias: alias.into(),
        hostname: None,
        user: None,
        port: None,
        identity_file: None,
    }
}

/// 最朴素的快乐路径:一个带全部 5 个字段的 Host 块,产出一条候选。
/// 这个测试驱动出最小的"Host 块识别 + 字段解析"主线;后续 case 都在
/// 它的基础上加状态机分支。
#[test]
fn single_host_with_all_fields() {
    let input = "\
Host prodbox
HostName prod.example.com
User alice
Port 2222
IdentityFile /home/alice/.ssh/id_ed25519
";
    let got = parse_ssh_config(input);
    assert_eq!(
        got,
        vec![SshConfigCandidate {
            alias: "prodbox".into(),
            hostname: Some("prod.example.com".into()),
            user: Some("alice".into()),
            port: Some(2222),
            identity_file: Some(PathBuf::from("/home/alice/.ssh/id_ed25519")),
        }]
    );
}

#[test]
fn empty_file_produces_no_candidates() {
    assert_eq!(parse_ssh_config(""), vec![]);
}

#[test]
fn comments_only_produces_no_candidates() {
    assert_eq!(parse_ssh_config("# top comment\n# another\n"), vec![]);
}

#[test]
fn host_with_only_alias_has_no_hostname_field() {
    // Importer 层(不在本模块)把 `alias` 当 `server.host` 用,这里只保证
    // parser 不臆造 hostname。
    assert_eq!(parse_ssh_config("Host foo\n"), vec![cand("foo")]);
}

#[test]
fn multiple_hosts_in_order() {
    let input = "\
Host a
User x
Host b
User y
Host c
User z
";
    let got = parse_ssh_config(input);
    let users: Vec<_> = got
        .iter()
        .map(|c| (c.alias.as_str(), c.user.as_deref()))
        .collect();
    assert_eq!(
        users,
        vec![("a", Some("x")), ("b", Some("y")), ("c", Some("z"))]
    );
}

#[test]
fn wildcard_star_host_skipped() {
    // PRODUCT.md decision G:`Host *.prod` 是模板而非机器,不进候选区。
    let input = "\
Host *.prod
User root
Host realbox
User me
";
    let got = parse_ssh_config(input);
    assert_eq!(
        got,
        vec![SshConfigCandidate {
            user: Some("me".into()),
            ..cand("realbox")
        }]
    );
}

#[test]
fn wildcard_question_host_skipped() {
    let input = "\
Host srv?
User x
";
    assert_eq!(parse_ssh_config(input), vec![]);
}

#[test]
fn negation_host_skipped() {
    let input = "\
Host !bad
User x
";
    assert_eq!(parse_ssh_config(input), vec![]);
}

#[test]
fn host_with_multiple_aliases_expands_to_separate_candidates() {
    // PRODUCT.md decision L:`Host a b c` 共享 body。
    let input = "\
Host a b c
Port 22
User shared
";
    let got = parse_ssh_config(input);
    assert_eq!(got.len(), 3);
    for (i, alias) in ["a", "b", "c"].iter().enumerate() {
        assert_eq!(got[i].alias, *alias);
        assert_eq!(got[i].port, Some(22));
        assert_eq!(got[i].user.as_deref(), Some("shared"));
    }
}

#[test]
fn host_with_mixed_aliases_filters_wildcards_keeps_literals() {
    // `Host a *.prod b` → 只导出 a 和 b。
    let input = "\
Host a *.prod b
User shared
";
    let got = parse_ssh_config(input);
    let aliases: Vec<&str> = got.iter().map(|c| c.alias.as_str()).collect();
    assert_eq!(aliases, vec!["a", "b"]);
}

#[test]
fn match_block_ignored_until_next_host() {
    // PRODUCT.md decision H:`Match` 块整段忽略,不应"污染"前一个 Host
    // 的 body,也不应当成新候选。
    let input = "\
Host a
User u_a
Match user someone
User SHOULD_NOT_APPEAR
Port 9999
Host b
User u_b
";
    let got = parse_ssh_config(input);
    assert_eq!(got.len(), 2);
    assert_eq!(got[0].alias, "a");
    assert_eq!(got[0].user.as_deref(), Some("u_a"));
    assert_eq!(got[0].port, None, "Match 块的 Port 9999 不应漏到 a");
    assert_eq!(got[1].alias, "b");
    assert_eq!(got[1].user.as_deref(), Some("u_b"));
}

#[test]
fn match_block_at_eof_does_not_panic() {
    let input = "\
Host a
User u
Match user x
User leak
";
    let got = parse_ssh_config(input);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].alias, "a");
    assert_eq!(got[0].user.as_deref(), Some("u"));
}

#[test]
fn include_directive_logged_and_skipped_outside_host() {
    // PRODUCT.md decision F:`Include` 不递归,只 warn,后续解析照旧。
    let input = "\
Include ~/.ssh/work/*.conf
Host a
User u
";
    let got = parse_ssh_config(input);
    assert_eq!(
        got,
        vec![SshConfigCandidate {
            user: Some("u".into()),
            ..cand("a")
        }]
    );
}

#[test]
fn port_invalid_string_yields_none() {
    // PRODUCT.md decision K:不静默回退 22,UI 把空 port 显示给用户看。
    let input = "Host a\n    Port not-a-number\n";
    assert_eq!(parse_ssh_config(input)[0].port, None);
}

#[test]
fn port_out_of_u16_range_yields_none() {
    let input = "Host a\n    Port 70000\n";
    assert_eq!(parse_ssh_config(input)[0].port, None);
}

#[test]
fn port_valid_yields_some() {
    let input = "Host a\n    Port 2222\n";
    assert_eq!(parse_ssh_config(input)[0].port, Some(2222));
}

#[test]
fn quoted_identity_file_has_quotes_stripped() {
    // OpenSSH 允许带空格路径用引号包裹。
    let input = "Host a\n    IdentityFile \"C:\\Users\\Jiaqi Jiang\\.ssh\\id\"\n";
    assert_eq!(
        parse_ssh_config(input)[0].identity_file,
        Some(PathBuf::from("C:\\Users\\Jiaqi Jiang\\.ssh\\id"))
    );
}

#[test]
fn tilde_in_identity_file_expanded_to_home() {
    // ~/x 展开成 $HOME/x。$HOME 在不同 CI 环境不一样,只断言前缀是 home。
    let input = "Host a\n    IdentityFile ~/keys/id\n";
    let got = parse_ssh_config(input);
    let path = got[0].identity_file.as_ref().expect("IdentityFile set");
    let home = dirs::home_dir().expect("test runner has home dir");
    assert!(
        path.starts_with(&home),
        "expected {path:?} to start with {home:?}"
    );
    assert!(
        path.ends_with("keys/id"),
        "expected {path:?} to end with keys/id"
    );
}

#[test]
fn case_insensitive_keywords() {
    let input = "host a\n    hOsTnAmE example.com\n    user alice\n    PORT 22\n";
    let got = parse_ssh_config(input);
    assert_eq!(
        got,
        vec![SshConfigCandidate {
            alias: "a".into(),
            hostname: Some("example.com".into()),
            user: Some("alice".into()),
            port: Some(22),
            identity_file: None,
        }]
    );
}

#[test]
fn repeated_field_first_wins() {
    // 匹配 OpenSSH 语义:同一 Host 块内同一字段,首次出现的胜出。
    let input = "Host a\n    Port 1\n    Port 2\n    User first\n    User second\n";
    let got = parse_ssh_config(input);
    assert_eq!(got[0].port, Some(1));
    assert_eq!(got[0].user.as_deref(), Some("first"));
}

#[test]
fn inline_trailing_comment_dropped_from_value() {
    // OpenSSH 实际上对行内 `#` 的处理边界比较模糊;我们走"保守"路线:
    // 整行扫描时遇到 `#` 截断,引号外有效。
    let input = "Host a # primary box\n    User alice # admin\n";
    let got = parse_ssh_config(input);
    assert_eq!(got[0].alias, "a");
    assert_eq!(got[0].user.as_deref(), Some("alice"));
}

#[test]
fn leading_indent_tolerated() {
    // OpenSSH 允许任意前导空白。
    let input = "  Host a\n\t  Port 22\n";
    let got = parse_ssh_config(input);
    assert_eq!(got[0].alias, "a");
    assert_eq!(got[0].port, Some(22));
}

// -----------------------------------------------------------------
// default_ssh_config_path / load_candidates_from / load_candidates
// -----------------------------------------------------------------

#[test]
fn default_path_points_under_home_dot_ssh_config() {
    // 跨平台:只要 dirs::home_dir() 拿得到值,结果就应该是
    // `<home>/.ssh/config`。CI runner 始终有 HOME。
    let got = default_ssh_config_path().expect("test runner has home dir");
    let home = dirs::home_dir().expect("test runner has home dir");
    assert!(got.starts_with(&home), "{got:?} should start with {home:?}");
    assert!(got.ends_with("config"));
    assert!(
        got.to_string_lossy()
            .replace('\\', "/")
            .ends_with(".ssh/config"),
        "{got:?} should end with .ssh/config"
    );
}

#[test]
fn load_candidates_from_nonexistent_path_returns_not_found() {
    let tmp = tempfile::tempdir().expect("create tempdir");
    let path = tmp.path().join("does_not_exist");
    let res = load_candidates_from(&path);
    assert_eq!(res.path.as_deref(), Some(path.as_path()));
    assert!(
        matches!(res.outcome, LoadOutcome::NotFound),
        "got {:?}",
        res.outcome
    );
}

#[test]
fn load_candidates_from_valid_file_returns_parsed_candidates() {
    use std::io::Write;
    let mut tmp = tempfile::NamedTempFile::new().expect("create tempfile");
    writeln!(tmp, "Host a\n    User u\n").expect("write tempfile");
    let res = load_candidates_from(tmp.path());
    match res.outcome {
        LoadOutcome::Loaded(v) => {
            assert_eq!(v.len(), 1);
            assert_eq!(v[0].alias, "a");
            assert_eq!(v[0].user.as_deref(), Some("u"));
        }
        other => panic!("expected Loaded, got {other:?}"),
    }
}

#[test]
fn load_candidates_from_empty_file_returns_loaded_empty() {
    let tmp = tempfile::NamedTempFile::new().expect("create tempfile");
    let res = load_candidates_from(tmp.path());
    match res.outcome {
        LoadOutcome::Loaded(v) => assert!(v.is_empty()),
        other => panic!("expected Loaded(empty), got {other:?}"),
    }
}

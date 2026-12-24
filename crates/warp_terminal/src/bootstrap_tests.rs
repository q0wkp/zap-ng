use super::*;

struct TestAssetProvider;

impl AssetProvider for TestAssetProvider {
    fn get(&self, path: &str) -> anyhow::Result<Cow<'_, [u8]>> {
        let content = match path {
            "bundled/bootstrap/bash.sh" => "#include hello_world",
            "bundled/bootstrap/fish.sh" => "# this is a comment\nthis_is_a_command",
            "bundled/bootstrap/zsh.sh" => {
                "asdf\n#include whitespace\n    prepended whitespace\n\n\n"
            }
            "bundled/bootstrap/pwsh.ps1" => {
                r#"# This is a comment
                Write-Output 'Testing some output'
                function test1 {
                    [Diagnostics.CodeAnalysis.SuppressMessageAttribute('PSAvoidUsingInvokeExpression', '', Justification = 'We actually need it')]
                    param([string]$command)
                    Invoke-Expression $command
                }"#
            }
            "hello_world" => "hello world!",
            "whitespace" => "no whitespace\n\n\n yes whitespace!",
            _ => anyhow::bail!("path not found in assets"),
        };
        Ok(Cow::Borrowed(content.as_bytes()))
    }
}

#[test]
fn test_include_directive() {
    assert_eq!(
        decode_script(&script_for_shell(ShellType::Bash, &TestAssetProvider)),
        "hello world!\n"
    );
}

#[test]
fn test_trims_comments() {
    assert_eq!(
        decode_script(&script_for_shell(ShellType::Fish, &TestAssetProvider)),
        "this_is_a_command\n"
    );
}

#[test]
fn test_trims_whitespace() {
    assert_eq!(
        decode_script(&script_for_shell(ShellType::Zsh, &TestAssetProvider)),
        "asdf\nno whitespace\n yes whitespace!\n prepended whitespace\n"
    );
}

#[test]
fn test_trims_powershell_specifics() {
    assert_eq!(
        decode_script(&script_for_shell(ShellType::PowerShell, &TestAssetProvider)),
        " Write-Output 'Testing some output'\n function test1 {\n param([string]$command)\n Invoke-Expression $command\n }\n"
    );
}

const BASH_BODY: &str = include_str!("../../../app/assets/bundled/bootstrap/bash_body.sh");
const ZSH_BODY: &str = include_str!("../../../app/assets/bundled/bootstrap/zsh_body.sh");
const FISH: &str = include_str!("../../../app/assets/bundled/bootstrap/fish.sh");

/// Returns the condition of the `if` around the loop that prints the MotD in a bootstrapped
/// shell, or `None` if the script has no such loop.
fn motd_guard(script: &str) -> Option<&str> {
    let lines = script.lines().collect_vec();
    let motd_loop = lines
        .iter()
        .position(|line| line.contains("for motd_file in"))?;
    lines[..motd_loop]
        .iter()
        .rev()
        .map(|line| line.trim())
        .find(|line| line.starts_with("if "))
}

#[test]
fn test_motd_printed_only_in_ssh_sessions() {
    for script in [BASH_BODY, ZSH_BODY] {
        let guard = motd_guard(script).expect("script should print the MotD in SSH sessions");
        assert!(
            guard.contains(r#""$WARP_IS_SSH" == "1""#),
            "MotD is printed outside SSH sessions: {guard}"
        );
    }
    // A remote fish session gets the MotD from the SSH wrapper, and a local one never does.
    assert_eq!(motd_guard(FISH), None);
}

#[test]
fn test_ssh_wrappers_mark_remote_sessions() {
    for script in [BASH_BODY, ZSH_BODY, FISH] {
        let (_, remote_command) = script
            .split_once("export TERM_PROGRAM='WarpTerminal'")
            .expect("script should define the SSH wrapper");
        let (remote_env, _) = remote_command
            .split_once("hook=")
            .expect("the SSH wrapper should send the SSH hook");
        assert!(remote_env.contains("export WARP_IS_SSH='1'"));
    }
}

fn decode_script(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("should not fail to decode")
}

/// Serves the bootstrap scripts as the app bundles them.
struct BundledScripts;

impl AssetProvider for BundledScripts {
    fn get(&self, path: &str) -> anyhow::Result<Cow<'_, [u8]>> {
        let content = match path {
            "bundled/bootstrap/bash_rejoin_subshell.sh" => {
                include_str!("../../../app/assets/bundled/bootstrap/bash_rejoin_subshell.sh")
            }
            "bundled/bootstrap/zsh_rejoin_subshell.sh" => {
                include_str!("../../../app/assets/bundled/bootstrap/zsh_rejoin_subshell.sh")
            }
            "bundled/bootstrap/fish_rejoin_subshell.sh" => {
                include_str!("../../../app/assets/bundled/bootstrap/fish_rejoin_subshell.sh")
            }
            _ => anyhow::bail!("path not found in assets"),
        };
        Ok(Cow::Borrowed(content.as_bytes()))
    }
}

#[test]
fn test_rejoining_a_shell_reports_it_under_the_new_session() {
    let session_id = SessionId::from(4242);
    for (shell_type, shell, session_line) in [
        (ShellType::Bash, "bash", "WARP_SESSION_ID=4242;"),
        (ShellType::Zsh, "zsh", "WARP_SESSION_ID=4242;"),
        (ShellType::Fish, "fish", "set -g WARP_SESSION_ID 4242;"),
    ] {
        let script = rejoin_subshell_script_for_shell(shell_type, &BundledScripts, session_id)
            .expect("bash, zsh and fish can be rejoined");
        assert!(
            !script.contains('\n'),
            "the script must be one line: {script}"
        );
        assert!(script.starts_with(session_line), "{script}");
        assert!(script.contains(&format!(r#"\"shell\": \"{shell}\""#)));
        assert!(script.contains(r#"\"is_subshell\": true"#));
        // No bootstrap script follows: the hook says so, and the shell reports itself.
        assert!(script.contains(r#"\"is_bootstrapped\": true"#));
        assert!(script.ends_with(";warp_bootstrapped"), "{script}");
    }
}

/// The `ssh` found first on the `PATH` of [`target_of_wrapped_ssh`]: it resolves every name as
/// `ZAP_NG_TEST_CONFIG` says and runs a remote command here.
const FAKE_SSH: &str = r#"#!/bin/sh
case " $* " in
    *" -G "*) printf '%s\n' "$ZAP_NG_TEST_CONFIG"; exit 0 ;;
    *" -O "*) exit 0 ;;
esac
for last; do :; done
SHELL=/bin/sh exec sh -c "$last"
"#;

/// The target in the SSH hook that the wrapper of `body`, run by `shell`, sends for an ssh
/// that `config`, the lines of `ssh -G`, resolves; typed on a host reached by ssh if `nested`.
#[cfg(unix)]
fn target_of_wrapped_ssh(
    shell: &str,
    body: &str,
    config: &str,
    nested: bool,
) -> Option<crate::model::ansi::SshTargetValue> {
    use std::os::unix::fs::PermissionsExt as _;

    let directory = tempfile::tempdir().unwrap();
    let ssh = directory.path().join("ssh");
    std::fs::write(&ssh, FAKE_SSH).unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    let (_, helper) = body
        .split_once("function warp_ssh_helper() {")
        .expect("the script has the wrapper");
    let (helper, _) = helper
        .split_once("return $session_status")
        .expect("the wrapper returns ssh's status");
    let script = format!(
        "init_shell_hook() {{ :; }}\nwarp_ssh_helper() {{{helper}}}\n\
         OSC_START='<' DCS_JSON_MARKER=d OSC_PARAM_SEPARATOR=';' OSC_END='>'\n\
         WARP_SESSION_ID=7 SSH_SOCKET_DIR='{}' ZAP_NG_NESTED_SSH={}\n\
         warp_ssh_helper db",
        directory.path().display(),
        u8::from(nested),
    );
    let path = std::env::var("PATH").unwrap();
    let output = command::blocking::Command::new(shell)
        .arg("-c")
        .arg(script)
        .env("PATH", format!("{}:{path}", directory.path().display()))
        .env("ZAP_NG_TEST_CONFIG", config)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let output = String::from_utf8_lossy(&output.stdout).into_owned();
    let (_, hook) = output.split_once("<d;").expect("the SSH hook was sent");
    let (hook, _) = hook.split_once('>').unwrap();
    let json = hex::decode(hook).unwrap();
    let mut hook: serde_json::Value = serde_json::from_slice(&json).expect("the hook is JSON");
    assert_eq!(hook["hook"], "SSH");
    let value: crate::model::ansi::SSHValue = serde_json::from_value(hook["value"].take()).unwrap();
    value.target
}

#[cfg(unix)]
#[test]
fn an_ssh_typed_on_a_host_reports_where_that_host_resolves_it_to() {
    use crate::model::ansi::SshTargetValue;

    let has = |program: &str| {
        std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .any(|directory| directory.join(program).is_file())
    };
    let shells = [("bash", BASH_BODY), ("zsh", ZSH_BODY)];
    for (shell, body) in shells.into_iter().filter(|(shell, _)| has(shell)) {
        let target = |config: &str| target_of_wrapped_ssh(shell, body, config, true);
        let db = SshTargetValue {
            host: "db.example.com".to_owned(),
            user: "deploy".to_owned(),
            port: 2222,
            is_direct: true,
        };
        assert_eq!(
            target("host db\nuser deploy\nhostname db.example.com\nport 2222\nproxyusefdpass no"),
            Some(db.clone()),
            "{shell}"
        );
        assert_eq!(
            target("user deploy\nhostname db.example.com\nport 2222\nproxycommand none"),
            Some(db.clone()),
            "{shell}"
        );
        // By way of another host.
        for proxy in ["proxyjump gate", "proxycommand nc -x gate:1080 %h %p"] {
            let config = format!("user deploy\nhostname db.example.com\nport 2222\n{proxy}");
            let by_proxy = SshTargetValue {
                is_direct: false,
                ..db.clone()
            };
            assert_eq!(target(&config), Some(by_proxy), "{shell}, {proxy}");
        }
        // The user ssh takes when none is named is not told.
        let own = command::blocking::Command::new("id")
            .arg("-un")
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        let own = String::from_utf8(own.stdout).unwrap();
        let config = format!("user {}\nhostname db.example.com\nport 2222", own.trim());
        let no_user = SshTargetValue {
            user: String::new(),
            ..db.clone()
        };
        assert_eq!(target(&config), Some(no_user), "{shell}");
        // What could not stand in the hook, and what is missing, leaves the target out.
        for config in [
            "user a\"b\nhostname db.example.com\nport 22",
            "user a$(id)\nhostname db.example.com\nport 22",
            "user a\nhostname fe80::1%eth0\nport 22",
            "user a\nport 22",
            "",
        ] {
            assert_eq!(target(config), None, "{shell}, {config}");
        }
        // An ssh typed on this machine needs none.
        let config = "user deploy\nhostname db.example.com\nport 2222";
        assert_eq!(target_of_wrapped_ssh(shell, body, config, false), None);
    }
}

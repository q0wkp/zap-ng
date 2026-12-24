// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use http_client::proxy::test_util::ProxySetting;
use serde_json::json;
use warp_terminal::local_tty::docker_sandbox::DockerSandboxShellStarter;

use super::*;

fn starter() -> warp_terminal::local_tty::shell::DirectShellStarter {
    serde_json::from_value(json!({
        "shell_type": "Bash",
        "shell_path": "/bin/bash",
        "args": [],
        "session_id": 1,
    }))
    .expect("a starter")
}

#[test]
fn a_local_shell_is_told_of_the_proxy_and_a_container_is_not() {
    let setting = ProxySetting::hold();
    setting.set_custom("proxy.corp:8080");

    let mut env_vars = HashMap::new();
    let sandbox = ShellStarter::DockerSandbox(DockerSandboxShellStarter::new(starter(), None));
    tell_shell_of_proxy(&sandbox, &mut env_vars);
    assert!(env_vars.is_empty());

    let shell = ShellStarter::Direct(starter());
    tell_shell_of_proxy(&shell, &mut env_vars);
    let expected = OsString::from("http://proxy.corp:8080");
    assert_eq!(env_vars.get(&OsString::from("http_proxy")), Some(&expected));
}

#[test]
fn a_variable_of_the_user_is_kept() {
    let setting = ProxySetting::hold();
    setting.set_custom("proxy.corp:8080");
    let shell = ShellStarter::Direct(starter());

    // Asked for by whoever opens the terminal.
    let given = HashMap::from([("HTTPS_PROXY".into(), "http://own.corp:1".into())]);
    let mut env_vars = given.clone();
    tell_shell_of_proxy(&shell, &mut env_vars);
    assert_eq!(env_vars, given);

    // In the environment that the shell inherits.
    setting.set_env("HTTP_PROXY", "http://own.corp:1");
    let mut env_vars = HashMap::new();
    tell_shell_of_proxy(&shell, &mut env_vars);
    assert!(env_vars.is_empty());
}

/// `ssh` sends a variable only when an option names it, and the scripts that start a remote shell
/// write out what they pass on.
#[test]
fn a_remote_shell_is_not_told_of_the_proxy() {
    for script in [
        include_str!("../../assets/bundled/bootstrap/bash_body.sh"),
        include_str!("../../assets/bundled/bootstrap/zsh_body.sh"),
        include_str!("../../assets/bundled/bootstrap/fish.sh"),
    ] {
        let script = script.to_ascii_lowercase();
        for word in [
            "sendenv",
            "setenv ",
            "http_proxy",
            "https_proxy",
            "all_proxy",
        ] {
            assert!(!script.contains(word), "{word}");
        }
    }
}

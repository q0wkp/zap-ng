// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use warp_terminal::shell::ShellType;

use super::{
    Age, SessionInfo, age, attach_command, create_on_pty_command, detach_session_command,
    is_valid_session_name, kill_session_command, list_details_command, list_sessions_command,
    look_at_terminal_command, move_check_command, moved_session_name, parse_session_list,
    parse_session_names, runs_attach, short_path, switch_client_command, warpifiable_shell,
};

#[test]
fn finds_the_program_given_to_attach() {
    assert_eq!(attach_command("zmx attach dev claude"), Some("claude"));
    assert_eq!(
        attach_command("zmx a dev claude --resume"),
        Some("claude --resume")
    );
    assert_eq!(
        attach_command("  /usr/bin/zmx   a  dev   nvim  "),
        Some("nvim")
    );
    assert_eq!(
        attach_command("zmx attach --min-window dev claude"),
        Some("claude")
    );
}

#[test]
fn ignores_attach_without_a_program() {
    assert_eq!(attach_command("zmx attach dev"), None);
    assert_eq!(attach_command("zmx a"), None);
    assert_eq!(attach_command("zmx"), None);
}

#[test]
fn ignores_other_commands() {
    assert_eq!(attach_command("zmx run dev claude"), None);
    assert_eq!(attach_command("zmxx attach dev claude"), None);
    assert_eq!(attach_command("echo zmx attach dev claude"), None);
    assert_eq!(attach_command(""), None);
}

#[test]
fn list_command_is_one_single_quoted_sh_script() {
    let command = list_sessions_command();
    let script = command
        .strip_prefix("sh -lc '")
        .and_then(|rest| rest.strip_suffix("' sh"))
        .expect("command must be `sh -lc '<script>' sh`");
    assert!(!script.contains('\''), "script: {script}");
    assert!(!script.contains('\n'), "script: {script}");
    assert!(script.ends_with("zmx list --short 2>/dev/null"));
}

#[test]
fn session_names_are_read_one_a_line() {
    assert_eq!(
        parse_session_names("dev\r\nmy build\n\n"),
        vec!["dev".to_string(), "my build".to_string()]
    );
    assert!(parse_session_names("").is_empty());
}

#[test]
fn switch_command_passes_its_arguments_quoted() {
    let command = switch_client_command("dev", "3", "it's mine");
    // The names never enter the script: it reads them as $1, $2 and $3.
    assert!(
        command
            .contains("ZMX_SESSION=\"$1\" ZMX_CLIENT=\"$2\" ZMX_SESSION_PREFIX= zmx attach \"$3\"")
    );
    assert!(command.ends_with("' sh dev 3 'it'\\''s mine'"), "{command}");
}

/// The switch command, run by a real `sh` against a fake `zmx` that records how it was called.
#[cfg(unix)]
#[test]
fn switch_command_names_the_client_inside_the_current_session() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().unwrap();
    let fake = dir.path().join("zmx");
    let record = dir.path().join("record");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\n[ \"$1\" = help ] && {{ echo '  ZMX_CLIENT  Client id'; exit 0; }}\nprintf '%s|%s|%s|%s|%s\\n' \"$ZMX_SESSION\" \"$ZMX_CLIENT\" \"${{ZMX_SESSION_PREFIX-unset}}\" \"$1\" \"$2\" > '{}'\n",
            record.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();

    // `-l` would read the user's own profile; the test only needs the script.
    let command = switch_client_command("dev", "3", "my build").replacen("sh -lc", "sh -c", 1);
    let status = command::blocking::Command::new("sh")
        .arg("-c")
        .arg(command)
        .env("PATH", format!("{}:/usr/bin:/bin", dir.path().display()))
        .env("HOME", dir.path())
        .env("ZMX_SESSION_PREFIX", "pfx-")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .status()
        .unwrap();

    assert!(status.success());
    assert_eq!(
        std::fs::read_to_string(&record).unwrap(),
        "dev|3||attach|my build\n"
    );
}

#[test]
fn an_attach_ends_a_line_only_as_its_last_command() {
    for line in [
        "zmx attach dev",
        "cd /srv; ZMX_SESSION_PREFIX= zmx a dev claude ",
        "make && /usr/bin/zmx attach dev\n",
    ] {
        assert!(super::ends_in_attach(line), "{line}");
    }
    for line in [
        "",
        "zmx attach dev; vim notes",
        "zmx attach dev || vim notes",
        "zmx attach dev | tee log",
        "while true; do zmx attach dev; done",
        "zmx attach dev &",
        "ssh -t web zmx attach dev",
        "work dev",
    ] {
        assert!(!super::ends_in_attach(line), "{line}");
    }
}

#[test]
fn an_attach_is_found_in_any_command_of_a_line() {
    assert!(runs_attach("zmx attach dev"));
    assert!(runs_attach("zmx a dev"));
    assert!(runs_attach(
        " cd -- /srv; ZMX_SESSION_PREFIX= zmx attach 'me-dev'"
    ));
    assert!(runs_attach("true && ~/.local/bin/zmx attach dev"));
    assert!(!runs_attach("zmx list"));
    assert!(!runs_attach("echo zmx attach"));
    assert!(!runs_attach("ls"));
}

#[test]
fn reads_the_details_of_each_session() {
    let output = "name=dev\tpid=123\tclients=2\tcreated=1796095974\t\
                  cwd=file://Momoka-PC/home/me/my%20project\tcmd=vim notes\tfg=vim\tenv=prd\n\
                  name=idle\tpid=7\tclients=0\tcreated=0\n";
    assert_eq!(
        parse_session_list(output),
        vec![
            SessionInfo {
                name: "dev".into(),
                pid: Some(123),
                clients: Some(2),
                created: Some(1796095974),
                cwd: Some("/home/me/my project".into()),
                command: Some("vim notes".into()),
                foreground: Some("vim".into()),
                error: None,
            },
            SessionInfo {
                name: "idle".into(),
                pid: Some(7),
                clients: Some(0),
                created: Some(0),
                ..Default::default()
            },
        ]
    );
}

#[test]
fn reads_sessions_marked_as_current_and_ones_zmx_could_not_reach() {
    let output = "\u{2192} name=here\tpid=1\tclients=1\tcreated=5\r\n  \
                  name=gone\terr=ConnectionRefused\tstatus=cleaning up\n";
    let sessions = parse_session_list(output);
    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions[0].name, "here");
    assert_eq!(sessions[0].clients, Some(1));
    assert_eq!(sessions[1].name, "gone");
    assert_eq!(sessions[1].error.as_deref(), Some("ConnectionRefused"));
    assert_eq!(sessions[1].clients, None);
}

#[test]
fn skips_what_is_not_a_session() {
    assert!(parse_session_list("no sessions found in /run/user/1000/zmx\n\n").is_empty());
    assert!(parse_session_list("").is_empty());
}

#[test]
fn a_working_directory_without_a_host_is_still_a_path() {
    let sessions = parse_session_list("name=a\tcwd=file:///srv/app\nname=b\tcwd=/opt\n");
    assert_eq!(sessions[0].cwd.as_deref(), Some("/srv/app"));
    assert_eq!(sessions[1].cwd.as_deref(), Some("/opt"));
}

#[test]
fn the_commands_name_sessions_in_full_and_report_a_missing_zmx() {
    for command in [
        list_details_command(),
        kill_session_command("a b"),
        detach_session_command("a b"),
    ] {
        assert!(command.starts_with("sh -lc '"), "{command}");
        assert!(command.contains("ZMX_SESSION_PREFIX= zmx "), "{command}");
        assert!(command.contains("|| exit 127"), "{command}");
    }
    assert!(kill_session_command("a b").ends_with(" sh 'a b'"));
    assert!(detach_session_command("x").contains("ZMX_SESSION=\"$1\""));
    assert!(list_details_command().contains("unset ZMX_SESSION;"));
}

#[test]
fn the_terminal_in_a_session_is_looked_at_by_its_shell() {
    let command = look_at_terminal_command(70);
    assert!(command.starts_with("sh -lc '"), "{command}");
    assert!(command.ends_with(" sh 70"), "{command}");
}

#[test]
fn ages_are_given_in_the_largest_unit() {
    assert_eq!(age(1000, 1030), Age::JustNow);
    assert_eq!(age(1000, 1000 + 5 * 60 + 2), Age::Minutes(5));
    assert_eq!(age(0, 3 * 3600 + 59), Age::Hours(3));
    assert_eq!(age(0, 2 * 86_400 + 1), Age::Days(2));
    assert_eq!(age(2000, 1000), Age::JustNow);
}

#[test]
fn paths_in_the_home_directory_start_with_a_tilde() {
    assert_eq!(short_path("/home/me/src", Some("/home/me")), "~/src");
    assert_eq!(short_path("/home/me", Some("/home/me/")), "~");
    assert_eq!(short_path("/home/meow", Some("/home/me")), "/home/meow");
    assert_eq!(short_path("/srv", None), "/srv");
    assert_eq!(short_path("/srv", Some("/")), "/srv");
}

#[test]
fn session_names_must_make_a_file_name() {
    assert!(is_valid_session_name("dev-2"));
    assert!(is_valid_session_name("my work"));
    assert!(!is_valid_session_name(""));
    assert!(!is_valid_session_name("a/b"));
    assert!(!is_valid_session_name(".."));
}

#[test]
fn bash_zsh_and_fish_in_the_foreground_are_warpified() {
    assert_eq!(warpifiable_shell("bash"), Some(ShellType::Bash));
    assert_eq!(warpifiable_shell("-zsh"), Some(ShellType::Zsh));
    assert_eq!(warpifiable_shell("/bin/zsh"), Some(ShellType::Zsh));
    assert_eq!(warpifiable_shell("fish"), Some(ShellType::Fish));
}

#[test]
fn other_foreground_programs_are_not_warpified() {
    for program in ["pwsh", "vim", "claude", "bashtop", ""] {
        assert_eq!(warpifiable_shell(program), None, "{program}");
    }
}

/// A zmx whose help does not list `ZMX_CLIENT` is not asked to switch: it would move the leader.
#[cfg(unix)]
#[test]
fn switch_command_fails_on_a_zmx_that_does_not_know_the_client() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().unwrap();
    let fake = dir.path().join("zmx");
    let record = dir.path().join("record");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\n[ \"$1\" = help ] && {{ echo '  ZMX_SESSION  Session name'; exit 0; }}\necho \"$1\" > '{}'\n",
            record.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();

    // `-l` would read the user's own profile; the test only needs the script.
    let command = switch_client_command("dev", "3", "other").replacen("sh -lc", "sh -c", 1);
    let status = command::blocking::Command::new("sh")
        .arg("-c")
        .arg(command)
        .env("PATH", format!("{}:/usr/bin:/bin", dir.path().display()))
        .env("HOME", dir.path())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .status()
        .unwrap();

    assert_eq!(status.code(), Some(super::CLIENT_UNSUPPORTED_STATUS));
    assert!(!record.exists(), "zmx was asked to attach");
}

#[test]
fn moved_session_name_takes_the_running_program() {
    let none: Vec<String> = vec![];
    assert_eq!(
        moved_session_name(
            Some("FOO=1 /usr/bin/claude --resume"),
            Some("/srv/app"),
            &none
        ),
        "claude"
    );
    assert_eq!(moved_session_name(None, Some("/srv/app/"), &none), "app");
    assert_eq!(moved_session_name(None, Some("/"), &none), "shell");
    assert_eq!(moved_session_name(None, None, &none), "shell");
    assert_eq!(
        moved_session_name(Some("  "), Some("/home/u/my dir"), &none),
        "my-dir"
    );
}

#[test]
fn moved_session_name_numbers_past_existing_names() {
    let existing = vec!["claude".to_string(), "claude-2".to_string()];
    assert_eq!(
        moved_session_name(Some("claude"), None, &existing),
        "claude-3"
    );
    assert_eq!(moved_session_name(Some("vim x"), None, &existing), "vim");
}

/// Runs `command` as ZapNG does, with a stub zmx first on PATH that logs its arguments.
fn run_with_stub_zmx(command: &str, stub: &str) -> (Option<i32>, String, String) {
    let dir = tempfile::tempdir().unwrap();
    let zmx = dir.path().join("zmx");
    std::fs::write(&zmx, format!("#!/bin/sh\n{stub}\n")).unwrap();
    let mut permissions = std::fs::metadata(&zmx).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
    std::fs::set_permissions(&zmx, permissions).unwrap();
    let command = command.replacen("sh -lc", "sh -c", 1);
    let output = command::blocking::Command::new("sh")
        .arg("-c")
        .arg(command)
        .env("PATH", format!("{}:/usr/bin:/bin", dir.path().display()))
        .env("HOME", dir.path())
        .env("ZMX_SESSION", "outer")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn move_check_command_lists_sessions_where_zmx_takes_a_pty() {
    let stub =
        r#"case "$1" in help) echo "  --pty-fd N";; list) echo dev; echo "s=$ZMX_SESSION";; esac"#;
    let (status, stdout, _) = run_with_stub_zmx(&move_check_command(), stub);
    assert_eq!(status, Some(0));
    assert_eq!(stdout, "dev\ns=\n");
}

#[test]
fn move_check_command_fails_where_zmx_takes_no_pty() {
    let (status, _, _) = run_with_stub_zmx(&move_check_command(), "echo usage");
    assert_eq!(status, Some(super::PTY_FD_UNSUPPORTED_STATUS));
}

#[test]
fn create_on_pty_command_names_the_session_in_full() {
    let stub = r#"echo "$ZMX_SESSION_PREFIX|$ZMX_SESSION|$*" >&2"#;
    let (status, _, stderr) = run_with_stub_zmx(&create_on_pty_command("it's"), stub);
    assert_eq!(status, Some(0));
    assert_eq!(stderr, "||create --pty-fd 3 it's\n");
}

#[test]
fn a_line_that_is_one_shell_starts_a_shell_of_the_same_host_and_user() {
    for line in ["bash", "zsh -l", "/usr/bin/fish", " bash --norc -i "] {
        assert!(super::runs_only_a_shell(line), "{line}");
    }
    for line in [
        "",
        "ssh db",
        "sudo -s",
        "su",
        "docker exec -it box bash",
        "bash -c 'ssh db'",
        "bash deploy.sh",
        "bash; ssh db",
        "bash && ssh db",
        "exec bash",
        "standby",
    ] {
        assert!(!super::runs_only_a_shell(line), "{line}");
    }
}

#[cfg(unix)]
#[test]
fn detach_command_names_the_client_inside_its_session() {
    let stub = r#"case "$1" in
        version) printf 'zmx\t\t1.0\nfeatures\tdetach-client report-leaving\n';;
        *) echo "$ZMX_SESSION|$ZMX_CLIENT|${ZMX_SESSION_PREFIX-unset}|$*";;
    esac"#;
    let (status, stdout, _) = run_with_stub_zmx(&super::detach_client_command("it's", "3"), stub);
    assert_eq!(status, Some(0));
    assert_eq!(stdout, "it's|3||detach\n");
}

/// Such a zmx detaches every client of the session, whatever client it is given.
#[cfg(unix)]
#[test]
fn detach_command_is_not_run_by_a_zmx_that_would_detach_everyone() {
    // Its directory can bear the feature's name.
    let stub = r#"case "$1" in
        version) printf 'zmx\t\t1.0\nsocket_dir\t/run/detach-client\n';;
        help) echo '  ZMX_CLIENT  Client id';;
        *) echo "ran $*";;
    esac"#;
    let (status, stdout, _) = run_with_stub_zmx(&super::detach_client_command("dev", "3"), stub);
    assert_eq!(status, Some(super::CLIENT_UNSUPPORTED_STATUS));
    assert_eq!(stdout, "");
}

#[test]
fn a_client_that_is_gone_is_told_from_other_failures() {
    use super::{ClientRequestFailure, client_request_failure};

    for (status, failure) in [
        (Some(2), ClientRequestFailure::NoSuchClient),
        (Some(3), ClientRequestFailure::Unsupported),
        (Some(126), ClientRequestFailure::Unsupported),
        // zmx gave another error, is not installed, ssh failed, or no command ran.
        (Some(1), ClientRequestFailure::Other),
        (Some(127), ClientRequestFailure::Other),
        (Some(255), ClientRequestFailure::Other),
        (None, ClientRequestFailure::Other),
    ] {
        assert_eq!(client_request_failure(status), failure, "{status:?}");
    }
}

#[cfg(unix)]
#[test]
fn switch_command_passes_on_how_zmx_failed() {
    let stub = r#"case "$1" in
        help) echo '  ZMX_CLIENT  Client id';;
        *) echo 'error: no client 3 in session "dev"' >&2; exit 2;;
    esac"#;
    let (status, _, stderr) = run_with_stub_zmx(&switch_client_command("dev", "3", "api"), stub);
    assert_eq!(status, Some(2));
    assert_eq!(stderr, "error: no client 3 in session \"dev\"\n");
}

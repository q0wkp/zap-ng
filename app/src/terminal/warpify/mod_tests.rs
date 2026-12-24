use std::path::Path;
use std::process::Stdio;

use channel_versions::overrides::TargetOS;
use command::blocking::Command;
use warp_terminal::shell::ShellType;

use super::subshell_bootstrap_success_block_bytes;
use crate::terminal::model::terminal_model::SubshellInitializationInfo;

fn auto_warpify_command(shell_type: ShellType) -> String {
    let info = SubshellInitializationInfo {
        spawning_command: shell_type.name().to_owned(),
        was_triggered_by_rc_file_snippet: false,
        env_var_collection_name: None,
        ssh_connection_info: None,
        warpified_for_zmx: false,
        is_bootstrapped: false,
    };
    let (command, is_executable) =
        subshell_bootstrap_success_block_bytes(&info, shell_type, TargetOS::Linux);
    assert!(is_executable);
    String::from_utf8(command).expect("the snippet is UTF-8")
}

fn is_on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
}

/// Runs `command` in `shell` with `home` as the home directory, where the shell looks for its RC
/// file.
fn run_in_home(shell: &str, command: &str, home: &Path) {
    let status = Command::new(shell)
        .arg("-c")
        .arg(command)
        .env("HOME", home)
        .env_remove("ZDOTDIR")
        .env_remove("XDG_CONFIG_HOME")
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .expect("the shell starts");
    assert!(status.success(), "{shell} -c {command:?} failed: {status}");
}

#[test]
fn test_auto_warpify_snippet_names_the_rc_file_and_the_shell() {
    let command = auto_warpify_command(ShellType::Zsh);
    assert!(command.starts_with("grep -qs 'SourcedRcFileForWarp' ~/.zshrc || "));
    assert!(command.contains(r#""shell": "zsh""#));
    assert!(command.ends_with(">> ~/.zshrc"));
}

/// Running the snippet again leaves one copy of it in the RC file, and the shell then reads the
/// file without errors.
#[test]
fn test_auto_warpify_snippet_is_added_once() {
    for (shell_type, rc_file) in [
        (ShellType::Bash, ".bashrc"),
        (ShellType::Zsh, ".zshrc"),
        (ShellType::Fish, ".config/fish/config.fish"),
    ] {
        let shell = shell_type.name();
        if !is_on_path(shell) {
            continue;
        }
        let home = tempfile::tempdir().expect("a temporary home");
        let rc_path = home.path().join(rc_file);
        std::fs::create_dir_all(rc_path.parent().unwrap()).unwrap();
        std::fs::write(&rc_path, "# the user's own settings\n").unwrap();

        let command = auto_warpify_command(shell_type);
        run_in_home(shell, &command, home.path());
        run_in_home(shell, &command, home.path());

        let rc = std::fs::read_to_string(&rc_path).unwrap();
        assert!(rc.starts_with("# the user's own settings\n"), "{rc}");
        assert_eq!(rc.matches("# Auto-Warpify").count(), 1, "{shell}: {rc}");

        // An interactive shell that reads the RC file sends the hook.
        let output = Command::new(shell)
            .args(["-i", "-c", "true"])
            .env("HOME", home.path())
            .env_remove("ZDOTDIR")
            .env_remove("XDG_CONFIG_HOME")
            .stdin(Stdio::null())
            .output()
            .expect("the shell starts");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("\x1bP$f{\"hook\": \"SourcedRcFileForWarp\"")
                && stdout.contains("}}\x1b\\"),
            "{shell} sent {stdout:?}, stderr {:?}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

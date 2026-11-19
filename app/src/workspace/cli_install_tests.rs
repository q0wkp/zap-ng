use std::fs;
use std::os::unix::fs::symlink;

use anyhow::Result;

use super::*;

#[test]
fn path_resolves_to_detects_matching_symlink() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let source = temp_dir.path().join("source");
    let target = temp_dir.path().join("target");

    fs::write(&source, "wrapper")?;
    assert!(!path_resolves_to(&target, &source));

    symlink(&source, &target)?;
    assert!(path_resolves_to(&target, &source));

    Ok(())
}

#[test]
fn admin_script_takes_paths_from_its_arguments() {
    assert_eq!(
        admin_script("ln -sf --", 2, "Install the command."),
        "on run argv\n\
         do shell script (\"ln -sf --\" & \" \" & quoted form of item 1 of argv & \" \" & quoted form of item 2 of argv) \
         with prompt \"Install the command.\" with administrator privileges\n\
         end run"
    );
}

/// Runs the shell command the admin scripts build, without the privileges, on paths whose
/// characters are special to AppleScript or to the shell.
#[test]
fn shell_command_on_arguments_keeps_special_characters_in_paths() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let source = temp_dir.path().join(r#"so "ur\ce'; touch $HOME #"#);
    let target = temp_dir.path().join(r#"tar "get' && `id` $(id)"#);
    fs::write(&source, "wrapper")?;

    let shell_command = shell_command_on_arguments("ln -sf --", 2);
    let script = format!("on run argv\ndo shell script ({shell_command})\nend run");
    let output = Command::new("osascript")
        .arg("-e")
        .arg(&script)
        .arg(&source)
        .arg(&target)
        .output()?;

    assert!(
        output.status.success(),
        "osascript failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read_link(&target)?, source);
    assert_eq!(fs::read_dir(temp_dir.path())?.count(), 2);

    Ok(())
}

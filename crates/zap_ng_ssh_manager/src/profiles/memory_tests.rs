// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::profiles::document::SharedCredential;
use crate::profiles::typed::parse_typed_ssh;

fn typed(line: &str) -> TypedSsh {
    let tokens: Vec<String> = line.split_whitespace().map(str::to_string).collect();
    parse_typed_ssh(line, &tokens).unwrap()
}

fn profile(id: &str, host: &str, user: &str, port: u16) -> Profile {
    let mut profile = Profile {
        id: id.into(),
        name: id.into(),
        ..Default::default()
    };
    profile.settings.host = Some(host.into());
    profile.settings.user = Some(user.into());
    profile.settings.port = Some(port);
    profile
}

fn openssh_host(alias: &str) -> Profile {
    Profile {
        id: format!("openssh-config:{alias}"),
        name: alias.into(),
        is_builtin: true,
        openssh_alias: Some(alias.into()),
        ..Default::default()
    }
}

fn no_env(_: &str) -> Option<String> {
    None
}

fn owner(document: &ProfilesDocument, builtins: &[Profile], line: &str) -> Option<MemoryOwner> {
    typed_memory_owner(document, builtins, &typed(line), no_env)
}

#[test]
fn a_launched_session_has_the_memory_of_what_was_launched() {
    assert_eq!(
        launched_memory_owner(&profile("p", "web.lan", "root", 22)),
        Some(MemoryOwner::Profile("p".into()))
    );
    assert_eq!(
        launched_memory_owner(&openssh_host("bastion")),
        Some(MemoryOwner::OpenSsh("bastion".into()))
    );
    // A quick connect is stored nowhere, and the template is no host.
    assert_eq!(
        launched_memory_owner(&profile("", "web.lan", "root", 22)),
        None
    );
    assert_eq!(
        launched_memory_owner(&crate::profiles::template_profile()),
        None
    );
}

#[test]
fn a_typed_ssh_has_the_memory_of_the_one_profile_it_fits() {
    let document = ProfilesDocument {
        profiles: vec![
            profile("web", "web.lan", "deploy", 22),
            profile("db", "db.lan", "postgres", 2222),
        ],
        ..Default::default()
    };
    let web = Some(MemoryOwner::Profile("web".into()));
    assert_eq!(owner(&document, &[], "ssh web.lan"), web);
    assert_eq!(owner(&document, &[], "ssh deploy@WEB.lan"), web);
    // Another user, another port or another host is another login.
    assert_eq!(owner(&document, &[], "ssh root@web.lan"), None);
    assert_eq!(owner(&document, &[], "ssh -p 2200 web.lan"), None);
    assert_eq!(owner(&document, &[], "ssh db.lan"), None);
    assert_eq!(
        owner(&document, &[], "ssh -p 2222 db.lan"),
        Some(MemoryOwner::Profile("db".into()))
    );
    assert_eq!(owner(&document, &[], "ssh 10.0.0.9"), None);
}

#[test]
fn a_typed_ssh_that_fits_two_profiles_has_no_memory() {
    let document = ProfilesDocument {
        profiles: vec![
            profile("a", "web.lan", "deploy", 22),
            profile("b", "web.lan", "root", 22),
        ],
        ..Default::default()
    };
    assert_eq!(owner(&document, &[], "ssh web.lan"), None);
    // Not the alias's either: the command is ambiguous.
    assert_eq!(
        owner(&document, &[openssh_host("web.lan")], "ssh web.lan"),
        None
    );
    assert_eq!(
        owner(&document, &[], "ssh root@web.lan"),
        Some(MemoryOwner::Profile("b".into()))
    );
}

#[test]
fn a_profiles_user_may_come_from_a_credential_or_be_asked() {
    let mut document = ProfilesDocument::default();
    document.credentials.push(SharedCredential {
        id: "c".into(),
        username: "ops".into(),
        ..Default::default()
    });
    let mut shared = profile("shared", "one.lan", "root", 22);
    shared.settings.credential = Some("c".into());
    document.profiles = vec![shared, profile("asks", "two.lan", "", 22)];
    assert_eq!(
        owner(&document, &[], "ssh ops@one.lan"),
        Some(MemoryOwner::Profile("shared".into()))
    );
    assert_eq!(owner(&document, &[], "ssh root@one.lan"), None);
    assert_eq!(
        owner(&document, &[], "ssh anyone@two.lan"),
        Some(MemoryOwner::Profile("asks".into()))
    );
}

#[test]
fn a_typed_alias_without_a_profile_has_the_alias_memory() {
    let document = ProfilesDocument::default();
    let builtins = [crate::profiles::template_profile(), openssh_host("bastion")];
    assert_eq!(
        owner(&document, &builtins, "ssh bastion"),
        Some(MemoryOwner::OpenSsh("bastion".into()))
    );
    assert_eq!(owner(&document, &builtins, "ssh Bastion"), None);
    assert_eq!(owner(&document, &builtins, "ssh elsewhere"), None);
}

#[test]
fn an_owner_reads_back_from_its_key() {
    for owner in [
        MemoryOwner::Profile("7b0c".into()),
        MemoryOwner::OpenSsh("bastion".into()),
    ] {
        assert_eq!(MemoryOwner::from_key(&owner.key()), owner);
    }
    assert_eq!(MemoryOwner::OpenSsh("a".into()).key(), "openssh:a");
}

#[test]
fn a_memory_within_the_limit_is_given_whole() {
    assert_eq!(context_excerpt("- one\n- two\n\n"), "- one\n- two");
    assert_eq!(context_excerpt(""), "");
    let exact = "x".repeat(MEMORY_CONTEXT_LIMIT);
    assert_eq!(context_excerpt(&exact), exact);
}

#[test]
fn a_longer_memory_is_cut_after_a_whole_line_and_says_so() {
    let line = "- 记住这台机器的磁盘很小\n";
    let text = line.repeat(MEMORY_CONTEXT_LIMIT / line.len() + 20);
    let excerpt = context_excerpt(&text);
    let (kept, note) = excerpt.rsplit_once('\n').unwrap();
    assert!(kept.len() <= MEMORY_CONTEXT_LIMIT);
    assert!(text.starts_with(kept));
    assert!(kept.ends_with("磁盘很小"), "cut inside a line");
    assert_eq!(
        note,
        format!(
            "[Memory cut here: {} of {} bytes shown. The rest is in the file only.]",
            kept.len(),
            text.trim_end().len()
        )
    );
    // The same text always gives the same excerpt.
    assert_eq!(context_excerpt(&text), excerpt);

    // One line longer than the limit is cut at a character, never inside one.
    let one = "长".repeat(MEMORY_CONTEXT_LIMIT);
    let excerpt = context_excerpt(&one);
    assert!(excerpt.starts_with("长长"));
    assert!(excerpt.contains("[Memory cut here:"));
}

#[test]
fn notes_are_appended_as_list_lines() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("memory.md");
    append_note(&path, "  the disk is small  ", false).unwrap();
    append_note(&path, "deploys go\nthrough  make", false).unwrap();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "- the disk is small\n- deploys go through make\n"
    );
    // What the user wrote stays as it is, with or without a final line break.
    std::fs::write(&path, "# web-1\nKept by hand").unwrap();
    append_note(&path, "记住：用 pnpm", false).unwrap();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "# web-1\nKept by hand\n- 记住：用 pnpm\n"
    );
}

#[test]
fn a_note_that_may_not_be_written_changes_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("memory.md");
    std::fs::write(&path, "- kept\n").unwrap();
    assert!(matches!(
        append_note(&path, " \n ", false),
        Err(MemoryError::Empty)
    ));
    assert!(matches!(
        append_note(&path, &"x".repeat(MEMORY_NOTE_LIMIT + 1), false),
        Err(MemoryError::TooLong)
    ));
    assert!(matches!(
        append_note(
            &path,
            "-----BEGIN OPENSSH PRIVATE KEY----- b3BlbnNzaC1rZXk",
            false
        ),
        Err(MemoryError::PrivateKey)
    ));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "- kept\n");

    // A memory at its limit takes no more, so that all of it is always given.
    let full = format!("{}\n", "y".repeat(MEMORY_CONTEXT_LIMIT - 4));
    std::fs::write(&path, &full).unwrap();
    assert!(matches!(
        append_note(&path, "one more", false),
        Err(MemoryError::Full)
    ));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), full);
}

#[test]
fn a_directory_is_made_only_where_asked() {
    let directory = tempfile::tempdir().unwrap();
    let gone = directory.path().join("renamed").join("memory.md");
    assert!(matches!(
        append_note(&gone, "note", false),
        Err(MemoryError::NoDirectory)
    ));
    assert!(!gone.parent().unwrap().exists());

    let alias = directory
        .path()
        .join("openssh")
        .join("bastion")
        .join("memory.md");
    append_note(&alias, "note", true).unwrap();
    assert_eq!(std::fs::read_to_string(&alias).unwrap(), "- note\n");
}

#[test]
fn an_empty_file_is_made_for_the_editor_and_an_existing_one_is_kept() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("openssh").join("a").join("memory.md");
    ensure_memory_file(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
    std::fs::write(&path, "kept").unwrap();
    ensure_memory_file(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "kept");
    assert_eq!(read_memory(&directory.path().join("none")), "");
}

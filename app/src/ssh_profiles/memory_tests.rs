// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::collections::HashMap;

use smol_str::SmolStr;
use warp_terminal::model::ansi::SshTargetValue;
use warpui::{App, ViewHandle};
use zap_ng_ssh_manager::profiles::ProfileSettings;

use super::*;
use crate::ssh_profiles::SshProfileLaunch;
use crate::ssh_profiles::test_support::terminal_with_open_session;
use crate::terminal::TerminalView;
use crate::terminal::model::session::{BootstrapSessionType, IsSSHWrapperSession, SessionInfo};
use crate::terminal::model::terminal_model::SubshellInitializationInfo;
use crate::terminal::ssh::util::parse_interactive_ssh_command;

const LOCAL: u64 = 1;
const GATE: u64 = 2;
const DB: u64 = 3;
const CACHE: u64 = 4;
const ROOT_ON_DB: u64 = 5;
const CONTAINER_ON_GATE: u64 = 6;
const BEHIND_ALIAS: u64 = 7;
const FROM_CONTAINER: u64 = 8;
const PLAIN_SSH: u64 = 9;

fn shell(id: u64, typed_in: u64, host: &str) -> SessionInfo {
    SessionInfo {
        session_type: BootstrapSessionType::WarpifiedRemote,
        spawning_session_id: Some(SessionId::from(typed_in)),
        ..SessionInfo::new_for_test()
            .with_id(id)
            .with_hostname(host.to_owned())
            .with_user("me".to_owned())
    }
}

fn entered_by(command: &str, shell: SessionInfo) -> SessionInfo {
    SessionInfo {
        subshell_info: Some(SubshellInitializationInfo {
            spawning_command: command.to_owned(),
            was_triggered_by_rc_file_snippet: false,
            env_var_collection_name: None,
            warpified_for_zmx: false,
            is_bootstrapped: false,
            ssh_connection_info: parse_interactive_ssh_command(command),
        }),
        ..shell
    }
}

/// The login shell of a host that an `ssh` typed in the shell `typed_in` on another leads to.
fn login(id: u64, typed_in: u64, host: &str, target: Option<&str>) -> SessionInfo {
    SessionInfo {
        is_ssh_wrapper_session: IsSSHWrapperSession::Yes {
            socket_path: remote_server::nested::local_path(
                SessionId::from(typed_in),
                "/home/me/.ssh/socket",
            ),
            external_control_master: false,
        },
        ssh_wrapper_command: Some(format!("ssh {host}")),
        ssh_target: target.map(|host| SshTargetValue {
            host: host.to_owned(),
            user: String::new(),
            port: 22,
            is_direct: true,
        }),
        ..shell(id, typed_in, host)
    }
}

/// The shells of a tab connected to `gate`: `db`'s from there, `cache`'s from `db`, and what
/// else can be started on the way.
fn sessions() -> Vec<SessionInfo> {
    let mut gate = entered_by("ssh gate.example.com", shell(GATE, LOCAL, "gate"));
    gate.aliases = HashMap::from([(SmolStr::from("standby"), "ssh standby".to_owned())]);
    vec![
        SessionInfo::new_for_test().with_id(LOCAL),
        gate,
        login(DB, GATE, "db", Some("db.example.com")),
        login(CACHE, DB, "cache", Some("cache.example.com")),
        entered_by("sudo -s", shell(ROOT_ON_DB, DB, "db")),
        entered_by(
            "docker exec -it app bash",
            shell(CONTAINER_ON_GATE, GATE, "4f1d"),
        ),
        // A twin that reports the host name of the first.
        entered_by("standby", shell(BEHIND_ALIAS, GATE, "gate")),
        login(
            FROM_CONTAINER,
            CONTAINER_ON_GATE,
            "db",
            Some("db.example.com"),
        ),
        entered_by("ssh db", shell(PLAIN_SSH, GATE, "db")),
    ]
}

fn host_for_agent(sessions: &Sessions, model: &TerminalModel, active: u64) -> AgentHost {
    AgentHost::of_terminal(model, sessions, Some(SessionId::from(active)))
}

fn target(host: &str) -> Option<NestedTarget> {
    Some(NestedTarget {
        host: host.to_owned(),
        port: 22,
        user: None,
        is_direct: true,
    })
}

#[test]
fn the_agents_host_is_told_by_every_ssh_on_the_way() {
    let mut sessions_model = Sessions::new_for_test();
    for session in sessions() {
        sessions_model.register_session_for_test(session);
    }
    // By the shell at the prompt, and the ones an ssh logged in to on the way there.
    for (active, logins, host) in [
        (LOCAL, &[][..], AgentHost::OfTab),
        (GATE, &[(GATE, LOCAL)], AgentHost::OfTab),
        (
            DB,
            &[(GATE, LOCAL), (DB, GATE)],
            AgentHost::Further(vec![target("db.example.com")]),
        ),
        (
            ROOT_ON_DB,
            &[(GATE, LOCAL), (DB, GATE)],
            AgentHost::Further(vec![target("db.example.com")]),
        ),
        (
            CACHE,
            &[(GATE, LOCAL), (DB, GATE), (CACHE, DB)],
            AgentHost::Further(vec![target("db.example.com"), target("cache.example.com")]),
        ),
        // The host the ssh was typed on is not known, or where it leads was not told.
        (
            FROM_CONTAINER,
            &[(GATE, LOCAL), (FROM_CONTAINER, CONTAINER_ON_GATE)],
            AgentHost::Further(vec![None, target("db.example.com")]),
        ),
        (
            PLAIN_SSH,
            &[(GATE, LOCAL), (PLAIN_SSH, GATE)],
            AgentHost::Further(vec![None]),
        ),
        (CONTAINER_ON_GATE, &[(GATE, LOCAL)], AgentHost::Unknown),
        (BEHIND_ALIAS, &[(GATE, LOCAL)], AgentHost::Unknown),
        // The first host's shell has not come to its prompt, or the second one's has not.
        (LOCAL, &[(GATE, LOCAL)], AgentHost::OfTab),
        (GATE, &[(GATE, LOCAL), (DB, GATE)], AgentHost::Unknown),
        // The second host was left, and no prompt has said so yet.
        (DB, &[(GATE, LOCAL)], AgentHost::Unknown),
        // A shell that is not known.
        (99, &[(GATE, LOCAL)], AgentHost::Unknown),
    ] {
        let mut model = TerminalModel::mock(None, None);
        for (login, typed_in) in logins {
            model.log_in_by_ssh_for_test(SessionId::from(*login), SessionId::from(*typed_in));
        }
        assert_eq!(
            host_for_agent(&sessions_model, &model, active),
            host,
            "at {active} after {logins:?}"
        );
    }
}

#[test]
fn an_ssh_that_runs_on_a_host_leads_to_one_that_cannot_be_told() {
    let mut sessions_model = Sessions::new_for_test();
    for session in sessions() {
        sessions_model.register_session_for_test(session);
    }
    for (shell, command, host) in [
        (GATE, "ssh db", AgentHost::Unknown),
        (GATE, "standby", AgentHost::Unknown),
        (GATE, "tail -f log", AgentHost::OfTab),
        // The tab's own ssh, to a host without shell integration.
        (LOCAL, "ssh gate.example.com", AgentHost::OfTab),
    ] {
        let mut model = TerminalModel::mock(None, None);
        model.simulate_long_running_block(command, "");
        model
            .block_list_mut()
            .active_block_mut()
            .set_session_id(SessionId::from(shell));
        assert_eq!(
            host_for_agent(&sessions_model, &model, shell),
            host,
            "{command} in {shell}"
        );
    }
}

fn profile(id: &str, name: &str, host: &str) -> Profile {
    Profile {
        id: id.to_owned(),
        name: name.to_owned(),
        settings: ProfileSettings {
            host: Some(host.to_owned()),
            user: Some("me".to_owned()),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// A tab of the first of `profiles`, each with its name in its memory.
fn tab_of_first(app: &mut App, profiles: Vec<Profile>) -> ViewHandle<TerminalView> {
    let terminal = terminal_with_open_session(app);
    terminal.update(app, |view, _| {
        let line = "ssh gate.example.com".to_owned();
        view.set_ssh_profile_launch(SshProfileLaunch::new(&profiles[0], None, line));
    });
    SshProfiles::handle(app).update(app, |model, ctx| {
        let ids: Vec<String> = profiles.iter().map(|profile| profile.id.clone()).collect();
        model.update(ctx, |document| document.profiles = profiles);
        for id in ids {
            let path = model
                .memory_path(&MemoryOwner::Profile(id.clone()))
                .unwrap();
            std::fs::write(path, format!("- this is {id}\n")).unwrap();
        }
    });
    terminal
}

fn memory(
    app: &App,
    terminal: &ViewHandle<TerminalView>,
    targets: &[Option<&str>],
) -> Option<HostMemory> {
    let host = if targets.is_empty() {
        AgentHost::OfTab
    } else {
        AgentHost::Further(targets.iter().map(|host| host.and_then(target)).collect())
    };
    app.read(|ctx| host_memory_for_terminal(terminal.id(), &host, ctx))
}

#[test]
fn the_memory_is_that_of_the_host_the_agent_works_on() {
    App::test((), |mut app| async move {
        let terminal = tab_of_first(
            &mut app,
            vec![
                profile("gate", "Gate", "gate.example.com"),
                profile("db", "Database", "db.example.com"),
                profile("web-a", "Web A", "web.example.com"),
                profile("web-b", "Web B", "web.example.com"),
                profile("cache", "Cache", "cache.example.com"),
            ],
        );
        let text = |targets: &[Option<&str>]| {
            memory(&app, &terminal, targets).map(|memory| (memory.name, memory.text))
        };
        let of = |name: &str, id: &str| Some((name.to_owned(), format!("- this is {id}\n")));

        assert_eq!(text(&[]), of("Gate", "gate"));
        assert_eq!(text(&[Some("db.example.com")]), of("Database", "db"));
        // Three hosts deep it is the innermost one's.
        assert_eq!(
            text(&[Some("db.example.com"), Some("cache.example.com")]),
            of("Cache", "cache")
        );
        assert_eq!(
            text(&[None, Some("cache.example.com")]),
            of("Cache", "cache")
        );
        // No profile, two that fit, and an ssh that did not tell where it leads: none, and
        // never the memory of a host on the way.
        assert_eq!(text(&[Some("other.example.com")]), None);
        assert_eq!(text(&[Some("web.example.com")]), None);
        assert_eq!(text(&[None]), None);
        assert_eq!(text(&[Some("db.example.com"), None]), None);
        // `exit` leads back to the first one's.
        assert_eq!(text(&[]), of("Gate", "gate"));
        let unknown =
            app.read(|ctx| host_memory_for_terminal(terminal.id(), &AgentHost::Unknown, ctx));
        assert_eq!(unknown, None);
    })
}

/// The agent is told of a host by its name, so two hosts never share one.
#[test]
fn hosts_called_the_same_are_told_apart() {
    App::test((), |mut app| async move {
        let terminal = tab_of_first(
            &mut app,
            vec![
                profile("one", "web", "gate.example.com"),
                profile("two", "web", "db.example.com"),
            ],
        );
        let first = memory(&app, &terminal, &[]).unwrap().name;
        let second = memory(&app, &terminal, &[Some("db.example.com")])
            .unwrap()
            .name;
        assert_ne!(first, second);
        for name in [first, second] {
            assert!(name.starts_with("web (profiles/"), "{name}");
        }
    })
}

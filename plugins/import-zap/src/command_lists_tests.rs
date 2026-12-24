// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use serde_json::json;

use super::*;
use crate::test_support::Home;

fn list(entries: &[&str]) -> Vec<String> {
    entries.iter().map(ToString::to_string).collect()
}

fn lists(allow: &[&str], ask: &[&str]) -> CommandLists {
    CommandLists {
        allow: Some(list(allow)),
        ask: Some(list(ask)),
    }
}

#[test]
fn the_profiles_lists_are_united_in_order_without_duplicates() {
    let merged = merge_command_lists(
        &CommandLists::default(),
        &[
            lists(&["git status", "ls"], &["rm .*", "curl .*"]),
            lists(&["ls", "make test"], &["curl .*", "git push.*", "rm .*"]),
        ],
        &[],
    );
    assert_eq!(
        merged,
        lists(
            &["git status", "ls", "make test"],
            &["rm .*", "curl .*", "git push.*"]
        )
    );
}

#[test]
fn the_global_lists_keep_their_entries_and_come_first() {
    let merged = merge_command_lists(
        &lists(&["cargo test"], &["ssh .*", "rm .*"]),
        &[lists(&["ls", "cargo test"], &["rm .*", "curl .*"])],
        &[],
    );
    assert_eq!(
        merged,
        lists(&["cargo test", "ls"], &["ssh .*", "rm .*", "curl .*"])
    );
}

#[test]
fn a_built_in_entry_removed_from_every_profile_stays_removed() {
    let built_in = list(&["rm .*", "curl .*"]);
    let merged = merge_command_lists(
        &CommandLists::default(),
        &[lists(&[], &["curl .*"]), lists(&[], &["curl .*"])],
        &built_in,
    );
    assert_eq!(merged, lists(&[], &["curl .*"]));
}

#[test]
fn a_profile_without_an_ask_list_has_the_built_in_one() {
    let built_in = list(&["rm .*", "curl .*"]);
    let merged = merge_command_lists(
        &CommandLists::default(),
        &[
            lists(&[], &["git push.*"]),
            CommandLists {
                allow: None,
                ask: None,
            },
        ],
        &built_in,
    );
    assert_eq!(merged, lists(&[], &["git push.*", "rm .*", "curl .*"]));
}

#[test]
fn an_ask_list_emptied_by_the_user_stays_empty() {
    let merged = merge_command_lists(
        &CommandLists::default(),
        &[lists(&[], &[])],
        &list(&["rm .*"]),
    );
    assert_eq!(merged, lists(&[], &[]));
}

#[test]
fn without_profiles_nothing_is_added() {
    let built_in = list(&["rm .*"]);
    let global = lists(&["ls"], &["curl .*"]);
    assert_eq!(merge_command_lists(&global, &[], &built_in), global);
    assert_eq!(
        merge_command_lists(&CommandLists::default(), &[], &built_in),
        CommandLists::default()
    );
}

/// A home directory whose configuration directory holds these two files, where there is a text.
fn home(settings: &str, zap_ng: &str) -> Home {
    let home = Home::new();
    for (name, text) in [(SETTINGS_FILE, settings), (ZAP_NG_FILE, zap_ng)] {
        if !text.is_empty() {
            std::fs::write(home.config().join(name), text).unwrap();
        }
    }
    home
}

/// The text of the file `name`; empty where there is none.
fn text(home: &Home, name: &str) -> String {
    std::fs::read_to_string(home.config().join(name)).unwrap_or_default()
}

/// The list `key` in `zap-ng.toml`.
fn global(home: &Home, key: &str) -> Option<Vec<String>> {
    global_list(&text(home, ZAP_NG_FILE).parse().unwrap(), key).unwrap()
}

/// What a profile without an ask list asks about.
fn built_in_ask() -> Vec<String> {
    BUILT_IN_ASK
        .map(|command| format!(r"{command}(\s.*)?"))
        .into()
}

/// A profile's JSON with these lists.
fn stored(name: &str, allow: &[&str], ask: &[&str]) -> Json {
    let entries = |list: &[&str]| -> Vec<Json> {
        list.iter()
            .map(|entry| json!({"AnchoredRegex": format!("^{entry}$")}))
            .collect()
    };
    json!({
        "name": name, "is_default_profile": name == "Default", "read_files": "AgentDecides",
        PROFILE_ASK: entries(ask), PROFILE_ALLOW: entries(allow), "context_window_limit": 200000,
    })
}

/// The tables with these objects, each a profile.
fn tables(objects: &[String]) -> Json {
    let row = |id: usize, data: &String| json!({"rowid": id, "id": id, "data": data});
    json!({
        OBJECTS: objects.iter().enumerate().map(|(id, data)| row(id, data)).collect::<Vec<_>>(),
        METADATA: (0..objects.len())
            .map(|id| json!({"rowid": id, "object_type": PROFILE_TYPE, "shareable_object_id": id}))
            .collect::<Vec<_>>(),
    })
}

/// Runs the step with `tables` in the database.
fn run_with(home: &Home, tables: &Json) -> Result<Json, String> {
    home.run(4, tables)
}

/// Runs the step without a database.
fn run(home: &Home) -> Result<Json, String> {
    run_with(home, &json!({}))
}

#[test]
fn the_profiles_in_the_file_give_up_their_lists_and_nothing_else() {
    let settings = r#"# mine
[appearance]
theme = "dark" # at night

[agents.execution_profiles.default]
name = "Default"
command_denylist = ["git push.*"]
command_allowlist = [
  "git status", # harmless
  "ls",
]
# only this one
directory_allowlist = ["/srv"]

[agents.execution_profiles.profile-1]
name = "Second"
command_denylist = ["git push.*", "make .*"]
command_allowlist = ["ls", "make .*"]
unknown = 1
"#;
    let zap_ng = "# also mine\n[agent]\ndefault = \"zap\"\n";
    let home = home(settings, zap_ng);
    assert_eq!(run(&home), Ok(Json::Null));

    assert_eq!(
        text(&home, SETTINGS_FILE),
        r#"# mine
[appearance]
theme = "dark" # at night

[agents.execution_profiles.default]
name = "Default"
# only this one
directory_allowlist = ["/srv"]

[agents.execution_profiles.profile-1]
name = "Second"
unknown = 1
"#
    );
    // An entry one profile allowed and another asked about is on both, and is asked about.
    assert_eq!(
        text(&home, ZAP_NG_FILE),
        format!(
            "{zap_ng}command_allow_list = [\n  \"git status\",\n  \"ls\",\n  \"make .*\",\n]\n\
             command_ask_list = [\n  \"git push.*\",\n  \"make .*\",\n]\n"
        )
    );
}

#[test]
fn lists_nobody_changed_are_not_written() {
    let built_in = built_in_ask();
    let mut turned = built_in.clone();
    turned.reverse();
    let settings = |ask: &str| {
        format!("[agents.execution_profiles.default]\nname = \"Default\"\n{ask}command_allowlist = []\n")
    };
    for ask in [
        String::new(),
        format!("command_denylist = {built_in:?}\n"),
        format!("command_denylist = {turned:?}\n"),
    ] {
        let home = home(&settings(&ask), "");
        run(&home).unwrap();
        assert!(!home.config().join(ZAP_NG_FILE).exists(), "{ask}");
        assert_eq!(
            text(&home, SETTINGS_FILE),
            "[agents.execution_profiles.default]\nname = \"Default\"\n"
        );
    }
}

#[test]
fn a_profile_that_left_its_list_out_asks_about_the_built_in_entries() {
    let home = home(
        "[agents.execution_profiles]\ndefault = { command_denylist = [\"make .*\"] }\nb = {}\n",
        "",
    );
    run(&home).unwrap();
    let mut expected = list(&["make .*"]);
    expected.extend(built_in_ask());
    assert_eq!(global(&home, ASK), Some(expected));
    assert_eq!(global(&home, ALLOW), None);
}

#[test]
fn what_the_user_emptied_or_removed_stays_so() {
    let home = home(
        "[agents.execution_profiles.default]\ncommand_denylist = []\n",
        "",
    );
    run(&home).unwrap();
    assert_eq!(global(&home, ASK), Some(Vec::new()));

    // Whatever runs the step again finds the user's lists as they are now.
    let mine = "[agent]\ncommand_allow_list = []\ncommand_ask_list = ['rm .*']\n";
    std::fs::write(home.config().join(ZAP_NG_FILE), mine).unwrap();
    run(&home).unwrap();
    assert_eq!(text(&home, ZAP_NG_FILE), mine);
}

#[test]
fn the_profiles_in_the_database_are_read_where_the_file_has_none() {
    let home = Home::new();
    let first = stored("Default", &["git status"], &["git push.*"]).to_string();
    let second = stored("Second", &["ls", "git status"], &["rm .*"]).to_string();
    let changes = run_with(&home, &tables(&[first.clone(), second])).unwrap();
    assert_eq!(global(&home, ALLOW), Some(list(&["git status", "ls"])));
    assert_eq!(global(&home, ASK), Some(list(&["git push.*", "rm .*"])));
    assert!(!home.config().join(SETTINGS_FILE).exists());

    let changes = changes.as_array().unwrap();
    assert_eq!(changes.len(), 2);
    assert_eq!(
        (
            &changes[0]["table"],
            &changes[0]["column"],
            &changes[0]["from"]
        ),
        (&json!(OBJECTS), &json!(DATA), &json!(first))
    );
    let to: Json = serde_json::from_str(changes[0]["to"].as_str().unwrap()).unwrap();
    assert_eq!(
        to,
        json!({
            "name": "Default", "is_default_profile": true, "read_files": "AgentDecides",
            "context_window_limit": 200000,
        })
    );
    // Without the lists there is nothing left to take.
    let left: Vec<String> = changes
        .iter()
        .map(|change| change["to"].as_str().unwrap().to_owned())
        .collect();
    let before = text(&home, ZAP_NG_FILE);
    assert_eq!(run_with(&home, &tables(&left)), Ok(Json::Null));
    assert_eq!(text(&home, ZAP_NG_FILE), before);
}

#[test]
fn the_profiles_in_the_file_go_before_their_old_copy_in_the_database() {
    let home = home(
        "[agents.execution_profiles.default]\ncommand_denylist = [\"make .*\"]\n",
        "",
    );
    let copy = stored("Default", &["removed since"], &["rm .*"]).to_string();
    let changes = run_with(&home, &tables(&[copy])).unwrap();
    assert_eq!(global(&home, ALLOW), None);
    assert_eq!(global(&home, ASK), Some(list(&["make .*"])));
    // The copy loses its lists too, so that no later run takes them.
    assert_eq!(changes.as_array().unwrap().len(), 1);
}

#[test]
fn other_objects_and_unknown_forms_in_the_database_are_left_alone() {
    let home = Home::new();
    let strange = r#"{"is_default_profile":true,"command_allowlist":["ls"]}"#;
    let mut tables = tables(&["not JSON".into(), strange.into(), strange.into()]);
    tables[METADATA][2]["object_type"] = json!("GENERIC_STRING_JSON_PREFERENCE");
    assert_eq!(run_with(&home, &tables), Ok(Json::Null));
    assert_eq!(std::fs::read_dir(home.config()).unwrap().count(), 0);
}

#[test]
fn the_lists_from_before_there_were_profiles_count_for_a_default_profile_never_stored() {
    let settings = "[agents.profiles]\n\
        agent_mode_command_execution_allowlist = ['ls(\\s.*)?', 'make test', 'which .*']\n\
        agent_mode_command_execution_denylist = ['rm .*']\n\
        agent_mode_coding_file_read_allowlist = ['/srv']\n";
    let left = "[agents.profiles]\nagent_mode_coding_file_read_allowlist = ['/srv']\n";

    let old = home(settings, "");
    run(&old).unwrap();
    assert_eq!(global(&old, ALLOW), Some(list(&["make test"])));
    assert_eq!(global(&old, ASK), Some(list(&["rm .*"])));
    assert_eq!(text(&old, SETTINGS_FILE), left);

    // Beside another profile that was stored.
    let second = stored("Second", &["ls"], &["make .*"]).to_string();
    let beside = home(settings, "");
    run_with(&beside, &tables(&[second])).unwrap();
    assert_eq!(global(&beside, ALLOW), Some(list(&["make test", "ls"])));
    assert_eq!(global(&beside, ASK), Some(list(&["rm .*", "make .*"])));

    // Once the default profile is stored, ZapNG has not used them any more.
    let default = stored("Default", &[], &["make .*"]).to_string();
    let stored = home(settings, "");
    run_with(&stored, &tables(&[default])).unwrap();
    assert_eq!(global(&stored, ALLOW), None);
    assert_eq!(global(&stored, ASK), Some(list(&["make .*"])));
    assert_eq!(text(&stored, SETTINGS_FILE), settings);
}

#[test]
fn the_deny_list_takes_its_new_name_and_an_empty_one_goes() {
    let named = home(
        "",
        "[agent]\ncommand_blacklist = ['rm -rf /.*']\nother = 1\n",
    );
    run(&named).unwrap();
    assert_eq!(global(&named, DENY), Some(list(&["rm -rf /.*"])));
    assert!(!text(&named, ZAP_NG_FILE).contains(OLD_DENY));

    let empty = home("", "[agent]\ncommand_blacklist = []\nother = 1\n");
    run(&empty).unwrap();
    assert_eq!(text(&empty, ZAP_NG_FILE), "[agent]\nother = 1\n");
}

#[test]
fn a_file_or_a_list_that_cannot_be_read_leaves_everything_and_is_not_quoted() {
    let good = "[agents.execution_profiles.default]\ncommand_allowlist = [\"secret\"]\n";
    for (settings, zap_ng, error) in [
        (
            "[agents.execution_profiles.default]\ncommand_allowlist = [\"secret\n",
            "",
            "settings.toml, line 2",
        ),
        (
            good,
            "[agent\ncommand_ask_list = ['secret']\n",
            "zap-ng.toml, line 1",
        ),
        (
            "[agents.execution_profiles.default]\ncommand_allowlist = [\"secret\", 1]\n",
            "",
            "settings.toml: agents.execution_profiles.default.command_allowlist",
        ),
        (
            "[agents.execution_profiles.other]\ncommand_allowlist = [\"secret\"]\n",
            "",
            "settings.toml: agents.execution_profiles has no profile default",
        ),
        (
            good,
            "[agent]\ncommand_allow_list = \"secret\"\n",
            "zap-ng.toml: agent.command_allow_list",
        ),
        (good, "agent = \"secret\"\n", "zap-ng.toml: agent"),
    ] {
        let home = home(settings, zap_ng);
        let failure = run(&home).unwrap_err();
        assert!(failure.starts_with(error), "{failure}");
        assert!(!failure.contains("secret"), "{failure}");
        assert_eq!(text(&home, SETTINGS_FILE), settings);
        assert_eq!(text(&home, ZAP_NG_FILE), zap_ng);
    }
}

#[test]
fn a_run_stopped_between_the_two_files_is_completed_by_the_next() {
    let settings = "[agents.execution_profiles.default]\ncommand_allowlist = [\"ls\"]\n\
        command_denylist = [\"rm .*\"]\n";
    let whole = home(settings, "");
    run(&whole).unwrap();

    // The new lists were in place, and settings.toml was only written under another name.
    let stopped = home(settings, &text(&whole, ZAP_NG_FILE));
    std::fs::write(stopped.config().join("settings.toml.migrating"), "[agen").unwrap();
    run(&stopped).unwrap();
    for name in [SETTINGS_FILE, ZAP_NG_FILE] {
        assert_eq!(text(&stopped, name), text(&whole, name));
    }
    assert_eq!(std::fs::read_dir(stopped.config()).unwrap().count(), 2);
}

#[test]
fn a_settings_file_that_is_a_link_stays_one() {
    let home = Home::new();
    let file = home.config().join("mine.toml");
    std::fs::write(
        &file,
        "[agents.execution_profiles.default]\ncommand_allowlist = [\"ls\"]\n",
    )
    .unwrap();
    let link = home.config().join(SETTINGS_FILE);
    std::os::unix::fs::symlink("mine.toml", &link).unwrap();
    run(&home).unwrap();
    assert!(link.is_symlink());
    assert_eq!(
        std::fs::read_to_string(file).unwrap(),
        "[agents.execution_profiles.default]\n"
    );
}

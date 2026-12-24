// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use cloud_object_models::{AIExecutionProfile, DEFAULT_COMMAND_EXECUTION_DENYLIST};
use warp_core::execution_mode::ExecutionMode;
use warp_features::FeatureFlag;
use warpui::App;

use super::*;
use crate::LaunchMode;
use crate::ai::execution_profiles::ExecutionProfilesConfig;
use crate::ai::mcp::templatable_manager::TemplatableMCPServerManager;
use crate::auth::AuthStateProvider;
use crate::cloud_object::model::persistence::CloudModel;
use crate::network::NetworkStatus;
use crate::server::cloud_objects::update_manager::UpdateManager;
use crate::settings::PrivacySettings;
use crate::test_util::settings::initialize_settings_for_tests_with_mode;
use crate::workspaces::user_workspaces::UserWorkspaces;

const LISTS: [CommandList; 2] = [CommandList::Allow, CommandList::Ask];

fn initialize(app: &mut App, mode: ExecutionMode, is_sandboxed: bool) {
    initialize_settings_for_tests_with_mode(app, mode, is_sandboxed);
    app.add_singleton_model(|_| AuthStateProvider::new_for_test());
    app.add_singleton_model(|_| NetworkStatus::new());
    app.add_singleton_model(UpdateManager::mock);
    app.add_singleton_model(CloudModel::mock);
    app.add_singleton_model(|_| TemplatableMCPServerManager::default());
    app.add_singleton_model(PrivacySettings::mock);
    app.add_singleton_model(UserWorkspaces::default_mock);
}

fn add_profiles_model(app: &mut App, launch_mode: LaunchMode) {
    app.add_singleton_model(|ctx| AIExecutionProfilesModel::new(&launch_mode, ctx));
}

fn command_line(is_sandboxed: bool) -> LaunchMode {
    LaunchMode::CommandLine {
        command: warp_cli::CliCommand::Whoami,
        global_options: warp_cli::GlobalOptions::default(),
        debug: false,
        is_sandboxed,
        computer_use_override: None,
    }
}

fn entry(pattern: &str) -> AgentModeCommandExecutionPredicate {
    AgentModeCommandExecutionPredicate::new_regex(pattern).unwrap()
}

fn default_profile(app: &App) -> ExecutionProfileId {
    app.read(|app| AIExecutionProfilesModel::as_ref(app).default_profile_id())
}

/// The entries of `list` under `profile`.
fn under(app: &App, list: CommandList, profile: &ExecutionProfileId) -> Entries {
    app.read(|app| entries(list, profile, app))
}

/// A profile whose two lists hold `make mine`, as a synced or an older one may.
fn profile_with_lists() -> AIExecutionProfile {
    AIExecutionProfile {
        name: "Mine".to_owned(),
        command_allowlist: vec![entry("make mine")],
        command_denylist: vec![entry("make mine")],
        ..Default::default()
    }
}

#[test]
fn adding_and_removing_changes_one_list_and_repeats_nothing() {
    App::test((), |mut app| async move {
        initialize(&mut app, ExecutionMode::App, false);
        add_profiles_model(&mut app, LaunchMode::new_for_unit_test());
        let profile = default_profile(&app);
        for (list, other) in [
            (CommandList::Allow, CommandList::Ask),
            (CommandList::Ask, CommandList::Allow),
        ] {
            let before = under(&app, list, &profile);
            let other_before = under(&app, other, &profile);
            app.update(|ctx| add(list, entry("make x"), ctx));
            app.update(|ctx| add(list, entry("make x"), ctx));
            let mut expected = before.clone();
            expected.push(entry("make x"));
            assert_eq!(under(&app, list, &profile), expected);
            assert_eq!(under(&app, other, &profile), other_before);

            app.update(|ctx| remove(list, &entry("make x"), ctx));
            assert_eq!(under(&app, list, &profile), before);
        }
    });
}

/// A new profile, and one whose stored lists hold entries, answer with the global lists, and
/// neither brings an entry back that the user removed.
#[test]
fn every_profile_has_the_global_lists_and_adds_nothing_to_them() {
    let _guard = FeatureFlag::FileBackedExecutionProfiles.override_enabled(true);
    App::test((), |mut app| async move {
        initialize(&mut app, ExecutionMode::App, false);
        add_profiles_model(&mut app, LaunchMode::new_for_unit_test());
        let removed = DEFAULT_COMMAND_EXECUTION_DENYLIST[0].clone();
        app.update(|ctx| {
            add(CommandList::Allow, entry("make test"), ctx);
            add(CommandList::Ask, entry("make deploy"), ctx);
            remove(CommandList::Ask, &removed, ctx);
        });
        let default = default_profile(&app);
        let expected = LISTS.map(|list| under(&app, list, &default));
        assert!(expected[0].contains(&entry("make test")));
        assert!(expected[1].contains(&entry("make deploy")));
        assert!(!expected[1].contains(&removed));

        let new = app
            .update(|ctx| {
                AIExecutionProfilesModel::handle(ctx)
                    .update(ctx, |profiles, ctx| profiles.create_profile(ctx))
            })
            .unwrap();
        // As a synced or hand-edited settings file brings a profile in.
        let from_elsewhere = ExecutionProfileId::parse("mine").unwrap();
        app.update(|ctx| {
            AISettings::handle(ctx).update(ctx, |settings, ctx| {
                let mut profiles: ExecutionProfilesConfig =
                    settings.execution_profiles.value().clone();
                profiles.insert(from_elsewhere.clone(), profile_with_lists());
                settings
                    .execution_profiles
                    .set_value(profiles, ctx)
                    .unwrap();
            });
        });
        for profile in [&default, &new, &from_elsewhere] {
            assert_eq!(LISTS.map(|list| under(&app, list, profile)), expected);
        }
    });
}

/// Nobody can answer in a sandboxed run, so its ask list is empty, whatever the user's holds.
#[test]
fn a_sandboxed_run_without_a_named_profile_asks_about_nothing() {
    App::test((), |mut app| async move {
        initialize(&mut app, ExecutionMode::Sdk, true);
        add_profiles_model(&mut app, command_line(true));
        app.update(|ctx| {
            add(CommandList::Ask, entry("make deploy"), ctx);
            add(CommandList::Allow, entry("make test"), ctx);
        });
        let own = default_profile(&app);
        assert!(under(&app, CommandList::Ask, &own).is_empty());
        assert_eq!(
            under(&app, CommandList::Allow, &own),
            vec![entry("make test")]
        );
        // A profile named on the command line is the user's, with the user's ask list.
        let named = ExecutionProfileId::parse("mine").unwrap();
        assert!(under(&app, CommandList::Ask, &named).contains(&entry("make deploy")));
    });
}

#[test]
fn a_command_line_run_outside_a_sandbox_has_the_global_ask_list() {
    App::test((), |mut app| async move {
        initialize(&mut app, ExecutionMode::Sdk, false);
        add_profiles_model(&mut app, command_line(false));
        app.update(|ctx| add(CommandList::Ask, entry("make deploy"), ctx));
        let asked = under(&app, CommandList::Ask, &default_profile(&app));
        assert!(asked.contains(&entry("make deploy")));
        assert_eq!(asked.len(), DEFAULT_COMMAND_EXECUTION_DENYLIST.len() + 1);
    });
}

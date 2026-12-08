// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use settings::Setting as _;
use warp_core::features::FeatureFlag;
use warpui::{App, SingletonEntity};

use crate::LaunchMode;
use crate::ai::execution_profiles::profiles::AIExecutionProfilesModel;
use crate::ai::execution_profiles::{
    AIExecutionProfile, ActionPermission, CloudAIExecutionProfile, CloudAIExecutionProfileModel,
    ExecutionProfileId,
};
use crate::ai::mcp::TemplatableMCPServerManager;
use crate::auth::AuthStateProvider;
use crate::cloud_object::model::persistence::{CloudModel, CloudModelEvent};
use crate::cloud_object::{CloudObjectMetadata, CloudObjectPermissions};
use crate::network::NetworkStatus;
use crate::server::cloud_objects::update_manager::UpdateManager;
use crate::server::ids::{ClientId, ServerId, SyncId};
use crate::settings::{AISettings, PrivacySettings};
use crate::test_util::settings::initialize_settings_for_tests;
use crate::workspaces::user_workspaces::UserWorkspaces;

/// Install the minimal singleton graph needed to construct an
/// `AIExecutionProfilesModel` and exercise its CloudModel interactions.
fn install_singletons(app: &mut App, auth_state: AuthStateProvider) {
    initialize_settings_for_tests(app);
    app.add_singleton_model(|_| auth_state);
    app.add_singleton_model(|_| NetworkStatus::new());
    app.add_singleton_model(UpdateManager::mock);
    app.add_singleton_model(CloudModel::mock);
    app.add_singleton_model(|_| TemplatableMCPServerManager::default());
    app.add_singleton_model(PrivacySettings::mock);
    app.add_singleton_model(UserWorkspaces::default_mock);
}

fn collection_with_profile(
    id: &str,
    name: &str,
    permission: ActionPermission,
) -> crate::ai::execution_profiles::ExecutionProfilesConfig {
    let mut profiles = crate::ai::execution_profiles::ExecutionProfilesConfig::default();
    profiles.insert(
        ExecutionProfileId::parse(id).expect("test profile key should be valid"),
        AIExecutionProfile {
            name: name.to_string(),
            read_files: permission,
            ..Default::default()
        },
    );
    profiles
}

/// Regression test for the onboarding autonomy bug where
/// `edit_profile_internal` would silently drop edits made to an `Unsynced`
/// default profile whenever `personal_drive` returned `None` (logged-out
/// users). `apply_agent_settings` calls `set_*` on the default profile the
/// moment onboarding completes, which can happen before the user logs in
/// (e.g. `LoginSlideEvent::LoginLaterConfirmed`), so those edits must
/// persist on the local `Unsynced` state rather than being dropped.
#[test]
fn edits_persist_on_unsynced_default_profile_when_logged_out() {
    App::test((), |mut app| async move {
        install_singletons(&mut app, AuthStateProvider::new_logged_out_for_test());
        let profile_model = app.add_singleton_model(|ctx| {
            AIExecutionProfilesModel::new(&LaunchMode::new_for_unit_test(), ctx)
        });

        let default_profile_id = profile_model.read(&app, |model, _ctx| model.default_profile_id());

        // Sanity-check the precondition: the baseline `apply_code_diffs`
        // on a fresh default profile is the enum default (`AgentDecides`).
        profile_model.read(&app, |model, ctx| {
            assert!(
                matches!(
                    model.default_profile(ctx).data().apply_code_diffs,
                    ActionPermission::AgentDecides
                ),
                "unexpected baseline apply_code_diffs"
            );
        });

        // Apply the edit that onboarding would make for the Full autonomy
        // preset. Before the fix, this call no-ops because
        // `personal_drive` is `None` while the profile is `Unsynced` — the
        // `set_apply_code_diffs` value was cloned, mutated, then dropped
        // without being written back to `default_profile_state`.
        profile_model.update(&mut app, |model, ctx| {
            model.set_apply_code_diffs(&default_profile_id, &ActionPermission::AlwaysAllow, ctx);
        });

        profile_model.read(&app, |model, ctx| {
            assert_eq!(
                model.default_profile(ctx).data().apply_code_diffs,
                ActionPermission::AlwaysAllow,
                "edit was dropped: default profile still has the baseline \
                 apply_code_diffs value after an edit made while logged out",
            );
        });
    })
}

#[test]
fn explicit_local_collection_is_preserved_from_onboarding() {
    let _guard = FeatureFlag::FileBackedExecutionProfiles.override_enabled(true);

    App::test((), |mut app| async move {
        install_singletons(&mut app, AuthStateProvider::new_for_test());
        app.update(|ctx| {
            AISettings::handle(ctx).update(ctx, |settings, ctx| {
                settings
                    .execution_profiles
                    .set_value(
                        collection_with_profile(
                            "pre-login",
                            "Pre-login",
                            ActionPermission::AlwaysAllow,
                        ),
                        ctx,
                    )
                    .unwrap();
            });
        });

        let profile_model = app.add_singleton_model(|ctx| {
            AIExecutionProfilesModel::new(&LaunchMode::new_for_unit_test(), ctx)
        });
        profile_model.update(&mut app, |model, ctx| {
            model.migrate_settings_profiles(ctx);
        });

        profile_model.read(&app, |model, ctx| {
            assert!(model.should_preserve_onboarding_profile(ctx));
        });
        app.read(|ctx| {
            assert!(
                AISettings::as_ref(ctx)
                    .execution_profiles
                    .value()
                    .profile(&ExecutionProfileId::parse("pre-login").unwrap())
                    .is_some()
            );
        });
    });
}

#[test]
fn migration_imports_local_legacy_profiles_with_deterministic_keys() {
    let _guard = FeatureFlag::FileBackedExecutionProfiles.override_enabled(true);

    App::test((), |mut app| async move {
        install_singletons(&mut app, AuthStateProvider::new_for_test());
        let default_sync_id = SyncId::ClientId(ClientId::new());
        let custom_sync_id = SyncId::ClientId(ClientId::new());
        let default_profile = CloudAIExecutionProfile::new(
            default_sync_id,
            CloudAIExecutionProfileModel::new(AIExecutionProfile {
                name: "Default".to_string(),
                is_default_profile: true,
                execute_commands: ActionPermission::AlwaysAllow,
                ..Default::default()
            }),
            CloudObjectMetadata::mock(),
            CloudObjectPermissions::mock_personal(),
        );
        let custom_profile = CloudAIExecutionProfile::new(
            custom_sync_id,
            CloudAIExecutionProfileModel::new(AIExecutionProfile {
                name: "Review".to_string(),
                is_default_profile: false,
                read_files: ActionPermission::AlwaysAllow,
                ..Default::default()
            }),
            CloudObjectMetadata::mock(),
            CloudObjectPermissions::mock_personal(),
        );
        CloudModel::handle(&app).update(&mut app, |cloud_model, _ctx| {
            cloud_model.add_object(default_sync_id, default_profile);
            cloud_model.add_object(custom_sync_id, custom_profile);
        });

        let profile_model = app.add_singleton_model(|ctx| {
            AIExecutionProfilesModel::new(&LaunchMode::new_for_unit_test(), ctx)
        });
        profile_model.update(&mut app, |model, ctx| {
            model.migrate_settings_profiles(ctx);
        });

        let custom_key = ExecutionProfileId::from_legacy_sync_id(custom_sync_id);
        app.read(|ctx| {
            let profiles = AISettings::as_ref(ctx).execution_profiles.value();
            assert_eq!(
                profiles
                    .profile(&ExecutionProfileId::default_profile())
                    .map(|profile| profile.execute_commands),
                Some(ActionPermission::AlwaysAllow)
            );
            assert_eq!(
                profiles
                    .profile(&custom_key)
                    .map(|profile| profile.read_files),
                Some(ActionPermission::AlwaysAllow)
            );
            assert_eq!(
                CloudModel::as_ref(ctx)
                    .get_all_objects_of_type::<
                        crate::cloud_object::model::generic_string_model::GenericStringObjectId,
                        CloudAIExecutionProfileModel,
                    >()
                    .count(),
                2
            );
        });
    });
}

#[test]
fn profile_sources_preserve_state_across_migration_and_rollout() {
    App::test((), |mut app| async move {
        install_singletons(&mut app, AuthStateProvider::new_for_test());
        app.update(|ctx| {
            let mut profiles = crate::ai::execution_profiles::ExecutionProfilesConfig::default();
            profiles
                .profile_mut(&ExecutionProfileId::default_profile())
                .unwrap()
                .name = "Settings default".to_string();
            AISettings::handle(ctx).update(ctx, |settings, ctx| {
                settings
                    .execution_profiles
                    .set_value(profiles, ctx)
                    .unwrap();
            });
        });

        let legacy_sync_id = SyncId::ClientId(ClientId::new());
        let legacy_default = CloudAIExecutionProfile::new(
            legacy_sync_id,
            CloudAIExecutionProfileModel::new(AIExecutionProfile {
                name: "Legacy default".to_string(),
                is_default_profile: true,
                ..Default::default()
            }),
            CloudObjectMetadata::mock(),
            CloudObjectPermissions::mock_personal(),
        );
        CloudModel::handle(&app).update(&mut app, |cloud_model, _ctx| {
            cloud_model.add_object(legacy_sync_id, legacy_default);
        });

        let settings_model = {
            let _guard = FeatureFlag::FileBackedExecutionProfiles.override_enabled(true);
            app.add_model(|ctx| {
                AIExecutionProfilesModel::new(&LaunchMode::new_for_unit_test(), ctx)
            })
        };
        settings_model.update(&mut app, |model, ctx| {
            model.migrate_settings_profiles(ctx);
        });
        settings_model.read(&app, |model, ctx| {
            assert_eq!(model.default_profile(ctx).data().name, "Settings default");
        });
        let created_profile_id = settings_model
            .update(&mut app, |model, ctx| model.create_profile(ctx))
            .unwrap();
        settings_model.update(&mut app, |model, ctx| {
            model.set_profile_name(&created_profile_id, "Edited", ctx);
        });
        app.read(|ctx| {
            assert_eq!(
                AISettings::as_ref(ctx)
                    .execution_profiles
                    .value()
                    .profile(&created_profile_id)
                    .map(|profile| profile.name.as_str()),
                Some("Edited")
            );
        });
        settings_model.update(&mut app, |model, ctx| {
            model.delete_profile(&created_profile_id, ctx);
        });

        let legacy_model = {
            let _guard = FeatureFlag::FileBackedExecutionProfiles.override_enabled(false);
            app.add_model(|ctx| {
                AIExecutionProfilesModel::new(&LaunchMode::new_for_unit_test(), ctx)
            })
        };
        legacy_model.read(&app, |model, ctx| {
            assert_eq!(model.default_profile(ctx).data().name, "Legacy default");
        });

        let restored_settings_model = {
            let _guard = FeatureFlag::FileBackedExecutionProfiles.override_enabled(true);
            app.add_model(|ctx| {
                AIExecutionProfilesModel::new(&LaunchMode::new_for_unit_test(), ctx)
            })
        };
        restored_settings_model.read(&app, |model, ctx| {
            assert_eq!(model.default_profile(ctx).data().name, "Settings default");
        });

        let cli_model = {
            let _guard = FeatureFlag::FileBackedExecutionProfiles.override_enabled(true);
            app.add_model(|ctx| {
                AIExecutionProfilesModel::new(
                    &LaunchMode::CommandLine {
                        command: warp_cli::CliCommand::Whoami,
                        global_options: warp_cli::GlobalOptions::default(),
                        debug: false,
                        is_sandboxed: true,
                        computer_use_override: None,
                    },
                    ctx,
                )
            })
        };
        cli_model.read(&app, |model, ctx| {
            assert_ne!(model.default_profile(ctx).data().name, "Settings default");
            assert!(model.default_profile(ctx).sync_id().is_none());
        });
    });
}

/// Regression test for the "log in to an existing user after onboarding"
/// bug. Objects restored from local storage can already exist in `CloudModel`
/// before `AIExecutionProfilesModel` observes per-object `ObjectCreated` events.
/// The model reconciles when it receives `CloudModelEvent::InitialLoadCompleted`.
/// Without the reconciliation handler for `InitialLoadCompleted`, the
/// existing user's default profile sits in `CloudModel` but
/// `AIExecutionProfilesModel` stays in `Unsynced`, so a subsequent
/// onboarding edit creates a duplicate cloud default profile instead of
/// editing the existing one. This test drives that sequence and asserts
/// the model adopts the cloud profile's sync id.
#[test]
fn reconciles_unsynced_default_profile_with_cloud_after_initial_load() {
    App::test((), |mut app| async move {
        install_singletons(&mut app, AuthStateProvider::new_for_test());
        let profile_model = app.add_singleton_model(|ctx| {
            AIExecutionProfilesModel::new(&LaunchMode::new_for_unit_test(), ctx)
        });

        // Baseline: CloudModel is empty, so the model starts Unsynced and
        // `sync_id` is `None`.
        profile_model.read(&app, |model, ctx| {
            assert!(
                model.default_profile(ctx).sync_id().is_none(),
                "default profile should be Unsynced at startup"
            );
        });

        // Simulate the user's existing default profile object arriving via
        // initial bulk load. We construct the existing profile with
        // `apply_code_diffs = AlwaysAllow` so we can verify the model is
        // reading that stored object after reconciliation.
        let cloud_uid = ServerId::from(42);
        let cloud_sync_id = SyncId::ServerId(cloud_uid);
        let cloud_profile = AIExecutionProfile {
            name: "Default".to_string(),
            is_default_profile: true,
            apply_code_diffs: ActionPermission::AlwaysAllow,
            ..Default::default()
        };
        let cloud_object = CloudAIExecutionProfile::new(
            cloud_sync_id,
            CloudAIExecutionProfileModel::new(cloud_profile),
            CloudObjectMetadata::mock(),
            CloudObjectPermissions::mock_personal(),
        );

        // Insert the object into CloudModel without per-object events and then
        // emit `InitialLoadCompleted` so the reconciliation handler fires.
        CloudModel::handle(&app).update(&mut app, move |cloud_model, ctx| {
            cloud_model.add_object(cloud_sync_id, cloud_object);
            ctx.emit(CloudModelEvent::InitialLoadCompleted);
        });

        // The model should now be Synced with the stored profile object's sync_id,
        // and `default_profile` should read values from the existing local
        // object (proving we're not backed by a fresh client-side default).
        profile_model.read(&app, |model, ctx| {
            let info = model.default_profile(ctx);
            assert_eq!(
                info.sync_id(),
                Some(cloud_sync_id),
                "model did not adopt the existing default profile object's sync_id"
            );
            assert_eq!(
                info.data().apply_code_diffs,
                ActionPermission::AlwaysAllow,
                "default profile should now surface the existing stored value"
            );
        });

        // Further edits should now target the existing profile object in
        // place, rather than falling through the `Unsynced` branch and
        // creating a duplicate.
        let default_profile_id = profile_model.read(&app, |model, _ctx| model.default_profile_id());
        profile_model.update(&mut app, |model, ctx| {
            model.set_apply_code_diffs(&default_profile_id, &ActionPermission::AlwaysAsk, ctx);
        });
        profile_model.read(&app, |model, ctx| {
            let info = model.default_profile(ctx);
            assert_eq!(
                info.sync_id(),
                Some(cloud_sync_id),
                "edit should target the same cloud sync_id, not create a duplicate"
            );
            assert_eq!(
                info.data().apply_code_diffs,
                ActionPermission::AlwaysAsk,
                "edit should be reflected on the existing profile object"
            );
        });
    })
}

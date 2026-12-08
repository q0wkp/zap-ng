use warpui::App;

use super::*;
use crate::LaunchMode;
use crate::ai::agent_providers::AgentProviderSecrets;
use crate::ai::mcp::TemplatableMCPServerManager;
use crate::auth::{AuthManager, AuthStateProvider};
use crate::cloud_object::model::persistence::CloudModel;
use crate::network::NetworkStatus;
use crate::server::cloud_objects::update_manager::UpdateManager;
use crate::server::sync_queue::SyncQueue;
use crate::test_util::settings::initialize_settings_for_tests;
use crate::workspaces::user_workspaces::UserWorkspaces;

// -- DisableReason::should_clear_preference tests --

#[test]
fn should_clear_preference_admin_disabled() {
    // AdminDisabled always clears, regardless of BYOK status.
    assert!(DisableReason::AdminDisabled.should_clear_preference(false));
    assert!(DisableReason::AdminDisabled.should_clear_preference(true));
}

#[test]
fn should_clear_preference_unavailable() {
    assert!(DisableReason::Unavailable.should_clear_preference(false));
    assert!(DisableReason::Unavailable.should_clear_preference(true));
}

#[test]
fn should_not_clear_preference_out_of_requests() {
    // Transient — never clears.
    assert!(!DisableReason::OutOfRequests.should_clear_preference(false));
    assert!(!DisableReason::OutOfRequests.should_clear_preference(true));
}

#[test]
fn should_not_clear_preference_provider_outage() {
    // Transient — never clears.
    assert!(!DisableReason::ProviderOutage.should_clear_preference(false));
    assert!(!DisableReason::ProviderOutage.should_clear_preference(true));
}

#[test]
fn should_clear_preference_requires_upgrade_without_byok() {
    // No BYOK key → server will reject → clear.
    assert!(DisableReason::RequiresUpgrade.should_clear_preference(false));
}

#[test]
fn should_not_clear_preference_requires_upgrade_with_byok() {
    // BYOK key present → server allows → keep.
    assert!(!DisableReason::RequiresUpgrade.should_clear_preference(true));
}

#[test]
fn llm_info_deserializes_without_base_model_name() {
    let raw = r#"{
            "display_name": "gpt-4o",
            "id": "gpt-4o",
            "usage_metadata": {
                "request_multiplier": 1,
                "credit_multiplier": null
            },
            "description": null,
            "disable_reason": null,
            "vision_supported": false,
            "spec": null,
            "provider": "Unknown"
        }"#;

    let info: LLMInfo = serde_json::from_str(raw).expect("should deserialize");
    assert_eq!(info.display_name, "gpt-4o");
    assert_eq!(info.base_model_name, "gpt-4o");
}

#[test]
fn llm_info_deserializes_host_configs_as_vec() {
    // Wire format from server: host_configs is a Vec
    let raw = r#"{
            "display_name": "gpt-4o",
            "id": "gpt-4o",
            "usage_metadata": { "request_multiplier": 1, "credit_multiplier": null },
            "provider": "OpenAI",
            "host_configs": [
                { "enabled": true, "model_routing_host": "DirectApi" },
                { "enabled": false, "model_routing_host": "AwsBedrock" }
            ]
        }"#;

    let info: LLMInfo = serde_json::from_str(raw).expect("should deserialize vec format");
    assert_eq!(info.display_name, "gpt-4o");
    assert_eq!(info.host_configs.len(), 2);
    assert!(
        info.host_configs
            .get(&LLMModelHost::DirectApi)
            .unwrap()
            .enabled
    );
    assert!(
        !info
            .host_configs
            .get(&LLMModelHost::AwsBedrock)
            .unwrap()
            .enabled
    );
}

#[test]
fn llm_info_round_trip_serializes_and_deserializes() {
    // Start with wire format (Vec)
    let wire_json = r#"{
            "display_name": "claude-3",
            "base_model_name": "claude-3",
            "id": "claude-3",
            "usage_metadata": { "request_multiplier": 2, "credit_multiplier": 1.5 },
            "description": "A powerful model",
            "vision_supported": true,
            "provider": "Anthropic",
            "host_configs": [
                { "enabled": true, "model_routing_host": "DirectApi" }
            ]
        }"#;

    // Deserialize from wire format
    let info: LLMInfo = serde_json::from_str(wire_json).expect("should deserialize");

    // Serialize (produces HashMap format)
    let serialized = serde_json::to_string(&info).expect("should serialize");

    // Deserialize again (from HashMap format)
    let round_tripped: LLMInfo =
        serde_json::from_str(&serialized).expect("should deserialize after round trip");

    assert_eq!(info, round_tripped);
}

// -- Missing-default fallback test --

fn test_llm(id: &str) -> LLMInfo {
    LLMInfo {
        display_name: id.to_string(),
        base_model_name: id.to_string(),
        id: id.into(),
        reasoning_level: None,
        usage_metadata: LLMUsageMetadata {
            request_multiplier: 1,
            credit_multiplier: None,
        },
        description: None,
        disable_reason: None,
        vision_supported: false,
        spec: None,
        provider: LLMProvider::Unknown,
        host_configs: HashMap::new(),
        discount_percentage: None,
        context_window: LLMContextWindow::default(),
    }
}

#[test]
fn auto_models_show_the_agent_glyph_instead_of_a_host_logo() {
    // The server reports host availability for auto models from host-level org
    // settings, without checking whether the auto variant's routing table can
    // actually reach that host. Badging the row with a host logo would promise a
    // destination the classifier may never pick, so auto models stay generic.
    let llm = test_llm("auto-open");

    assert_eq!(
        model_leading_icon(
            &llm,
            ModelIconFlags {
                is_auto: true,
                is_using_bedrock: true,
            }
        ),
        Icon::Oz
    );
}

#[test]
fn non_auto_models_keep_their_host_logo() {
    let llm = test_llm("claude-test");

    assert_eq!(
        model_leading_icon(
            &llm,
            ModelIconFlags {
                is_using_bedrock: true,
                ..Default::default()
            }
        ),
        Icon::Aws
    );
}

#[test]
fn models_without_a_host_fall_back_to_the_provider_icon() {
    let mut llm = test_llm("gpt-test");
    llm.provider = LLMProvider::OpenAI;
    assert_eq!(
        model_leading_icon(&llm, ModelIconFlags::default()),
        Icon::OpenAILogo
    );

    // Providers with no logo of their own land on the agent glyph.
    llm.provider = LLMProvider::Unknown;
    assert_eq!(
        model_leading_icon(&llm, ModelIconFlags::default()),
        Icon::Oz
    );
}

#[test]
fn deserialized_available_llms_with_missing_default_does_not_panic() {
    // `AvailableLLMs::new()` guarantees `default_id` is one of `choices`, but
    // deserialization (e.g. a stale persisted cache or a server payload)
    // bypasses `new()`. Build such a struct, round-trip it through serde, and
    // confirm `default_llm_info()` falls back to the first choice instead of
    // panicking (Sentry: "Default LLM ID must be present in choices").
    let original = AvailableLLMs {
        default_id: "missing-default".into(),
        choices: vec![test_llm("gpt-x"), test_llm("gpt-y")],
        preferred_codex_model_id: None,
    };
    let json = serde_json::to_string(&original).expect("should serialize");
    let deserialized: AvailableLLMs = serde_json::from_str(&json).expect("should deserialize");

    assert_eq!(deserialized.default_id.as_str(), "missing-default");
    assert_eq!(deserialized.default_llm_info().id.as_str(), "gpt-x");
}

#[test]
fn reconcile_preserves_custom_endpoint_models_not_configured_locally() {
    // Regression test for QUALITY-866: a profile whose model was set to a custom
    // endpoint on device A should NOT be reset when device B syncs that profile
    // but does not have the corresponding custom endpoint configured.
    //
    // Before the fix, `reconcile_disabled_model_preferences` would clear any model
    // ID that couldn't be resolved locally, causing the profile to revert to Auto
    // and syncing that change back to cloud — erasing the user's setting on device A.
    //
    // The `context_window_limit` clear is a separately-guarded branch in
    // `reconcile_disabled_model_preferences` (gated on
    // `preferred_base_model_is_recognized`), so this test also sets a limit and
    // asserts it is preserved for the unrecognized custom endpoint ID.
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        app.add_singleton_model(AgentProviderSecrets::new);
        app.add_singleton_model(|_| NetworkStatus::new());
        app.add_singleton_model(|_| AuthStateProvider::new_for_test());
        app.add_singleton_model(AuthManager::new_for_test);
        app.add_singleton_model(UserWorkspaces::default_mock);
        app.add_singleton_model(CloudModel::mock);
        app.add_singleton_model(SyncQueue::mock);
        app.add_singleton_model(UpdateManager::mock);
        app.add_singleton_model(|_| TemplatableMCPServerManager::default());

        let profiles_model = app.add_singleton_model(|ctx| {
            AIExecutionProfilesModel::new(&LaunchMode::new_for_unit_test(), ctx)
        });
        let llm_preferences = app.add_singleton_model(LLMPreferences::new);

        // Simulate a model ID from a custom endpoint on another device.
        // This device (device B) does NOT have the endpoint configured locally.
        let remote_custom_model_id = LLMId::from("a1b2c3d4-5e6f-7890-abcd-ef1234567890");
        // Intentionally skip adding the endpoint to ApiKeyManager.

        let default_profile_id =
            profiles_model.read(&app, |profiles, _| profiles.default_profile_id());
        // Also set a context window limit so the separately-guarded
        // `context_window_limit` clear branch in `reconcile_disabled_model_preferences`
        // is exercised: it must NOT clear the limit for an unrecognized model ID.
        let preserved_context_window_limit: u32 = 200_000;
        profiles_model.update(&mut app, |profiles, ctx| {
            profiles.set_base_model(
                &default_profile_id,
                Some(remote_custom_model_id.clone()),
                ctx,
            );
            profiles.set_coding_model(
                &default_profile_id,
                Some(remote_custom_model_id.clone()),
                ctx,
            );
            profiles.set_cli_agent_model(
                &default_profile_id,
                Some(remote_custom_model_id.clone()),
                ctx,
            );
            profiles.set_context_window_limit(
                &default_profile_id,
                Some(preserved_context_window_limit),
                ctx,
            );
        });

        // Trigger a model list refresh (as happens on login, network reconnect, etc.).
        llm_preferences.update(&mut app, |preferences, ctx| {
            preferences.update_feature_model_choices(Ok(ModelsByFeature::default()), ctx);
        });

        // The model IDs should be PRESERVED even though no matching custom endpoint
        // is configured on this device.
        profiles_model.read(&app, |profiles, ctx| {
            let profile = profiles.default_profile(ctx);
            assert_eq!(
                profile.data().base_model.as_ref(),
                Some(&remote_custom_model_id),
                "base_model must be preserved for unknown custom endpoint IDs (cross-device sync)"
            );
            assert_eq!(
                profile.data().coding_model.as_ref(),
                Some(&remote_custom_model_id),
                "coding_model must be preserved for unknown custom endpoint IDs (cross-device sync)"
            );
            assert_eq!(
                profile.data().cli_agent_model.as_ref(),
                Some(&remote_custom_model_id),
                "cli_agent_model must be preserved for unknown custom endpoint IDs (cross-device sync)"
            );
            assert_eq!(
                profile.data().context_window_limit,
                Some(preserved_context_window_limit),
                "context_window_limit must be preserved for unknown custom endpoint IDs (cross-device sync)"
            );
        });
    });
}

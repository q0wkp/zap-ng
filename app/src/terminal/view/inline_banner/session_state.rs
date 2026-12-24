// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

use settings::Setting;
use warpui::{Entity, ModelContext, SingletonEntity};

use crate::settings::{AISettings, AISettingsChangedEvent};

/// Tracks whether the BYO LLM auth banner (e.g., AWS Bedrock login) has been dismissed.
///
/// This singleton consolidates both permanent dismissal ("don't show again'") and
/// session-only dismissal (from clicking "X"). On construction, it initializes from
/// the persisted setting and subscribes to setting changes.
///
/// Use `is_dismissed()` to check if the banner should be hidden.
pub struct ByoLlmAuthBannerSessionState {
    dismissed: bool,
}

impl ByoLlmAuthBannerSessionState {
    pub fn new(ctx: &mut ModelContext<Self>) -> Self {
        // Initialize from the persisted permanent dismissal setting
        let dismissed = *AISettings::as_ref(ctx)
            .aws_bedrock_login_banner_dismissed
            .value();

        // Subscribe to changes in the permanent dismissal setting
        ctx.subscribe_to_model(&AISettings::handle(ctx), |state, _, event, ctx| {
            if let AISettingsChangedEvent::AwsBedrockLoginBannerDismissed { .. } = event {
                // Turned off, the banner goes everywhere; turned on again, it also shows where
                // it was closed for this session.
                let permanently_dismissed = *AISettings::as_ref(ctx)
                    .aws_bedrock_login_banner_dismissed
                    .value();
                if permanently_dismissed != state.dismissed {
                    state.dismissed = permanently_dismissed;
                    ctx.notify();
                }
            }
        });

        Self { dismissed }
    }

    /// Returns whether the banner has been dismissed (either permanently or for this session).
    pub fn is_dismissed(&self) -> bool {
        self.dismissed
    }

    /// Marks the banner as dismissed for this session.
    pub fn dismiss(&mut self, ctx: &mut ModelContext<Self>) {
        if !self.dismissed {
            self.dismissed = true;
            ctx.notify();
        }
    }
}

impl Entity for ByoLlmAuthBannerSessionState {
    type Event = ();
}

impl SingletonEntity for ByoLlmAuthBannerSessionState {}

#[cfg(test)]
#[path = "session_state_tests.rs"]
mod tests;

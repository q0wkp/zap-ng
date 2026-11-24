// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: removed the Windows launch experiment and the Windows check of the tmux SSH experiment; renamed the Warp and Zap names to ZapNG.

//! This module is responsible for applying
//! server-side experiment state to the client.
//!
//! After adding support for your experiment on the server,
//! you need to define what effect the experiment will
//! have on the client (i.e. see [`ServerExperiment::on_added_to`]).
//!
//! Then, you can use the global [`ServerExperiments`] model
//! to update and query the latest experiment state.
//!
//! See [here](https://www.notion.so/warpdev/Server-side-experiments-dynamic-feature-enablement-c0fb9aed695d4178a19b8830e3269094)
//! for a full guide on the server-side experiment framework.

use zap_ng_ui::AppContext;
#[cfg(test)]
use zap_ng_ui::SingletonEntity;

use crate::features::FeatureFlag;

mod convert;
mod model;

pub use model::ServerExperiments;

/// The known server-side experiments.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum ServerExperiment {
    DisableAgentModeExperiment,
    EnvVarsEarlyAccessExperiment,
    AgentModeAnalyticsExperiment,
    TmuxSshZapNGificationControl,
    TmuxSshZapNGificationExperiment,
    SuggestedCodeDiffsControl,
    SuggestedCodeDiffsExperiment,
    PromptSuggestionsViaMaaControl,
    PromptSuggestionsViaMaaExperiment,
    PromptSuggestionsViaMaaOutOfBandExperiment,
    OzMultiHarnessControl,
    OzMultiHarnessExperiment,
    /// A test-only experiment.
    /// Does not correspond to a real server-side experiment.
    #[cfg(test)]
    TestExperiment,
}

impl ServerExperiment {
    /// When the client is added to an experiment.
    ///
    // TODO: currently, it isn't possible to interact with other
    // application singletons in this function because [`ServerExperiments`]
    // is initialized before most other singletons during app init. We should either:
    // a) remove the `ctx` from this function to prevent reading / updating
    //    other application entities here, which forces those other entities
    //    to subscribe to [`ServerExperiments`] updates instead, or
    // b) continue initializing [`ServerExperiments`] as one of the first
    //    singletons but apply the cached state after initializing all other singletons.
    //    That way, this method would not be called until after all other singletons
    //    have been initialized and can thus be referenced.
    fn on_added_to(&self, _ctx: &mut AppContext) {
        match self {
            Self::DisableAgentModeExperiment => {
                FeatureFlag::AgentMode.set_enabled(false);
            }
            Self::EnvVarsEarlyAccessExperiment => {
                // EnvVars is now always enabled; no-op.
            }
            Self::AgentModeAnalyticsExperiment => {
                FeatureFlag::AgentModeAnalytics.set_enabled(true);
                FeatureFlag::AIRules.set_enabled(true);
                FeatureFlag::SuggestedRules.set_enabled(true);
            }
            Self::TmuxSshZapNGificationControl => FeatureFlag::SSHTmuxWrapper.set_enabled(false),
            Self::TmuxSshZapNGificationExperiment => FeatureFlag::SSHTmuxWrapper.set_enabled(true),
            Self::SuggestedCodeDiffsExperiment => {}
            Self::SuggestedCodeDiffsControl => {}
            Self::PromptSuggestionsViaMaaControl => {
                FeatureFlag::PromptSuggestionsViaMAA.set_enabled(false);
            }
            Self::PromptSuggestionsViaMaaOutOfBandExperiment => {
                FeatureFlag::PromptSuggestionsViaMAA.set_enabled(true);
            }
            // The normal experiment arm is no longer used.
            Self::PromptSuggestionsViaMaaExperiment => {}
            Self::OzMultiHarnessControl => {
                FeatureFlag::AgentHarness.set_enabled(false);
            }
            Self::OzMultiHarnessExperiment => {
                FeatureFlag::AgentHarness.set_enabled(true);
            }
            #[cfg(test)]
            Self::TestExperiment => {
                model::TestModel::handle(_ctx).update(_ctx, |model, _| {
                    model.0 += 1;
                });
            }
        }
    }
}

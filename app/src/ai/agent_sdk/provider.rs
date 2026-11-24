// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

//! Provider command for linking third-party services.
use comfy_table::Cell;
use serde::Serialize;
use zap_ng_cli::provider::{ProviderCommand, ProviderType};
use zap_ng_cli::GlobalOptions;
use zap_ng_ui::platform::TerminationMode;
use zap_ng_ui::{AppContext, ModelContext, SingletonEntity};

use crate::ai::agent_sdk::output::{self, TableFormat};
use crate::workspaces::user_workspaces::UserWorkspaces;

/// Handle provider-related CLI commands.
pub fn run(
    ctx: &mut AppContext,
    global_options: GlobalOptions,
    command: ProviderCommand,
) -> anyhow::Result<()> {
    let runner = ctx.add_singleton_model(|_ctx| ProviderCommandRunner);
    match command {
        ProviderCommand::Setup(args) => runner.update(ctx, |runner, ctx| {
            runner.setup(args.provider_type, args.team, args.personal, ctx)
        }),
        ProviderCommand::List => runner.update(ctx, |runner, ctx| runner.list(global_options, ctx)),
    }
}

/// Singleton model for running provider CLI commands.
struct ProviderCommandRunner;

impl ProviderCommandRunner {
    // This shouldn't need to be done, it's usually done as part of create
    fn setup(
        &self,
        provider_type: ProviderType,
        team: bool,
        personal: bool,
        ctx: &mut ModelContext<Self>,
    ) -> anyhow::Result<()> {
        let mut use_team_auth = team;
        if !team && !personal {
            if provider_type.allowed_in_team_context()
                && provider_type.allowed_in_personal_context()
            {
                return Err(anyhow::anyhow!(
                    "Provider '{}' must be setup for either a team or personal account",
                    provider_type.slug()
                ));
            }
            use_team_auth = provider_type.allowed_in_team_context();
        } else if personal {
            use_team_auth = false;
        }

        let slug = provider_type.slug();
        if use_team_auth && UserWorkspaces::as_ref(ctx).current_team_uid().is_none() {
            return Err(anyhow::anyhow!("User is not on a team"));
        }

        println!("Provider OAuth setup for {slug} is disabled in ZapNG.");

        ctx.terminate_app(TerminationMode::ForceTerminate, None);

        Ok(())
    }

    fn list(
        &self,
        global_options: GlobalOptions,
        ctx: &mut ModelContext<Self>,
    ) -> anyhow::Result<()> {
        let providers = vec![ProviderType::Linear, ProviderType::Slack];

        let provider_infos: Vec<_> = providers
            .into_iter()
            .map(|provider| {
                let name = provider.name();
                let slug = provider.slug();
                let mut allowed_for = Vec::new();

                if provider.allowed_in_personal_context() {
                    allowed_for.push("personal");
                }
                if provider.allowed_in_team_context() {
                    allowed_for.push("team");
                }

                let allowed_str = allowed_for.join(", ");
                let status = "❌ Not Connected".to_string(); // TODO(bens): get this from gql

                ProviderInfo {
                    name,
                    slug,
                    allowed_for: allowed_str,
                    status,
                }
            })
            .collect();

        output::print_list(provider_infos, global_options.output_format);

        ctx.terminate_app(TerminationMode::ForceTerminate, None);

        Ok(())
    }
}

impl zap_ng_ui::Entity for ProviderCommandRunner {
    type Event = ();
}
impl SingletonEntity for ProviderCommandRunner {}

/// Provider information that's shown in the `list` command.
#[derive(Serialize)]
struct ProviderInfo {
    name: String,
    slug: String,
    allowed_for: String,
    status: String,
}

impl TableFormat for ProviderInfo {
    fn header() -> Vec<Cell> {
        vec![
            Cell::new("NAME"),
            Cell::new("SLUG"),
            Cell::new("ALLOWED FOR"),
            Cell::new("STATUS"),
        ]
    }

    fn row(&self) -> Vec<Cell> {
        vec![
            Cell::new(&self.name),
            Cell::new(&self.slug),
            Cell::new(&self.allowed_for),
            Cell::new(&self.status),
        ]
    }
}

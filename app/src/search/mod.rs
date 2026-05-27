pub mod action;
pub mod ai_context_menu;
mod ai_queries;
pub(crate) mod async_snapshot_data_source;
pub mod binding_source;
pub mod command_palette;
pub mod command_search;
mod env_var_collections;
pub mod external_secrets;
pub mod files;
mod filter_chip_renderer;
pub mod notebook_embedding;
mod notebooks;
mod palette_styles;
mod search_bar;
pub mod search_results_menu;
pub mod slash_command_menu;
pub mod welcome_palette;
mod workflows;

// Re-export core search types.
pub use data_source::QueryFilter;
use filter_chip_renderer::FilterChipRenderer;
pub use item::SearchItem;
pub use mixer::SyncDataSource;
pub use result_renderer::ItemHighlightState;
pub use warp_search_core::*;
pub use workflows::fuzzy_match::FuzzyMatchWorkflowResult;

/// The texts of a [`QueryFilter`] the user sees, in the user's language. The filter itself lives in
/// `warp_search_core`, which cannot reach the app's messages, so its own `placeholder_text` and
/// `display_name` stay English; the app shows these instead.
pub trait QueryFilterText {
    fn localized_placeholder_text(&self) -> String;
    fn localized_display_name(&self) -> String;
}

impl QueryFilterText for QueryFilter {
    fn localized_placeholder_text(&self) -> String {
        match self {
            QueryFilter::History => crate::t!("search-filter-placeholder-history"),
            QueryFilter::Workflows => crate::t!("search-filter-placeholder-workflows"),
            QueryFilter::AgentModeWorkflows => {
                crate::t!("search-filter-placeholder-agent-mode-workflows")
            }
            QueryFilter::Notebooks => crate::t!("search-filter-placeholder-notebooks"),
            QueryFilter::Plans => crate::t!("search-filter-placeholder-plans"),
            QueryFilter::NaturalLanguage => crate::t!("search-filter-placeholder-natural-language"),
            QueryFilter::Actions => crate::t!("search-filter-placeholder-actions"),
            QueryFilter::Sessions => crate::t!("search-filter-placeholder-sessions"),
            QueryFilter::Tabs => crate::t!("search-filter-placeholder-tabs"),
            QueryFilter::Conversations => crate::t!("search-filter-placeholder-conversations"),
            QueryFilter::LaunchConfigurations => {
                crate::t!("search-filter-placeholder-launch-configurations")
            }
            QueryFilter::Drive => crate::t!("search-filter-placeholder-drive"),
            QueryFilter::EnvironmentVariables => {
                crate::t!("search-filter-placeholder-environment-variables")
            }
            QueryFilter::PromptHistory => crate::t!("search-filter-placeholder-prompt-history"),
            QueryFilter::Files => crate::t!("search-filter-placeholder-files"),
            QueryFilter::Commands => crate::t!("search-filter-placeholder-commands"),
            QueryFilter::Blocks => crate::t!("search-filter-placeholder-blocks"),
            QueryFilter::Code => crate::t!("search-filter-placeholder-code"),
            QueryFilter::Rules => crate::t!("search-filter-placeholder-rules"),
            QueryFilter::Repos => crate::t!("search-filter-placeholder-repos"),
            QueryFilter::SshServers => crate::t!("search-filter-placeholder-ssh-servers"),
            QueryFilter::DiffSets => crate::t!("search-filter-placeholder-diff-sets"),
            QueryFilter::StaticSlashCommands => {
                crate::t!("search-filter-placeholder-static-slash-commands")
            }
            QueryFilter::Skills => crate::t!("search-filter-placeholder-skills"),
            QueryFilter::BaseModels => crate::t!("search-filter-placeholder-base-models"),
            QueryFilter::FullTerminalUseModels => {
                crate::t!("search-filter-placeholder-full-terminal-use-models")
            }
            QueryFilter::CurrentDirectoryConversations => {
                crate::t!("search-filter-placeholder-current-directory-conversations")
            }
        }
    }

    fn localized_display_name(&self) -> String {
        match self {
            QueryFilter::History => crate::t!("search-filter-display-history"),
            QueryFilter::Workflows => crate::t!("search-filter-display-workflows"),
            QueryFilter::AgentModeWorkflows => {
                crate::t!("search-filter-display-agent-mode-workflows")
            }
            QueryFilter::Notebooks => crate::t!("search-filter-display-notebooks"),
            QueryFilter::Plans => crate::t!("search-filter-display-plans"),
            QueryFilter::NaturalLanguage => crate::t!("search-filter-display-natural-language"),
            QueryFilter::Actions => crate::t!("search-filter-display-actions"),
            QueryFilter::Sessions => crate::t!("search-filter-display-sessions"),
            QueryFilter::Tabs => crate::t!("search-filter-display-tabs"),
            QueryFilter::Conversations => crate::t!("search-filter-display-conversations"),
            QueryFilter::LaunchConfigurations => {
                crate::t!("search-filter-display-launch-configurations")
            }
            QueryFilter::Drive => crate::t!("search-filter-display-drive"),
            QueryFilter::EnvironmentVariables => {
                crate::t!("search-filter-display-environment-variables")
            }
            QueryFilter::PromptHistory => crate::t!("search-filter-display-prompt-history"),
            QueryFilter::Files => crate::t!("search-filter-display-files"),
            QueryFilter::Commands => crate::t!("search-filter-display-commands"),
            QueryFilter::Blocks => crate::t!("search-filter-display-blocks"),
            QueryFilter::Code => crate::t!("search-filter-display-code"),
            QueryFilter::Rules => crate::t!("search-filter-display-rules"),
            QueryFilter::Repos => crate::t!("search-filter-display-repos"),
            QueryFilter::SshServers => crate::t!("search-filter-display-ssh-servers"),
            QueryFilter::DiffSets => crate::t!("search-filter-display-diff-sets"),
            QueryFilter::StaticSlashCommands => {
                crate::t!("search-filter-display-static-slash-commands")
            }
            QueryFilter::Skills => crate::t!("search-filter-display-skills"),
            QueryFilter::BaseModels => crate::t!("search-filter-display-base-models"),
            QueryFilter::FullTerminalUseModels => {
                crate::t!("search-filter-display-full-terminal-use-models")
            }
            QueryFilter::CurrentDirectoryConversations => {
                crate::t!("search-filter-display-current-directory-conversations")
            }
        }
    }
}

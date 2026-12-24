// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The steps of a walk through the interface in Simplified Chinese, taking a picture of each
//! screen a user meets: the terminal and its menus, the find bar and the history search, the
//! tab and new-session menus, the command palette in each of its modes, the theme chooser,
//! the panels at the sides, the dialogs, a toast, the left panel's views, the tabs and panes
//! that hold the agent, workflows, prompts, notebooks, environment variables and rules, and
//! every page of the settings with a search that finds something and one that does not.
//!
//! Every surface is opened by the action the app dispatches for it, and closed again before
//! the next one is opened. Nothing here signs in, connects anywhere or writes outside the
//! test's own directory: the one setting toggled for its toast is toggled back, and what
//! the new workflow, notebook and the rest would create is never saved.
//!
//! The pictures are named `zh-<NN>-<surface>.png`, numbered in the order of the walk.

use std::time::Duration;

use pathfinder_geometry::vector::vec2f;
use warpui::event::Event;
use warpui::integration::TestStep;

use crate::integration_testing::terminal::{
    execute_echo_str, wait_until_bootstrapped_single_pane_for_tab,
};
use crate::integration_testing::view_getters::{single_terminal_view_for_tab, workspace_view};
use crate::palette::PaletteMode;
use crate::prompt::editor_modal::OpenSource as PromptEditorOpenSource;
use crate::server::telemetry::{AgentModeEntrypoint, PaletteSource};
use crate::settings_view::SettingsSection;
use crate::terminal::view::TerminalAction;
use crate::workspace::{
    CommandSearchOptions, NewSessionMenuAnchor, TabContextMenuAnchor, WorkspaceAction,
};

/// How long a view is given to draw a change before its picture is taken.
const SETTLE: Duration = Duration::from_millis(350);
/// How long a new tab, pane or page is given to build and draw.
const SETTLE_LONG: Duration = Duration::from_secs(1);
/// How far each "-2" and "-3" picture of a settings page is scrolled below the one before.
const PAGE_SCROLL: f32 = 600.;

/// The settings pages, in the order of the sidebar, with the name each picture takes. The
/// MCP servers page is reached through the Agents subpage that shows it.
const SETTINGS_PAGES: [(SettingsSection, &str); 21] = [
    (SettingsSection::WarpAgent, "agent"),
    (SettingsSection::AgentProfiles, "agent-profiles"),
    (
        SettingsSection::AgentCommandPermissions,
        "agent-command-permissions",
    ),
    (SettingsSection::AgentProviders, "agent-providers"),
    (SettingsSection::AgentMCPServers, "agent-mcp-servers"),
    (SettingsSection::Knowledge, "knowledge"),
    (SettingsSection::ThirdPartyCLIAgents, "cli-agents"),
    (SettingsSection::Appearance, "appearance"),
    (SettingsSection::Features, "features"),
    (SettingsSection::Keybindings, "keybindings"),
    (SettingsSection::Scripting, "scripting"),
    (SettingsSection::WarpDrive, "drive"),
    (SettingsSection::Warpify, "warpify"),
    (SettingsSection::EditorAndCodeReview, "editor-code-review"),
    (SettingsSection::Network, "network"),
    (SettingsSection::CloudSync, "cloud-sync"),
    (SettingsSection::Plugins, "plugins"),
    (SettingsSection::Components, "components"),
    (
        SettingsSection::ConfirmationsAndTips,
        "confirmations-and-tips",
    ),
    (SettingsSection::SshProfiles, "ssh-profiles"),
    (SettingsSection::About, "about"),
];

/// The steps of the walk, with the number of the next picture.
struct Tour {
    steps: Vec<TestStep>,
    next_picture: usize,
}

impl Tour {
    fn new() -> Self {
        Self {
            steps: Vec::new(),
            next_picture: 1,
        }
    }

    fn step(&mut self, step: TestStep) -> &mut Self {
        self.steps.push(step);
        self
    }

    /// Takes the picture `zh-<NN>-<surface>.png` of the window as it is.
    fn shot(&mut self, surface: &str) -> &mut Self {
        let file = format!("zh-{:02}-{surface}.png", self.next_picture);
        self.next_picture += 1;
        self.step(TestStep::new(&format!("Screenshot {file}")).with_take_screenshot(file))
    }

    /// Dispatches `action` to the workspace and waits `settle` for it to draw.
    fn workspace_after(
        &mut self,
        name: &str,
        action: WorkspaceAction,
        settle: Duration,
    ) -> &mut Self {
        self.step(
            TestStep::new(name)
                .with_action(move |app, window_id, _| {
                    let workspace = workspace_view(app, window_id);
                    app.dispatch_typed_action(window_id, &[workspace.id()], &action);
                })
                .set_post_step_pause(settle),
        )
    }

    fn workspace(&mut self, name: &str, action: WorkspaceAction) -> &mut Self {
        self.workspace_after(name, action, SETTLE)
    }

    /// Dispatches `action` to the terminal of the first tab.
    fn terminal(&mut self, name: &str, action: TerminalAction) -> &mut Self {
        self.step(
            TestStep::new(name)
                .with_action(move |app, window_id, _| {
                    let terminal = single_terminal_view_for_tab(app, window_id, 0);
                    app.dispatch_typed_action(window_id, &[terminal.id()], &action);
                })
                .set_post_step_pause(SETTLE),
        )
    }

    fn press(&mut self, keys: &[&str]) -> &mut Self {
        self.step(
            TestStep::new(&format!("Press {}", keys.join(" ")))
                .with_keystrokes(keys)
                .set_post_step_pause(SETTLE),
        )
    }

    /// Types `text` into the field that has the focus.
    fn type_text(&mut self, text: &str) -> &mut Self {
        self.step(
            TestStep::new(&format!("Type '{text}'"))
                .with_input_string(text, None)
                .set_post_step_pause(SETTLE),
        )
    }

    /// Turns the wheel by `delta` pixels over the middle of the window's right part, where
    /// a settings page has its content: a negative `delta` scrolls down.
    fn wheel(&mut self, delta: f32) -> &mut Self {
        self.step(
            TestStep::new(&format!("Turn the wheel by {delta}"))
                .with_event_fn(move |app, window_id| {
                    let size = app
                        .window_bounds(&window_id)
                        .map(|bounds| bounds.size())
                        .unwrap_or_else(|| vec2f(1280., 800.));
                    Event::ScrollWheel {
                        position: vec2f(size.x() * 0.65, size.y() * 0.55),
                        delta: vec2f(0., delta),
                        precise: true,
                        modifiers: Default::default(),
                    }
                })
                .set_post_step_pause(SETTLE),
        )
    }

    /// Opens a fresh terminal tab, has `action` add its pane or view there, takes the
    /// picture `surface` and closes the tab again with all it holds, unsaved.
    fn in_new_tab(&mut self, name: &str, action: WorkspaceAction, surface: &str) -> &mut Self {
        self.workspace_after("Open a tab", WorkspaceAction::AddDefaultTab, SETTLE_LONG)
            .workspace_after(name, action, SETTLE_LONG)
            .shot(surface)
            .workspace("Close the tab", WorkspaceAction::CloseActiveTab)
    }
}

fn palette(mode: PaletteMode, query: Option<&str>) -> WorkspaceAction {
    WorkspaceAction::OpenPalette {
        mode,
        source: PaletteSource::IntegrationTest,
        query: query.map(str::to_string),
    }
}

fn settings_search(query: &str) -> WorkspaceAction {
    WorkspaceAction::ShowSettingsPageWithSearch {
        search_query: query.to_string(),
        section: None,
    }
}

/// The terminal of the first tab: the empty input, a finished block, the menus of the block,
/// the prompt and the input, the find bar with a query, and the history search.
fn terminal_steps(tour: &mut Tour) {
    tour.step(wait_until_bootstrapped_single_pane_for_tab(0))
        .shot("terminal")
        .step(execute_echo_str(0, "zh-tour").set_post_step_pause(SETTLE))
        .shot("terminal-block")
        .terminal("Select the last block", TerminalAction::SelectPriorBlock)
        .terminal(
            "Open the block's menu",
            TerminalAction::OpenBlockListContextMenu,
        )
        .shot("block-menu")
        .terminal("Close the menu", TerminalAction::CloseContextMenu)
        .terminal(
            "Open the prompt's menu",
            TerminalAction::PromptContextMenu {
                position_offset_from_prompt: vec2f(12., 8.),
            },
        )
        .shot("prompt-menu")
        .terminal("Close the menu", TerminalAction::CloseContextMenu)
        .terminal(
            "Open the input's menu",
            TerminalAction::OpenInputContextMenu {
                position: vec2f(8.5, 8.5),
            },
        )
        .shot("input-menu")
        .terminal("Close the menu", TerminalAction::CloseContextMenu)
        .press(&["escape"])
        .terminal("Show the find bar", TerminalAction::ShowFindBar)
        .shot("find-bar")
        .type_text("zh-tour")
        .shot("find-bar-query")
        .press(&["escape"])
        .terminal(
            "Focus the input",
            TerminalAction::FocusInputAndClearSelection,
        )
        .workspace(
            "Open the history search",
            WorkspaceAction::ShowCommandSearch(CommandSearchOptions::default()),
        )
        .shot("command-search")
        .press(&["escape"]);
}

/// The menus of the tab bar and the window: a tab's menu, the new-session menu, the tab
/// configs menu, the user menu and the header toolbar's menu.
fn menu_steps(tour: &mut Tour) {
    tour.workspace(
        "Open the first tab's menu",
        WorkspaceAction::ToggleTabRightClickMenu {
            tab_index: 0,
            anchor: TabContextMenuAnchor::Pointer(vec2f(120., 20.)),
        },
    )
    .shot("tab-menu")
    .workspace(
        "Close it",
        WorkspaceAction::ToggleTabRightClickMenu {
            tab_index: 0,
            anchor: TabContextMenuAnchor::Pointer(vec2f(120., 20.)),
        },
    )
    .workspace(
        "Open the new-session menu",
        WorkspaceAction::ToggleNewSessionMenu {
            anchor: NewSessionMenuAnchor::AddTabButton(vec2f(320., 36.)),
        },
    )
    .shot("new-session-menu")
    .workspace(
        "Close it",
        WorkspaceAction::ToggleNewSessionMenu {
            anchor: NewSessionMenuAnchor::AddTabButton(vec2f(320., 36.)),
        },
    )
    .workspace(
        "Open the tab configs menu",
        WorkspaceAction::ToggleTabConfigsMenu,
    )
    .shot("tab-configs-menu")
    .workspace("Close it", WorkspaceAction::ToggleTabConfigsMenu)
    .workspace("Open the user menu", WorkspaceAction::ToggleUserMenu)
    .shot("user-menu")
    .workspace("Close it", WorkspaceAction::ToggleUserMenu)
    .workspace(
        "Open the header toolbar's menu",
        WorkspaceAction::ShowHeaderToolbarContextMenu {
            position: vec2f(640., 20.),
        },
    )
    .shot("header-toolbar-menu")
    .press(&["escape"]);
}

/// The command palette: empty, with a Chinese query, and in each of its other modes.
fn palette_steps(tour: &mut Tour) {
    let modes = [
        (PaletteMode::Command, None, "palette-commands"),
        (PaletteMode::Command, Some("设置"), "palette-commands-query"),
        (
            PaletteMode::Command,
            Some("无此命令qzx"),
            "palette-commands-no-match",
        ),
        (PaletteMode::Navigation, None, "palette-navigation"),
        (PaletteMode::Files, None, "palette-files"),
        (PaletteMode::LaunchConfig, None, "palette-launch-configs"),
        (PaletteMode::WarpDrive, None, "palette-drive"),
        (PaletteMode::Conversations, None, "palette-conversations"),
    ];
    for (mode, query, surface) in modes {
        tour.workspace(
            &format!("Open the palette for {surface}"),
            palette(mode, query),
        )
        .shot(surface)
        .press(&["escape"]);
    }
}

/// What opens over or beside the terminal: the theme chooser, the resource center and its
/// keyboard shortcuts, the code review panel, the AI assistant panel, the notification
/// mailbox, the vertical tabs and their settings, a toast, and the dialogs.
fn overlay_steps(tour: &mut Tour) {
    tour.workspace(
        "Open the theme chooser",
        WorkspaceAction::ShowThemeChooserForActiveTheme,
    )
    .shot("theme-chooser")
    .press(&["escape"])
    .workspace(
        "Open the resource center",
        WorkspaceAction::ToggleResourceCenter,
    )
    .shot("resource-center")
    .workspace("Close it", WorkspaceAction::ToggleResourceCenter)
    .workspace(
        "Open the keyboard shortcuts",
        WorkspaceAction::ToggleKeybindingsPage,
    )
    .shot("keyboard-shortcuts")
    .workspace("Close them", WorkspaceAction::ToggleKeybindingsPage)
    .workspace_after(
        "Open the code review panel",
        WorkspaceAction::ToggleRightPanel,
        SETTLE_LONG,
    )
    .shot("code-review-panel")
    .workspace("Close it", WorkspaceAction::ToggleRightPanel)
    .workspace("Open the AI assistant", WorkspaceAction::ToggleAIAssistant)
    .shot("ai-assistant")
    .workspace("Close it", WorkspaceAction::ToggleAIAssistant)
    .workspace(
        "Open the notification mailbox",
        WorkspaceAction::ToggleNotificationMailbox {
            select_first: false,
        },
    )
    .shot("notification-mailbox")
    .workspace(
        "Close it",
        WorkspaceAction::ToggleNotificationMailbox {
            select_first: false,
        },
    )
    .workspace(
        "Open the vertical tabs",
        WorkspaceAction::ToggleVerticalTabsPanel,
    )
    .shot("vertical-tabs")
    .workspace(
        "Open their settings",
        WorkspaceAction::ToggleVerticalTabsSettingsPopup,
    )
    .shot("vertical-tabs-settings")
    .workspace(
        "Close the settings",
        WorkspaceAction::ToggleVerticalTabsSettingsPopup,
    )
    .workspace(
        "Close the vertical tabs",
        WorkspaceAction::ToggleVerticalTabsPanel,
    )
    .workspace(
        "Toggle mouse reporting, which shows a toast",
        WorkspaceAction::ToggleMouseReporting,
    )
    .shot("toast")
    .workspace(
        "Toggle mouse reporting back",
        WorkspaceAction::ToggleMouseReporting,
    )
    .workspace(
        "Open the dialog that saves a launch configuration",
        WorkspaceAction::OpenLaunchConfigSaveModal,
    )
    .shot("launch-config-save")
    .press(&["escape"])
    .workspace(
        "Open the session configuration dialog",
        WorkspaceAction::ShowSessionConfigModal,
    )
    .shot("session-config")
    .press(&["escape"])
    .workspace(
        "Open the new worktree dialog",
        WorkspaceAction::OpenNewWorktreeModal,
    )
    .shot("new-worktree")
    .press(&["escape"])
    .workspace(
        "Open the prompt editor",
        WorkspaceAction::OpenPromptEditor {
            open_source: PromptEditorOpenSource::CommandPalette,
        },
    )
    .shot("prompt-editor")
    .press(&["escape"])
    .workspace(
        "Open the header toolbar editor",
        WorkspaceAction::OpenHeaderToolbarEditor,
    )
    .shot("header-toolbar-editor")
    .press(&["escape"])
    .workspace(
        "Open the agent toolbar editor",
        WorkspaceAction::OpenAgentToolbarEditor,
    )
    .shot("agent-toolbar-editor")
    .press(&["escape"]);
}

/// The views of the left panel, each opened in turn, the dialog that names a new Drive
/// folder, and the panel closed again.
fn left_panel_steps(tour: &mut Tour) {
    tour.workspace(
        "Show the project explorer",
        WorkspaceAction::OpenProjectExplorer,
    )
    .shot("left-project-explorer")
    .workspace("Show the global search", WorkspaceAction::OpenGlobalSearch)
    .shot("left-global-search")
    .workspace("Show Drive", WorkspaceAction::WarpDrive)
    .shot("left-drive")
    .workspace(
        "Ask for a new folder's name",
        WorkspaceAction::CreatePersonalFolder,
    )
    .shot("left-drive-new-folder")
    .press(&["escape"])
    .workspace(
        "Show the conversations",
        WorkspaceAction::OpenConversationListView,
    )
    .shot("left-conversations")
    .workspace("Show the skills", WorkspaceAction::ToggleSkillManager)
    .shot("left-skills")
    .workspace("Show the SSH profiles", WorkspaceAction::ToggleSshManager)
    .shot("left-ssh-profiles")
    .workspace("Close the left panel", WorkspaceAction::ToggleLeftPanel);
}

/// What opens in a tab or pane of its own, each in a fresh tab closed afterwards: the agent
/// with its zero state and a query typed, the agent view, the getting-started tab, a new
/// workflow, agent prompt, notebook and environment variables, the rules and the request
/// inspector.
fn tab_steps(tour: &mut Tour) {
    tour.workspace_after(
        "Open a tab in agent mode",
        WorkspaceAction::NewTabInAgentMode {
            entrypoint: AgentModeEntrypoint::TabBar,
            zero_state_prompt_suggestion_type: None,
        },
        SETTLE_LONG,
    )
    .shot("agent-zero-state")
    .type_text("解释一下这个目录")
    .shot("agent-input")
    .workspace("Close the tab", WorkspaceAction::CloseActiveTab)
    .workspace_after(
        "Open an agent tab",
        WorkspaceAction::AddAgentTab,
        SETTLE_LONG,
    )
    .shot("agent-view")
    .workspace("Close the tab", WorkspaceAction::CloseActiveTab)
    .workspace_after(
        "Open the getting-started tab",
        WorkspaceAction::AddGetStartedTab,
        SETTLE_LONG,
    )
    .shot("get-started")
    .workspace("Close the tab", WorkspaceAction::CloseActiveTab)
    .in_new_tab(
        "Start a new workflow",
        WorkspaceAction::CreatePersonalWorkflow,
        "workflow-editor",
    )
    .in_new_tab(
        "Start a new agent prompt",
        WorkspaceAction::CreatePersonalAIPrompt,
        "agent-prompt-editor",
    )
    .in_new_tab(
        "Start a new notebook",
        WorkspaceAction::CreatePersonalNotebook,
        "notebook",
    )
    .in_new_tab(
        "Start new environment variables",
        WorkspaceAction::CreatePersonalEnvVarCollection,
        "env-vars",
    )
    .in_new_tab(
        "Open the rules",
        WorkspaceAction::OpenAIFactCollection,
        "rules",
    )
    .in_new_tab(
        "Open the request inspector",
        WorkspaceAction::OpenByopRequestInspector,
        "request-inspector",
    );
}

/// Every settings page from its top, then twice further down; a search that finds
/// something and one that finds nothing; then the settings tab closed.
fn settings_steps(tour: &mut Tour) {
    for (section, name) in SETTINGS_PAGES {
        tour.workspace_after(
            &format!("Show the settings page {name}"),
            WorkspaceAction::ShowSettingsPage(section),
            SETTLE_LONG,
        )
        .wheel(5000.)
        .shot(&format!("settings-{name}"))
        .wheel(-PAGE_SCROLL)
        .shot(&format!("settings-{name}-2"))
        .wheel(-PAGE_SCROLL)
        .shot(&format!("settings-{name}-3"));
    }
    tour.workspace_after(
        "Search the settings for 复制",
        settings_search("复制"),
        SETTLE_LONG,
    )
    .shot("settings-search")
    .workspace_after(
        "Search the settings for what none has",
        settings_search("无此设置qzx"),
        SETTLE_LONG,
    )
    .shot("settings-search-no-match")
    .workspace("Clear the search", settings_search(""))
    .workspace("Close the settings", WorkspaceAction::CloseActiveTab);
}

/// The dialogs a user meets once, on the first launch and after an update, forced open
/// the way the debug actions do; last, since nothing after them needs the window.
#[cfg(debug_assertions)]
fn one_time_modal_steps(tour: &mut Tour) {
    tour.workspace(
        "Show the feature introduction",
        WorkspaceAction::OpenFeatureIntroModal,
    )
    .shot("feature-intro")
    .workspace("Dismiss it", WorkspaceAction::DismissFeatureIntroModal);
}

/// The whole walk, in the order the pictures are numbered.
pub fn zh_cn_tour_steps() -> Vec<TestStep> {
    let mut tour = Tour::new();
    terminal_steps(&mut tour);
    menu_steps(&mut tour);
    palette_steps(&mut tour);
    overlay_steps(&mut tour);
    left_panel_steps(&mut tour);
    tab_steps(&mut tour);
    settings_steps(&mut tour);
    #[cfg(debug_assertions)]
    one_time_modal_steps(&mut tour);
    tour.steps
}

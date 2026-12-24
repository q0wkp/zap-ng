// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: registered the port forwards and stopped them on quit, loaded plugins, ran their deferred calls and converted the configuration of earlier versions through them at start-up, and removed the Windows-only code paths; renamed the Warp and Zap names to ZapNG; removed the app's API key, read only on Warp's removed dogfood channels; removed the config-directory migration of Warp's removed Preview channel; passed key events to Tab's press and release tracking; added the permission setup; added the worker that shows a plugin running before the main window opens, and the model of the running plugins.

// Suppress warnings about rustdoc style.
#![allow(clippy::doc_lazy_continuation)]
// 上游 ZapNG 裁剪后遗留的孤儿代码暂时保留,统一抑制 dead_code 告警。
#![allow(dead_code)]

#[cfg(all(feature = "local_fs", not(target_family = "wasm")))]
mod add_on_components;
mod ai;
mod alloc;
#[cfg(target_os = "macos")]
mod app_menus;
mod app_services;
mod app_state;
mod auth;
mod autoupdate;
mod banner;
mod changelog_model;
mod chip_configurator;
mod cloud_object;
mod code;
mod code_review;
mod coding_entrypoints;
mod coding_panel_enablement_state;
mod command_palette;
mod completer;
#[allow(dead_code)]
mod context_chips;
#[cfg(enable_crash_recovery)]
mod crash_recovery;
#[cfg(feature = "crash_reporting")]
mod crash_reporting;
mod debug_dump;
mod default_terminal;
mod drive;
mod env_vars;
mod experiments;
mod external_secrets;
#[cfg(all(feature = "local_fs", not(target_family = "wasm")))]
mod factory_reset;
#[cfg(target_family = "wasm")]
mod font_fallback;
mod global_resource_handles;
mod gpu_state;
pub mod i18n;
mod input_classifier;
mod linear;
#[cfg(feature = "local_fs")]
mod local_control;
mod local_managed_secrets;
mod menu;
mod modal;
mod network;
mod notebooks;
mod notification;
mod notifications;
mod palette;
mod permission_setup;
mod persistence;
mod platform;
#[cfg(all(feature = "local_fs", not(target_family = "wasm")))]
mod plugins;
mod prefix;
mod pricing;
#[cfg(feature = "local_tty")]
mod process_environment;
mod profiling;
mod projects;
mod prompt;
mod quit_warning;
#[allow(dead_code)]
mod remote_server;
mod resource_limits;
#[cfg(all(feature = "local_fs", not(target_family = "wasm")))]
mod restart;
mod safe_triangle;
mod search_bar;
mod server;
mod server_time;
mod session_management;
mod sftp_manager;
mod skill_manager;
mod ssh_profiles;
mod suggestions;
mod system;
mod tab;
#[cfg(test)]
mod test_util;
mod throttle;
mod tips;
mod tracing;
mod ui_components;
mod undo_close;
mod uri;
mod user_config;
pub mod util;
mod view_components;
mod vim_registers;
mod voice;
mod voltron;
mod warp_managed_paths_watcher;
#[cfg(target_family = "wasm")]
mod wasm_nux_dialog;
mod window_settings;
mod word_block_editor;
mod workspaces;

// PLEASE DO NOT ADD MORE PUBLIC MODULES!
//
// Any modules which we make public outside of the `warp` crate lose dead code
// checking support, as the compiler cannot make any assumptions about whether
// or not the function/type is used by another crate that pulls in this one as
// a dependency.
//
// If you feel the need to export a module so that a type or function within it
// can be used by an integration test, you should define a new assertion function
// in the warp::integration_testing::assertions module (or a sub-module).  These
// functions will allow us to keep types internal to this crate and expose a
// simpler API for integration tests to consume.
pub mod ai_assistant;
pub mod appearance;
pub mod editor;
pub mod features;
pub mod input_suggestions;
#[cfg(feature = "integration_tests")]
pub mod integration_testing;
pub mod keyboard;
pub mod launch_configs;
pub mod pane_group;
pub mod resource_center;
pub mod root_view;
pub mod search;
pub mod settings;
pub mod settings_view;
pub mod tab_configs;
pub mod terminal;
pub mod themes;
use ::ai::hooks::{HookRegistry, LogOnlyMessenger, UnavailableRunner};
use ::ai::project_context::model::ProjectContextModel;
pub use ai::agent::todos::AIAgentTodoList;
use ai::agent_conversations_model::AgentConversationsModel;
use ai::blocklist::hooks::HookRuntime;
use ai::blocklist::{BlocklistAIHistoryModel, BlocklistAIPermissions};
use ai::execution_profiles::editor::ExecutionProfileEditorManager;
use ai::execution_profiles::profiles::AIExecutionProfilesModel;
use ai::metadata_project_rules::read_project_rule_contents;
use auth::{AuthManager, AuthState, AuthStateProvider};
use code::editor_management::CodeManager;
use code::opened_files::OpenedFilesModel;
use code_review::GlobalCodeReviewModel;
use code_review::git_repo_model::GitRepoModels;
use quit_warning::UnsavedStateSummary;
#[cfg(feature = "local_fs")]
use repo_metadata::{
    RepoMetadataModel, repositories::DetectedRepositories, watcher::DirectoryWatcher,
};
// ZapNG(本地化,Phase 4):`ServerVoiceTranscriber` 原用于默认 VoiceTranscriber 注入,现走 `VoiceTranscriber::disabled()`,同名 import 暂收。
#[cfg(feature = "local_fs")]
use settings::import::model::ImportedConfigModel;
use settings_view::pane_manager::SettingsPaneManager;
use terminal::general_settings::GeneralSettings;
use terminal::keys_settings::KeysSettings;
#[cfg(feature = "local_tty")]
use terminal::local_shell::LocalShellState;
pub use util::bindings::cmd_or_ctrl_shift;
use voice::transcriber::VoiceTranscriber;
use warp_cli::agent::AgentCommand;
use warp_cli::{CliCommand, GlobalOptions};
#[cfg(feature = "local_fs")]
use watcher::HomeDirectoryWatcher;

#[cfg(not(target_family = "wasm"))]
use crate::ai::aws_credentials::AwsCredentialRefresher as _;
use crate::ai::mcp::{FileBasedMCPManager, FileMCPWatcher};
use crate::search::files::model::FileSearchModel;
use crate::uri::web_intent_parser::maybe_rewrite_web_url_to_intent;
pub mod workflows;
pub mod workspace;
pub mod zap_ng_drive_sync;

use std::borrow::Cow;
use std::ops::Deref;
use std::sync::Arc;

use ::settings::manager::SettingsManager;
use ::settings::{Setting, ToggleableSetting};
#[cfg(feature = "local_tty")]
use anyhow::Context;
use anyhow::{Result, anyhow};
use appearance::AppearanceManager;
use cloud_object_models::CloudNotebook;
use cloud_objects::drive::CloudObjectTypeAndId;
use itertools::Itertools;
#[cfg(feature = "integration_tests")]
pub use persistence::testing as sqlite_testing;
use settings::{ExtraMetaKeys, PrivacySettings};
use terminal::input;
use terminal::session_settings::SessionSettings;
use url::Url;
use warp_core::channel::ChannelState;
// Re-export the debounce function to simplify imports.
use warp_core::execution_mode::{AppExecutionMode, ExecutionMode};
use warp_core::interval_timer::IntervalTimer;
// Re-export the send_telemetry_from_ctx macro at the crate root level
use warp_core::send_telemetry_from_app_ctx;
// Re-export the safe logging macros at the crate root level for backwards compatibility
pub use warp_core::{
    send_telemetry_on_executor, send_telemetry_sync_from_app_ctx, send_telemetry_sync_from_ctx,
};
use warp_errors::{report_error, report_if_error};
use warp_features::FeatureFlag;
#[cfg(feature = "local_fs")]
use warp_files::FileModel;
use warp_logging::LogDestination;
use warp_managed_secrets::ManagedSecretManager;
use warpui::integration::TestDriver;
use warpui::modals::{AlertDialogWithCallbacks, AppModalCallback};
use warpui::platform::TerminationMode;
use warpui::platform::app::{ApproveTerminateResult, TerminationRequestSource};
use warpui::windowing::state::ApplicationStage;
use warpui::{App, AppContext, Event, SingletonEntity, WindowId};
use window_settings::WindowSettings;
use workflows::manager::WorkflowManager;
use workspace::sync_inputs::SyncedInputState;

use crate::ai::AIRequestUsageModel;
use crate::ai::ambient_agents::github_auth_notifier::GitHubAuthNotifier;
use crate::ai::document::ai_document_model::AIDocumentModel;
use crate::ai::facts::manager::AIFactManager;
use crate::ai::llms::LLMPreferences;
use crate::ai::mcp::{MCPGalleryManager, TemplatableMCPServerManager};
use crate::ai::restored_conversations::RestoredAgentConversations;
use crate::ai::skills::SkillManager;
use crate::app_state::AppState;
use crate::autoupdate::{AutoupdateState, RelaunchModel};
use crate::changelog_model::ChangelogModel;
use crate::cloud_object::model::actions::ObjectActions;
use crate::cloud_object::model::persistence::CloudModel;
use crate::cloud_object::model::view::CloudViewModel;
use crate::code::global_buffer_model::GlobalBufferModel;
use crate::context_chips::prompt::Prompt;
use crate::default_terminal::DefaultTerminal;
use crate::drive::export::ExportManager;
use crate::env_vars::manager::EnvVarCollectionManager;
use crate::experiments::ImprovedPaletteSearch;
pub use crate::global_resource_handles::{GlobalResourceHandles, GlobalResourceHandlesProvider};
use crate::gpu_state::GPUState;
use crate::network::NetworkStatus;
use crate::notebooks::editor::keys::NotebookKeybindings;
use crate::notebooks::manager::NotebookManager;
use crate::notification::NotificationContext;
use crate::palette::PaletteMode;
use crate::persistence::PersistenceWriter;
use crate::projects::ProjectManagementModel;
use crate::root_view::{
    OpenFromRestoredArg, OpenPath, quake_mode_window_id, quake_mode_window_is_open,
};
use crate::server::cloud_objects::listener::Listener;
use crate::server::cloud_objects::update_manager::UpdateManager;
use crate::server::experiments::ServerExperiments;
use crate::server::sync_queue::SyncQueue;
pub use crate::server::telemetry::{
    AgentModeEntrypoint, AgentModeEntrypointSelectionType, TelemetryEvent,
};
use crate::server::telemetry::{AppStartupInfo, CloseTarget, PaletteSource};
use crate::session_management::{RunningSessionSummary, SessionNavigationData};
use crate::settings::{AISettings, AccessibilitySettings, ScrollSettings, SelectionSettings};
use crate::settings_view::DisplayCount;
use crate::settings_view::keybindings::KeybindingChangedNotifier;
use crate::suggestions::ignored_suggestions_model::IgnoredSuggestionsModel;
use crate::system::SystemStats;
use crate::tab::TabShortcutModifierState;
use crate::terminal::cli_agent_sessions::CLIAgentSessionsModel;
use crate::terminal::keys::TerminalKeybindings;
use crate::terminal::resizable_data::ResizableData;
use crate::terminal::view::inline_banner::ByoLlmAuthBannerSessionState;
use crate::terminal::{AudibleBell, CustomSecretRegexUpdater, History};
use crate::undo_close::UndoCloseStack;
use crate::user_config::WarpConfig;
use crate::util::bindings::is_binding_cross_platform;
use crate::vim_registers::VimRegisters;
use crate::warp_managed_paths_watcher::{WarpManagedPathsWatcher, ensure_warp_watch_roots_exist};
use crate::workflows::aliases::WorkflowAliases;
use crate::workflows::local_workflows::LocalWorkflows;
use crate::workspace::{
    ActiveSession, OneTimeModalModel, PaneViewLocator, ToastStack, Workspace, WorkspaceAction,
};
use crate::workspaces::user_profiles::UserProfiles;
use crate::workspaces::user_workspaces::{UserWorkspaces, UserWorkspacesEvent};

/// Our embedded application assets.
pub static ASSETS: warp_assets::Assets = warp_assets::Assets;

/// Launch mode for how to start up Warp.
#[allow(clippy::large_enum_variant)]
pub enum LaunchMode {
    /// Run the regular GUI application.
    App { args: warp_cli::AppArgs },

    /// Run the Warp command-line SDK.
    CommandLine {
        command: warp_cli::CliCommand,
        global_options: GlobalOptions,
        debug: bool,
        /// Whether this CLI invocation is running in a sandboxed environment.
        is_sandboxed: bool,
        /// Override for computer use permission from CLI flags. If None, uses default behavior.
        computer_use_override: Option<bool>,
    },
    /// Run a test - this may be an integration test or an eval.
    Test {
        driver: Box<Option<TestDriver>>,
        is_integration_test: bool,
    },

    /// Remote server proxy — bridges SSH stdio to the daemon's Unix socket.
    /// This is a short-lived process that runs for the lifetime of an SSH session.
    RemoteServerProxy,

    /// Remote server daemon — long-lived headless process serving remote
    /// connections via a Unix domain socket.
    RemoteServerDaemon {
        /// Stable identity key used to partition the daemon's socket/PID
        /// directory on the remote host.
        identity_key: String,
    },
}

impl LaunchMode {
    fn command_line(command: CliCommand, global_options: GlobalOptions, debug: bool) -> Self {
        let (is_sandboxed, computer_use_override) = match &command {
            CliCommand::Agent(AgentCommand::Run(args)) => {
                (args.sandboxed, args.computer_use.computer_use_override())
            }
            _ => (false, None),
        };
        Self::CommandLine {
            command,
            global_options,
            debug,
            is_sandboxed,
            computer_use_override,
        }
    }

    fn args(&self) -> Cow<'_, warp_cli::AppArgs> {
        match self {
            LaunchMode::App { args, .. } => Cow::Borrowed(args),
            LaunchMode::CommandLine { .. }
            | LaunchMode::Test { .. }
            | LaunchMode::RemoteServerProxy
            | LaunchMode::RemoteServerDaemon { .. } => Cow::Owned(warp_cli::AppArgs::default()),
        }
    }

    /// Returns `true` if this process is running an integration test.
    fn is_integration_test(&self) -> bool {
        match self {
            LaunchMode::Test {
                is_integration_test,
                ..
            } => *is_integration_test,
            LaunchMode::App { .. }
            | LaunchMode::CommandLine { .. }
            | LaunchMode::RemoteServerProxy
            | LaunchMode::RemoteServerDaemon { .. } => false,
        }
    }

    /// Whether this process works with the user's configuration on this machine, as the remote
    /// server's do not: they serve another machine's ZapNG.
    #[cfg(all(feature = "local_fs", not(target_family = "wasm")))]
    fn reads_user_configuration(&self) -> bool {
        match self {
            LaunchMode::App { .. } | LaunchMode::CommandLine { .. } | LaunchMode::Test { .. } => {
                true
            }
            LaunchMode::RemoteServerProxy | LaunchMode::RemoteServerDaemon { .. } => false,
        }
    }

    /// The settings surface for this launch mode. The TUI front-end gets its
    /// own settings file and local-only (non-cloud-synced) config; every other
    /// mode uses the standard GUI settings surface.
    fn settings_mode(&self) -> ::settings::SettingsMode {
        match self {
            LaunchMode::App { .. }
            | LaunchMode::CommandLine { .. }
            | LaunchMode::Test { .. }
            | LaunchMode::RemoteServerProxy
            | LaunchMode::RemoteServerDaemon { .. } => ::settings::SettingsMode::Gui,
        }
    }

    fn take_test_driver(&mut self) -> Option<TestDriver> {
        match self {
            LaunchMode::Test { driver, .. } => driver.take(),
            LaunchMode::App { .. }
            | LaunchMode::CommandLine { .. }
            | LaunchMode::RemoteServerProxy
            | LaunchMode::RemoteServerDaemon { .. } => None,
        }
    }

    /// Add an URL to open. Only supported for [`LaunchMode::App`]
    #[allow(dead_code)]
    fn add_url(&mut self, url: Url) {
        if let LaunchMode::App { args, .. } = self {
            args.urls.push(url);
        }
    }

    fn execution_mode(&self) -> ExecutionMode {
        match self {
            LaunchMode::App { .. } => ExecutionMode::App,
            LaunchMode::CommandLine { .. } => ExecutionMode::Sdk,
            LaunchMode::Test { .. } => ExecutionMode::App,
            // RemoteServerProxy and RemoteServerDaemon don't use execution
            // mode, but Sdk is the closest match (headless, no GUI).
            LaunchMode::RemoteServerProxy | LaunchMode::RemoteServerDaemon { .. } => {
                ExecutionMode::Sdk
            }
        }
    }

    fn is_sandboxed(&self) -> bool {
        match self {
            LaunchMode::CommandLine { is_sandboxed, .. } => *is_sandboxed,
            LaunchMode::App { .. }
            | LaunchMode::Test { .. }
            | LaunchMode::RemoteServerProxy
            | LaunchMode::RemoteServerDaemon { .. } => false,
        }
    }

    /// Returns `true` if Warp renders to native GUI windows on the platform app backend.
    fn is_gui(&self) -> bool {
        match self {
            LaunchMode::App { .. } | LaunchMode::Test { .. } => true,
            LaunchMode::CommandLine { command, .. } => {
                matches!(command, CliCommand::Agent(AgentCommand::Run(args)) if args.gui)
            }
            LaunchMode::RemoteServerProxy | LaunchMode::RemoteServerDaemon { .. } => false,
        }
    }

    /// Returns `true` if Warp runs with no user interface at all.
    #[allow(dead_code)]
    fn is_headless(&self) -> bool {
        match self {
            LaunchMode::CommandLine { command, .. } => match command {
                CliCommand::Agent(AgentCommand::Run(args)) => !args.gui,
                _ => true,
            },
            LaunchMode::RemoteServerProxy | LaunchMode::RemoteServerDaemon { .. } => true,
            LaunchMode::App { .. } | LaunchMode::Test { .. } => false,
        }
    }

    /// 是否应当启动本地回环 HTTP server(`crates/http_server`),它在固定端口上提供
    /// app-installation detection 与 profiling。只有非 headless 的 GUI 实例才需要启动它,
    /// 否则同机共存的 headless 进程(daemon、CLI、proxy)会争抢同一个固定端口。
    #[cfg_attr(target_family = "wasm", allow(dead_code))]
    fn should_start_local_http_server(&self) -> bool {
        self.is_gui()
    }

    /// Whether or not to start a crash recovery process (on platforms that support it).
    #[cfg(enable_crash_recovery)]
    pub(crate) fn crash_recovery_enabled(&self) -> bool {
        match self {
            LaunchMode::App { .. } => true,
            LaunchMode::CommandLine { .. }
            | LaunchMode::Test { .. }
            | LaunchMode::RemoteServerProxy
            | LaunchMode::RemoteServerDaemon { .. } => false,
        }
    }

    /// 是否需要初始化本地 crash reporting。
    #[cfg_attr(not(feature = "crash_reporting"), allow(dead_code))]
    pub(crate) fn needs_crash_reporting(&self) -> bool {
        match self {
            LaunchMode::App { .. }
            | LaunchMode::CommandLine { .. }
            | LaunchMode::Test { .. }
            | LaunchMode::RemoteServerDaemon { .. }
            | LaunchMode::RemoteServerProxy => true,
        }
    }

    /// Whether profiling and tracing should be initialized.
    pub(crate) fn needs_profiling(&self) -> bool {
        match self {
            LaunchMode::App { .. }
            | LaunchMode::CommandLine { .. }
            | LaunchMode::Test { .. }
            | LaunchMode::RemoteServerDaemon { .. }
            | LaunchMode::RemoteServerProxy => true,
        }
    }

    /// Log destination for this mode.
    fn log_destination(&self) -> Option<LogDestination> {
        match self {
            LaunchMode::CommandLine { debug, .. } => {
                if *debug {
                    Some(LogDestination::Stderr)
                } else {
                    Some(LogDestination::File)
                }
            }
            // Proxy must log to stderr because stdout is the protocol channel.
            LaunchMode::RemoteServerProxy => Some(LogDestination::Stderr),
            LaunchMode::RemoteServerDaemon { .. } => Some(LogDestination::File),
            LaunchMode::App { .. } | LaunchMode::Test { .. } => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn new_for_unit_test() -> Self {
        LaunchMode::Test {
            driver: Box::new(None),
            is_integration_test: false,
        }
    }
}

/// If the given event is a key down event containing alt modifiers, and those
/// alt modifiers should be treated as meta keys, then remove the alts and
/// prefix the keys with an escape. See WAR-472.
fn apply_extra_meta_keys(event: &mut Event, extra_metas: ExtraMetaKeys) {
    if let Event::KeyDown {
        keystroke, details, ..
    } = event
    {
        let left_as_meta = extra_metas.left_alt && details.left_alt;
        let right_as_meta = extra_metas.right_alt && details.right_alt;
        if left_as_meta || right_as_meta {
            let side = match (left_as_meta, right_as_meta) {
                (true, true) => "left+right alt",
                (true, false) => "left alt",
                (false, true) => "right alt",
                (false, false) => unreachable!(),
            };
            log::info!("Treating {side} as meta");
            keystroke.alt = false;
            keystroke.meta = true;
        }
    }
}

fn apply_scroll_multiplier(event: &mut Event, app: &AppContext) {
    if let Event::ScrollWheel { delta, precise, .. } = event
        && !*precise
    {
        let scroll_multiplier = *ScrollSettings::as_ref(app).mouse_scroll_multiplier.value();
        *delta *= scroll_multiplier;
    }
}

/// Does the work of a process ssh started from the running executable, and returns the status
/// to exit with; `None` when ssh did not start it. Every binary that runs the app calls this
/// before it reads its arguments, the integration test binary too, which does not come through
/// [`run`].
pub fn run_if_started_by_ssh() -> Option<i32> {
    // As its proxy command: reach the host through the SOCKS or HTTP proxy.
    zap_ng_ssh_manager::profiles::proxy::run_if_proxy_helper(std::env::args()).or_else(|| {
        // As its askpass program: pass ssh's question on to the running application and print
        // the answer.
        zap_ng_ssh_manager::profiles::askpass::run_if_askpass(
            std::env::args(),
            |name| std::env::var(name).ok(),
            &mut std::io::stdout(),
        )
    })
}

/// Runs the app. If a subcommand was requested, it'll be run instead of the main application.
pub fn run() -> Result<()> {
    if let Some(status) = run_if_started_by_ssh() {
        std::process::exit(status);
    }

    // POSIX locale 兜底:在 LANG/LC_* 全部未设置时,给依赖这些环境变量的 C/Rust 库
    // (chrono 数字格式化、libc strftime 等) 一个合理的 UTF-8 默认值。
    // macOS 如果桌面打开 Bundle 也是没有环境变量的, 但它的 `DesktopLanguageRequester`
    // 如果设置了 `LANG` 环境变量会直接返回该值而不询问系统 (强制 `LANG=en_US.UTF-8`
    // 会让它不论用户选什么 UI 语言都返回 en), 因此需要跳过。
    #[cfg(not(target_os = "macos"))]
    if std::env::var_os("LANG").is_none()
        && std::env::var_os("LC_ALL").is_none()
        && std::env::var_os("LC_CTYPE").is_none()
    {
        // TODO: Audit that the environment access only happens in single-threaded code.
        unsafe { std::env::set_var("LANG", "en_US.UTF-8") };
    }

    // Perform any necessary platform-specific initialization.
    platform::init();

    // i18n 必须早于 UI 任何 t!() 调用初始化;先按系统 locale,后续 settings 加载完会用
    // LanguageSettings 覆盖。OnceLock 重入安全。
    i18n::init(None);

    // Ensure feature flags are initialized before parsing command-line arguments.
    features::init_feature_flags();
    if let Some(args) = warp_cli::local_control::ControlArgs::from_control_mode_env() {
        warp_cli::local_control::run_and_exit(args);
    }

    // Parse command-line arguments.
    let args = warp_cli::Args::from_env();

    if let Some(command) = args.command() {
        match command {
            #[cfg(all(feature = "local_tty", unix))]
            warp_cli::Command::Worker(warp_cli::WorkerCommand::TerminalServer(args)) => {
                // If we were asked to run as a terminal server (as opposed to the main
                // GUI application), do so immediately.  Ideally, the terminal server would
                // be a separate binary, but it's much easier to distribute a single binary,
                // so starting the terminal server event loop immediately is the closest
                // approximation we can get to running a separate binary.
                crate::terminal::local_tty::run_terminal_server(args);
                return Ok(());
            }
            #[cfg(feature = "local_tty")]
            warp_cli::Command::Worker(warp_cli::WorkerCommand::MinidumpServer { socket_name }) => {
                cfg_if::cfg_if! {
                    if #[cfg(all(target_os = "linux", feature = "crash_reporting"))] {
                        return crate::crash_reporting::run_minidump_server(socket_name);
                    } else {
                        let _ = socket_name;
                        panic!("The minidump server is not supported on this platform");
                    }
                }
            }
            #[cfg(not(target_family = "wasm"))]
            warp_cli::Command::Worker(warp_cli::WorkerCommand::RemoteServerProxy(args)) => {
                // Proxy is a thin byte bridge (stdin/stdout ↔ Unix socket).
                // It only needs logging to stderr since stdout is the protocol
                // channel. No crash reporting, no initialize_app.
                let launch_mode = LaunchMode::RemoteServerProxy;
                // Before anything reads the environment: a proxy behind a relay runs as
                // another user than the one whose environment it inherited.
                if args.via.is_some() {
                    crate::remote_server::use_own_user_environment();
                }
                warp_logging::init(log_config(true, launch_mode.log_destination()))?;
                return crate::remote_server::run_proxy(
                    args.identity.identity_key.clone(),
                    args.via.clone(),
                );
            }
            #[cfg(not(target_family = "wasm"))]
            warp_cli::Command::Worker(warp_cli::WorkerCommand::RemoteServerRelay(args)) => {
                // A byte bridge like the proxy: logs to stderr, stdout is the protocol.
                let launch_mode = LaunchMode::RemoteServerProxy;
                warp_logging::init(log_config(true, launch_mode.log_destination()))?;
                return crate::remote_server::run_relay(
                    &args.socket,
                    &args.peer_user,
                    args.copy.as_deref(),
                );
            }
            #[cfg(not(target_family = "wasm"))]
            warp_cli::Command::Worker(warp_cli::WorkerCommand::RemoteServerDaemon(args)) => {
                // The daemon does its own full initialization (including
                // initialize_app and crash reporting) through run_internal.
                return crate::remote_server::run_daemon(args.identity_key.clone());
            }
            #[cfg(not(target_family = "wasm"))]
            warp_cli::Command::Worker(warp_cli::WorkerCommand::RipgrepSearch {
                parent,
                ignore_case,
                multiline,
                pattern,
                paths,
            }) => {
                warp_ripgrep::search::run_search_subprocess(
                    std::slice::from_ref(pattern),
                    paths.clone(),
                    *ignore_case,
                    *multiline,
                    parent.pid,
                )
                .map_err(|err| anyhow!(err.to_string()))?;
                return Ok(());
            }
            #[cfg(not(target_family = "wasm"))]
            warp_cli::Command::Worker(warp_cli::WorkerCommand::AcpBridge { launch_file }) => {
                // Stdout belongs to the agent's protocol stream, so there is no logging and no
                // initialize_app.
                return crate::ai::agent_sdk::driver::harness::acp::run_bridge(launch_file);
            }
            #[cfg(not(target_family = "wasm"))]
            warp_cli::Command::Worker(warp_cli::WorkerCommand::PluginProgress {
                name,
                text,
                language,
            }) => {
                // Stdout carries the user's answer, and the log is the application's.
                return run_plugin_progress_worker(name, text, language.as_deref());
            }
            #[cfg(all(target_family = "wasm", not(feature = "local_tty")))]
            warp_cli::Command::Worker(worker) => {
                // Need this case to handle platforms where there are no enum variants in
                // warp_cli::WorkerCommand, as we still need to check Command::Worker.

                // On wasm, specifically, we should fail spectacularly if we get here.
                #[cfg(target_family = "wasm")]
                panic!("Worker process not supported on WASM: {worker:?}")
            }
            warp_cli::Command::Completions { shell } => {
                return warp_cli::completions::generate_to_stdout(*shell);
            }
            warp_cli::Command::CommandLine(cmd) => {
                return run_internal(LaunchMode::command_line(
                    cmd.as_ref().clone(),
                    args.global_options().clone(),
                    args.debug(),
                ));
            }
            warp_cli::Command::DumpDebugInfo => {
                return debug_dump::run();
            }
            #[cfg(not(target_family = "wasm"))]
            warp_cli::Command::DumpSettingsSchema { output_path } => {
                return settings::schema_generation::dump_settings_schema(output_path.as_deref());
            }
        }
    }

    // If running as a standalone CLI binary or invoked as "oz", print help
    // instead of launching the GUI app.
    let is_cli_binary = cfg!(feature = "standalone")
        || warp_cli::binary_name().is_some_and(|name| name.starts_with("oz"))
        || std::env::var_os("WARP_CLI_MODE").is_some();
    if is_cli_binary {
        warp_cli::Args::clap_command().print_help()?;
        return Ok(());
    }

    run_internal(LaunchMode::App {
        args: args.into_app_args(),
    })
}

/// Runs an integration test using the provided test driver.
pub fn run_integration_test(driver: TestDriver) -> Result<()> {
    // The integration binary does not come through `run`, which loads the texts: without them
    // every label is its message key, and the tests look menu items up by their English label.
    // A test that wants another language loads it before it gets here, and that one stays.
    i18n::init(Some("en"));
    let is_integration_test = std::env::var("WARP_INTEGRATION").is_ok();
    let launch = LaunchMode::Test {
        driver: Box::new(Some(driver)),
        is_integration_test,
    };
    run_internal(launch)
}

/// Runs the ACP bridge worker. The agent driver launches it as a subcommand of the running
/// executable, so the integration test binary (which does not run the normal app entry point)
/// must be able to dispatch it too.
pub fn run_acp_bridge_worker(launch_file: &std::path::Path) -> Result<()> {
    crate::ai::agent_sdk::driver::harness::acp::run_bridge(launch_file)
}

/// Runs the small window that shows a plugin running before the main window opens. The
/// application starts it as a subcommand of the running executable, so the integration test
/// binary must be able to dispatch it too.
#[cfg(not(target_family = "wasm"))]
pub fn run_plugin_progress_worker(name: &str, text: &str, language: Option<&str>) -> Result<()> {
    cfg_if::cfg_if! {
        if #[cfg(feature = "local_fs")] {
            i18n::init(None);
            plugins::run_window(name, text, language)
        } else {
            let _ = (name, text, language);
            Err(anyhow!("this build has no plugins"))
        }
    }
}

/// The logging configuration, with the size limits `zap-ng.toml` gives.
fn log_config(is_cli: bool, log_destination: Option<LogDestination>) -> warp_logging::LogConfig {
    let limits = settings::zap_ng_file::LogLimits::read();
    warp_logging::LogConfig {
        is_cli,
        log_destination,
        max_file_size_bytes: Some(limits.max_file_size_bytes),
        max_total_size_bytes: Some(limits.max_total_size_bytes),
    }
}

/// Runs the app (or CLI / daemon).
fn run_internal(mut launch_mode: LaunchMode) -> Result<()> {
    let mut timer = IntervalTimer::new();
    #[cfg(feature = "local_tty")]
    let initial_process_environment = process_environment::InitialProcessEnvironment::capture();

    // ── Early initialization (pre-AppBuilder) ──────────────────────
    // These steps run before the platform event loop is started.
    // They must not depend on AppContext.

    if launch_mode.needs_profiling() {
        profiling::init();
    }

    // The `run` function already initializes feature flags, but ensure they're initialized here
    // for other entrypoints.
    features::init_feature_flags();

    if launch_mode.needs_profiling() {
        tracing::init()?;
    }

    let log_destination = launch_mode.log_destination();
    let is_cli = log_destination.is_some();

    cfg_if::cfg_if! {
        if #[cfg(enable_crash_recovery)] {
            if crash_recovery::is_crash_recovery_process(launch_mode.args().as_ref()) {
                warp_logging::init_for_crash_recovery_process()?;
            } else {
                warp_logging::init(log_config(is_cli, log_destination))?;
            }
        } else {
            warp_logging::init(log_config(is_cli, log_destination))?;
        }
    }

    timer.mark_interval_end("LOG_FILE_SETUP_COMPLETE");

    // Claim a background-only process type before anything else can reach
    // AppKit, so a windowless launch never acquires a Dock tile. See APP-2946.
    #[cfg(target_os = "macos")]
    if !launch_mode.is_gui()
        && let Err(e) = platform::mac::mark_process_as_background_only()
    {
        log::warn!("Failed to mark process as background-only: {e:#}");
    }

    // Adjust resource limits early, before doing other work, to ensure that
    // any children we spawn (like the terminal server) inherit our adjusted
    // rlimits.
    resource_limits::adjust_resource_limits();

    // Configure rustls to use its default crypto provider.  This MUST be called
    // before making any network requests that use TLS, otherwise rustls will
    // panic.
    #[cfg(not(target_family = "wasm"))]
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .expect("must be able to initialize crypto provider for TLS support");

    // Before anything opens the settings or the database: a plugin call left for this
    // start, such as an import, replaces those files.
    #[cfg(all(feature = "local_fs", not(target_family = "wasm")))]
    if matches!(launch_mode, LaunchMode::App { .. }) {
        // First: a call left for this start is one of the files it removes.
        factory_reset::run_pending();
        plugins::run_deferred_calls();
    }

    // For wasm builds we have this special case to parse out the intent
    // from the url that is used to visite the app on web.
    #[cfg(target_family = "wasm")]
    {
        use uri::web_intent_parser;
        if let Some(intent) = web_intent_parser::parse_web_intent_from_current_url() {
            launch_mode.add_url(intent);
        }
        web_intent_parser::set_context_flags_from_current_url();
    }

    // 收集 app 初始化前发生的 run_internal() 错误,等本地 crash reporting 初始化后再写日志。
    #[cfg_attr(
        not(all(
            feature = "release_bundle",
            any(target_os = "linux", target_os = "freebsd")
        )),
        expect(unused_mut)
    )]
    let mut pre_init_errors: Vec<anyhow::Error> = Vec::new();

    #[cfg(all(
        feature = "release_bundle",
        any(target_os = "linux", target_os = "freebsd")
    ))]
    if let LaunchMode::App { .. } = launch_mode {
        match app_services::linux::pass_startup_args_to_existing_instance(
            launch_mode.args().as_ref(),
        ) {
            // If we were able to contact an existing application instance, quit -
            // we only want to run a single instance of Warp at a time.
            Ok(_) => std::process::exit(0),
            // If Warp isn't already running, we're good to go.
            Err(app_services::linux::StartupArgsForwardingError::NoExistingInstance) => {}
            // If we just finished an auto-update, we should continue running.
            Err(app_services::linux::StartupArgsForwardingError::IgnoredAfterAutoUpdate) => {}
            Err(
                app_services::linux::StartupArgsForwardingError::IgnoredForCrashRecoveryProcess,
            ) => {}
            // If we were unable to perform the forwarding for an unknown reason,
            // it's better to run a second instance than potentially end up in a
            // state where Warp refuses to run even a first instance.
            Err(err) => {
                let err = anyhow::Error::from(err).context("Failed to forward startup args");
                report_error!(&err);
                pre_init_errors.push(err);
            }
        }
    }

    // Also before anything opens the settings or the database, and only once this process is
    // known to stay: a running instance that takes the arguments over may be of the version
    // before an update, with its configuration in the form of that version.
    #[cfg(all(feature = "local_fs", not(target_family = "wasm")))]
    if launch_mode.reads_user_configuration() {
        plugins::forget_removed_plugins();
        plugins::migrate_configuration(if launch_mode.is_gui() {
            plugins::Follow::Window
        } else {
            plugins::Follow::Terminal
        });
    }

    // SQLite 预热:在 app_builder.run() 调用之前就在后台线程起 init_db()
    // (连接 + migration),让 SQLite 初始化与后续的 winit / wgpu 初始化
    // 并发。主线程走到 persistence::initialize 时会接走预热连接。
    // 仅 LaunchMode::App 需要(CLI / Worker / Test 走另外路径,这些不调用
    // initialize_app 里的 persistence::initialize)。
    if matches!(launch_mode, LaunchMode::App { .. }) {
        log::info!("Triggering SQLite prewarm in background...");
        crate::persistence::prewarm_db_in_background();
    }

    // Establish the settings surface (GUI vs TUI) before initializing
    // preferences so the settings infra selects the right file name and
    // cloud-sync behavior for this launch mode.
    ::settings::set_settings_mode(launch_mode.settings_mode());

    let private_preferences = settings::init_private_user_preferences();
    let (public_preferences, startup_toml_parse_error) = settings::init_public_user_preferences();

    // When the SettingsFile feature flag is enabled, public settings live in
    // the TOML-backed store. When disabled, they live in the platform-native
    // store (same backend as private). Use the correct one for pre-app reads.
    #[cfg_attr(
        not(any(
            enable_crash_recovery,
            target_os = "linux",
            target_os = "freebsd",
            target_os = "macos"
        )),
        expect(unused)
    )]
    let prefs_for_public_settings: &dyn warpui_extras::user_preferences::UserPreferences =
        if FeatureFlag::SettingsFile.is_enabled() {
            public_preferences.as_ref()
        } else {
            private_preferences.deref()
        };

    #[cfg(enable_crash_recovery)]
    let crash_recovery =
        crash_recovery::CrashRecovery::new(&launch_mode, prefs_for_public_settings);

    // Set up the pty spawner before doing any meaningful work. We want to
    // ensure that the process is in the cleanest possible state (minimal opened
    // files, modified signal handlers, etc.) to avoid unexpected effects on
    // spawned ptys.
    #[cfg(feature = "local_tty")]
    let pty_spawner = warp_terminal::local_tty::spawner::PtySpawner::new()
        .context("Failed to create pty spawner")?;

    let mut app_builder = if launch_mode.is_gui() {
        warpui::platform::AppBuilder::new(
            app_callbacks(launch_mode.is_integration_test()),
            Box::new(ASSETS),
            launch_mode.take_test_driver(),
        )
    } else {
        warpui::platform::AppBuilder::new_windowless(
            app_callbacks(launch_mode.is_integration_test()),
            Box::new(ASSETS),
            launch_mode.take_test_driver(),
        )
    };

    // A windowless invocation has no Dock presence, so it performs no Dock-visible
    // setup at all (Dock icon, Dock menu, menu bar). See APP-2946.
    #[cfg(target_os = "macos")]
    if launch_mode.is_gui() {
        use warpui::AssetProvider as _;
        use warpui::platform::mac::AppExt;

        let activate_on_launch = !launch_mode.is_integration_test()
            || std::env::var("WARPUI_USE_REAL_DISPLAY_IN_INTEGRATION_TESTS").is_ok();
        app_builder.set_activate_on_launch(activate_on_launch);

        let dev_icon = ASSETS.get("bundled/png/local.png")?;
        app_builder.set_dev_icon(dev_icon);

        let show_dock_icon = crate::settings::app_icon::ShowDockIconState::read_from_preferences(
            prefs_for_public_settings,
        )
        .unwrap_or_else(crate::settings::app_icon::ShowDockIconState::default_value);
        app_builder.set_show_dock_icon_on_launch(show_dock_icon);
        app_builder.set_menu_bar_builder(app_menus::menu_bar);
        app_builder.set_dock_menu_builder(|_| app_menus::dock_menu());
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        use warpui::platform::linux::{self, AppBuilderExt};

        use crate::settings::ForceX11;

        app_builder.set_window_class(ChannelState::app_id().to_string());

        let force_x11 = ForceX11::read_from_preferences(prefs_for_public_settings)
            .unwrap_or(ForceX11::default_value());
        // Force use of wayland if the user has passed the `WARP_ENABLE_WAYLAND` env var.
        let allow_wayland = linux::is_wayland_env_var_set() || !force_x11;
        app_builder.force_x11(!allow_wayland);
    }

    // Override any bindings that have a `Custom` trigger to a `Keystroke`-based trigger. In theory,
    // this should be a noop on Mac (since the keystrokes registered via the  Mac menus first
    // intercept the binding), but just to be safe we only enable this in cases where we don't
    // include mac menus.
    #[cfg(not(target_os = "macos"))]
    app_builder.convert_custom_triggers_to_keystroke_triggers(
        crate::util::bindings::custom_tag_to_keystroke,
    );

    #[cfg(target_os = "macos")]
    app_builder.register_default_keystroke_triggers_for_custom_actions(
        crate::util::bindings::custom_tag_to_keystroke,
    );

    app_builder.run(move |ctx| {
        #[cfg(not(target_family = "wasm"))]
        // Rotate the log files in the background.
        ctx.background_executor()
            .spawn(warp_logging::rotate_log_files())
            .detach();

        ctx.add_singleton_model(|ctx| {
            AppExecutionMode::new_with_headlessness(
                launch_mode.execution_mode(),
                launch_mode.is_sandboxed(),
                launch_mode.is_headless(),
                ctx,
            )
        });
        #[cfg(feature = "local_tty")]
        ctx.add_singleton_model(move |_| initial_process_environment);
        #[cfg(feature = "crash_reporting")]
        crate::crash_reporting::set_client_type_tag(launch_mode.execution_mode().client_id());

        // Add the terminal server singleton to the application.
        #[cfg(feature = "local_tty")]
        ctx.add_singleton_model(move |_ctx| pty_spawner);

        // Register user preferences.  This must be done before initializing
        // feature flags or experiments, both of which check user preferences for
        // overrides.
        ctx.add_singleton_model(move |_ctx| ::settings::PublicPreferences::new(public_preferences));
        ctx.add_singleton_model(move |_ctx| private_preferences);
        let startup_toml_parse_error = startup_toml_parse_error;

        #[cfg(enable_crash_recovery)]
        ctx.add_singleton_model(move |_ctx| crash_recovery);

        let app_state = initialize_app(
            &launch_mode,
            timer,
            startup_toml_parse_error,
            ctx,
            pre_init_errors,
        );

        if ImprovedPaletteSearch::improved_search_enabled(ctx) {
            FeatureFlag::UseTantivySearch.set_enabled(true);
        }

        launch(ctx, app_state, launch_mode);
    })
}

pub struct UpdateQuakeModeEventArg {
    active_window_id: Option<WindowId>,
}

pub(crate) fn initialize_app(
    launch_mode: &LaunchMode,
    mut timer: IntervalTimer,
    startup_toml_parse_error: Option<warpui_extras::user_preferences::Error>,
    ctx: &mut warpui::AppContext,
    pre_init_errors: impl IntoIterator<Item = anyhow::Error>,
) -> Option<AppState> {
    // 警告:这里在 crash_reporting::init 之前发生的错误只能落本地日志。
    // 此处只应初始化 crash-reporting 依赖;其他工作失败时应写入 pre_init_errors。
    let data_domain = ChannelState::data_domain();

    // Daemon auth arrives through the client handshake, so avoid platform keychains that may
    // require an interactive unlock prompt. Other headless modes still use secure storage for
    // persisted login and BYO provider credentials.
    if matches!(launch_mode, LaunchMode::RemoteServerDaemon { .. }) {
        warpui_extras::secure_storage::register_unavailable(ctx);
    } else {
        // Register an implementation of the secure storage service.
        cfg_if::cfg_if! {
            if #[cfg(feature = "integration_tests")] {
                warpui_extras::secure_storage::register_noop(&data_domain, ctx);
            } else if #[cfg(any(target_os = "linux", target_os = "freebsd"))] {
                warpui_extras::secure_storage::register_with_fallback(&data_domain, warp_core::paths::state_dir(), ctx)
            } else {
                warpui_extras::secure_storage::register(&data_domain, ctx);
            }
        }
    }

    ensure_warp_watch_roots_exist();
    ctx.add_singleton_model(WarpManagedPathsWatcher::new);

    ctx.add_singleton_model(WarpConfig::new);
    ctx.add_singleton_model(|_ctx| SettingsManager::default());

    let user_defaults_on_startup = settings::init(startup_toml_parse_error, ctx);
    ::asset_cache::set_client_builder(http_client::proxy::client_builder);
    timer.mark_interval_end("READ_USER_DEFAULTS_AND_INITIALIZE_SETTINGS");

    if FeatureFlag::UIZoom.is_enabled() {
        ctx.set_zoom_factor(WindowSettings::as_ref(ctx).zoom_level.as_zoom_factor());
    }

    // Extract API key from command line options, if applicable.
    let api_key = match launch_mode {
        LaunchMode::CommandLine { global_options, .. } => global_options.api_key.clone(),
        _ => None,
    };
    let api_key = if FeatureFlag::APIKeyAuthentication.is_enabled() {
        api_key
    } else {
        None
    };

    let auth_state = Arc::new(AuthState::initialize(ctx, api_key));
    timer.mark_interval_end("AUTH_MANAGER_SET_USER");

    let update_http_client = Arc::new(http_client::Client::new());

    // ZapNG:保留 AuthStateProvider singleton 仅用于遗留调用点读取本地占位用户态。
    ctx.add_singleton_model(|_ctx| AuthStateProvider::new(auth_state.clone()));

    // ZapNG Wave 3-1:AuthManager 已本地化为 stub,不再注入 server_api / auth_client。
    ctx.add_singleton_model(AuthManager::new);

    ctx.add_singleton_model(|_ctx| GPUState::new());

    PrivacySettings::register_singleton(ctx);

    // If any part of sqlite initialization fails, we just don't do session restoration (i.e.
    // feature degradation).
    let (sqlite_data, writer_handles) = persistence::initialize(ctx);
    timer.mark_interval_end("SQLITE_INITIALIZED");

    // The gist sync keeps its records through a connection of its own, beside the writer
    // thread's. Its path is set only once `persistence::initialize` has run the migrations,
    // so that the table it reads exists.
    zap_ng_ssh_manager::set_database_path(persistence::database_file_path());

    let persistence_writer = PersistenceWriter::new(writer_handles);

    let model_event_sender = persistence_writer.sender();

    let tips_handle = ctx.add_model(|_| user_defaults_on_startup.tips_data);
    let user_default_shell_unsupported_banner_model_handle =
        ctx.add_model(|_| user_defaults_on_startup.user_default_shell_unsupported_banner_state);
    // Extract the full-file parse error (if any) before the settings_file_error
    // value is moved below. Only FileParseFailed gates the broken-file guard
    // in `initialize_cloud_preferences_syncer`; InvalidSettings means TOML
    // parsed but individual values were wrong, which doesn't mean local
    // state is unusable.
    let startup_toml_parse_error_for_syncer = user_defaults_on_startup
        .settings_file_error
        .as_ref()
        .and_then(|err| match err {
            settings::SettingsFileError::FileParseFailed(msg) => Some(msg.clone()),
            settings::SettingsFileError::InvalidSettings(_) => None,
        });
    let settings_file_error = user_defaults_on_startup.settings_file_error;
    ctx.add_singleton_model(move |_ctx| {
        GlobalResourceHandlesProvider::new(GlobalResourceHandles {
            model_event_sender,
            tips_completed: tips_handle,
            user_default_shell_unsupported_banner_model_handle,
            settings_file_error,
        })
    });

    let (
        cloud_objects,
        cached_workspaces,
        current_workspace_uid,
        app_state,
        command_history,
        restored_user_profiles,
        time_of_next_force_object_refresh,
        object_actions,
        experiments,
        ai_queries,
        nld_prompts,
        multi_agent_conversations,
        persisted_projects,
        persisted_project_rules,
        persisted_ignored_suggestions,
        persisted_mcp_server_installations,
        mcp_servers_to_restore,
    ) = sqlite_data
        .map(|sqlite_data| {
            (
                sqlite_data.cloud_objects,
                sqlite_data.workspaces,
                sqlite_data.current_workspace_uid,
                sqlite_data.app_state,
                sqlite_data.command_history,
                sqlite_data.user_profiles,
                sqlite_data.time_of_next_force_object_refresh,
                sqlite_data.object_actions,
                sqlite_data.experiments,
                sqlite_data.ai_queries,
                sqlite_data.nld_prompts,
                sqlite_data.multi_agent_conversations,
                sqlite_data.projects,
                sqlite_data.project_rules,
                sqlite_data.ignored_suggestions,
                sqlite_data.mcp_server_installations,
                sqlite_data.mcp_servers_to_restore,
            )
        })
        .unwrap_or_else(|| {
            (
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
            )
        });

    // Initialize a global model to track server-side experiment state.
    // This depends on the [`GlobalResourceHandlesProvider`] and so it must
    // be initialized after it.
    ctx.add_singleton_model(|ctx| ServerExperiments::new_from_cache(experiments, ctx));

    ctx.add_singleton_model(AIRequestUsageModel::new);

    ctx.add_singleton_model(|_| UserWorkspaces::new(cached_workspaces, current_workspace_uid));

    // Initialize ApiKeyManager after UserWorkspaces so it can subscribe to workspace/settings changes
    ctx.add_singleton_model(|ctx| {
        #[cfg_attr(target_family = "wasm", allow(unused_mut))]
        let mut manager = ::ai::api_keys::ApiKeyManager::new(ctx);
        #[cfg(not(target_family = "wasm"))]
        manager.subscribe_to_settings_changes(ctx);
        manager
    });

    // 自定义 Agent Provider 的 API key 由独立单例存到 secure storage,
    // 与 ApiKeyManager (BYOK 转发给 warp-server) 解耦。
    ctx.add_singleton_model(crate::ai::agent_providers::AgentProviderSecrets::new);

    // Issue #72: 全局 HTTP 代理的 Basic Auth 密码走 OS 密钥库。
    // 注册后立即 reapply,让 settings::init 阶段以空串占位的全局 slot 被真实密码覆盖。
    ctx.add_singleton_model(crate::settings::network_secrets::ProxyCredentials::new);
    crate::settings::reapply_network_settings_preserving_password(ctx);
    // 订阅密码变更(UI 写入时),同步重推全局 slot。
    ctx.subscribe_to_model(
        &crate::settings::network_secrets::ProxyCredentials::handle(ctx),
        |_model, _event, ctx| {
            crate::settings::reapply_network_settings_preserving_password(ctx);
        },
    );

    // 云同步 Token 走 OS 密钥库，不落 TOML。
    ctx.add_singleton_model(crate::settings::CloudSyncTokenStore::new);

    cfg_if::cfg_if! {
        if #[cfg(feature = "crash_reporting")] {
            let is_crash_reporting_enabled = crash_reporting::init(ctx);
        } else {
            let is_crash_reporting_enabled = false;
        }
    }
    for err in pre_init_errors {
        log::error!("pre-init error: {err:#}");
    }
    timer.mark_interval_end("INIT_CRASH_REPORTING");

    if let LaunchMode::App { .. } = launch_mode {
        autoupdate::check_and_report_update_errors(ctx);
    }

    ctx.set_fallback_font_source_provider(|url| ::asset_cache::url_source(url));

    ctx.set_default_binding_validator(is_binding_cross_platform);

    if FeatureFlag::Autoupdate.is_enabled() && AppExecutionMode::as_ref(ctx).can_autoupdate() {
        // 原:同步调用 remove_old_executable() 清理上一次 auto-update 遗留的旧
        // 可执行文件。改:丢到 background_executor,跨平台路径当中只有 macOS
        // 实际要做事(Linux 是 noop),在 macOS 上也只是 fs::remove_dir_all,
        // 与主线程后续逻辑零依赖。失败原本就只是 log::error,后台跳不会丢信息。
        //
        // On macOS this deletes `Contents/MacOS/old` from inside the installed app
        // bundle, so it runs behind the same `can_autoupdate` guard as the rest of
        // the autoupdate machinery: an execution mode that never autoupdates must
        // not mutate that bundle. The bundled CLI runs the GUI executable from
        // inside `Warp.app`, so without this it would rewrite a bundle it does not
        // own. See APP-2946.
        ctx.background_executor()
            .spawn(async {
                if let Err(e) = autoupdate::remove_old_executable() {
                    report_error!(e.context("Failed to remove old executable"));
                }
            })
            .detach();
    }

    experiments::init(ctx);

    // Initialize timestamp for session id and last active event
    App::record_last_active_timestamp();

    ctx.add_singleton_model(|_| SettingsPaneManager::new());
    ctx.add_singleton_model(|_| AIFactManager::new());
    ctx.add_singleton_model(|_| ExecutionProfileEditorManager::default());
    ctx.add_singleton_model(|_| pricing::PricingInfoModel::new());
    ctx.add_singleton_model(|_| {
        ManagedSecretManager::new(
            Arc::new(local_managed_secrets::DisabledManagedSecretsClient),
            auth_state.clone(),
        )
    });

    #[cfg(target_os = "macos")]
    if launch_mode.is_gui() {
        AppearanceManager::as_ref(ctx).set_app_icon(ctx);
    }

    #[cfg(feature = "local_tty")]
    terminal::available_shells::register(ctx);

    // Add truly global actions that don't depend on the existence of any view here
    ctx.add_global_action("app:toggle_user_ps1", move |_args: &(), ctx| {
        SessionSettings::handle(ctx).update(ctx, |session_settings, ctx| {
            report_if_error!(session_settings.honor_ps1.toggle_and_save_value(ctx));
        });
    });
    ctx.add_global_action("app:toggle_copy_on_select", move |_args: &(), ctx| {
        SelectionSettings::handle(ctx).update(ctx, |selection_settings, ctx| {
            report_if_error!(selection_settings.copy_on_select.toggle_and_save_value(ctx));
        });
    });

    ctx.add_singleton_model(|_ctx| SyncedInputState::new());

    ctx.add_singleton_model(::remote_server::manager::RemoteServerManager::new);
    // ZapNG Wave 6-1:`remote_server::wire_auth_token_rotation(ctx)` 调用随
    // server API token rotation 事件 + `wire_auth_token_rotation` 函数本体一同物理删。
    #[cfg(not(target_family = "wasm"))]
    remote_server::wire_preference_forwarding(ctx);

    log::info!(
        "Starting warp with channel state {} and version {:?}",
        ChannelState::debug_str(),
        ChannelState::app_version()
    );

    // Teach our app that sometimes option means meta.
    ctx.set_event_munger(move |event, ctx| {
        let extra_meta_keys = *KeysSettings::as_ref(ctx).extra_meta_keys;
        apply_extra_meta_keys(event, extra_meta_keys);
        apply_scroll_multiplier(event, ctx);
        crate::terminal::input::observe_tab_key_event(event, ctx);
    });

    // Rewrite recognized Warp web URLs (sessions, Drive, settings, home) into local
    // intent URLs when possible so they open directly in the desktop app.
    ctx.set_before_open_url(|url_str, _ctx| {
        if let Ok(url) = Url::parse(url_str)
            && let Some(intent) = maybe_rewrite_web_url_to_intent(&url)
        {
            return intent.to_string();
        }
        url_str.to_owned()
    });

    ctx.set_a11y_verbosity(*AccessibilitySettings::as_ref(ctx).a11y_verbosity);

    #[cfg(enable_crash_recovery)]
    ctx.on_draw_frame_error(|ctx, window_id| {
        crash_recovery::CrashRecovery::handle(ctx).update(ctx, |crash_recovery, _ctx| {
            crash_recovery.on_draw_frame_error(window_id);
        });
    });

    let user_is_logged_in = auth_state.is_logged_in();

    if user_is_logged_in {
        // ZapNG 本地 auth facade 在 `AuthState::initialize` 时已把身份快照装载完毕。
        // 启动阶段不再额外触发一次云端 token refresh / auth refresh。

        // Set the first frame callback to record the app's startup time.
        // This is only sent for logged-in users so that new users don't skew performance metrics.
        let is_screen_reader_enabled = ctx.is_screen_reader_enabled();
        let from_relaunch = launch_mode.args().finish_update;
        ctx.on_first_frame_drawn(move |ctx| {
            let timing_data = IntervalTimer::handle(ctx).update(ctx, |timer, _| {
                timer.mark_interval_end("FIRST_FRAME_DRAWN");
                // 本地调优出口:WARP_STARTUP_TRACE=1 时把完整启动时序表打到 stderr。
                // 不影响遥测逻辑,仅为开发者使用。
                timer.print_trace_to_stderr_if_enabled();
                timer.compute_stats()
            });
            let event = TelemetryEvent::AppStartup(AppStartupInfo {
                is_session_restoration_on: user_defaults_on_startup.should_restore_session,
                is_screen_reader_enabled,
                from_relaunch,
                is_crash_reporting_enabled,
                timing_data,
            });

            GPUState::handle(ctx).update(ctx, |gpu_state, ctx| {
                gpu_state
                    .set_has_lower_power_gpu(warpui::rendering::is_low_power_gpu_available(), ctx);
            });

            for window_id in ctx.window_ids().collect_vec() {
                SettingsPaneManager::handle(ctx)
                    .read(ctx, |model, _| model.settings_view(window_id))
                    .update(ctx, |settings, ctx| {
                        settings.refresh_preferred_graphics_backend_dropdown(ctx);
                    })
            }

            send_telemetry_from_app_ctx!(event, ctx);
        });

        #[cfg(enable_crash_recovery)]
        ctx.on_frame_drawn(|ctx, window_id| {
            crash_recovery::CrashRecovery::handle(ctx).update(ctx, |crash_recovery, ctx| {
                crash_recovery.on_frame_drawn(window_id, ctx);
            });
        })
    } else {
        // If the app was opened while logged out, record an event for measuring new users.
        // This is sent immediately in case they quit the app on the signup screen.
        send_telemetry_sync_from_app_ctx!(TelemetryEvent::LoggedOutStartup, ctx);
        // 未登录用户也需要能查看启动时序(BYOP 场景占多数),在首帧后
        // 打一次 WARP_STARTUP_TRACE 表。不发任何遥测,不影响逻辑。
        ctx.on_first_frame_drawn(move |ctx| {
            IntervalTimer::handle(ctx).update(ctx, |timer, _| {
                timer.mark_interval_end("FIRST_FRAME_DRAWN");
                timer.print_trace_to_stderr_if_enabled();
            });
        });
    }

    #[cfg(not(target_family = "wasm"))]
    {
        ctx.add_singleton_model(DirectoryWatcher::new);
        // Register the skill provider directories as force-included paths so
        // the gitignore-pruning watch descend filter still watches gitignored
        // skill directories (e.g. `.agents/skills`) for `Repository`
        // subscribers (LSP, MCP). Registered before any repository begins
        // watching so it gates descent on the very first registration.
        DirectoryWatcher::handle(ctx).update(ctx, |watcher, _| {
            watcher.register_force_included_paths(
                ::ai::skills::SKILL_PROVIDER_DEFINITIONS
                    .iter()
                    .map(|provider| provider.skills_path.clone()),
            );
        });
        ctx.add_singleton_model(|_| DetectedRepositories::default());
        if let Some(home_dir) = dirs::home_dir() {
            ctx.add_singleton_model(|ctx| HomeDirectoryWatcher::new(home_dir, ctx));
        } else {
            log::info!("Home directory not found; skipping HomeDirectoryWatcher registration");
        }
    }

    #[cfg(feature = "local_fs")]
    {
        let imported_config_model = ctx.add_singleton_model(ImportedConfigModel::new);

        if ChannelState::channel() != warp_core::channel::Channel::Integration {
            imported_config_model.update(ctx, |model, ctx| {
                model.search_for_settings_to_import(ctx);
            });
        }

        let emit_incremental_updates = matches!(launch_mode, LaunchMode::RemoteServerDaemon { .. });
        ctx.add_singleton_model(|ctx| {
            let model = if emit_incremental_updates {
                RepoMetadataModel::new_with_incremental_updates(ctx)
            } else {
                RepoMetadataModel::new(ctx)
            };
            model.register_force_included_paths(
                ::ai::skills::SKILL_PROVIDER_DEFINITIONS
                    .iter()
                    .map(|provider| provider.skills_path.clone()),
                ctx,
            );
            model.set_project_skill_provider_paths(
                ::ai::skills::SKILL_PROVIDER_DEFINITIONS
                    .iter()
                    .map(|provider| provider.skills_path.clone()),
                ctx,
            );

            // Subscribe to RemoteServerManager push events so that remote repo
            // metadata snapshots and incremental updates populate the remote
            // sub-model and trigger RepoMetadataEvent emissions.
            {
                use ::remote_server::manager::{RemoteServerManager, RemoteServerManagerEvent};
                let mgr = RemoteServerManager::handle(ctx);
                ctx.subscribe_to_model(&mgr, |me, _, event, ctx| match event {
                    RemoteServerManagerEvent::RepoMetadataSnapshot { host_id, update } => {
                        me.insert_remote_snapshot(host_id.clone(), update, ctx);
                    }
                    RemoteServerManagerEvent::RepoMetadataUpdated { host_id, update } => {
                        me.apply_remote_incremental_update(host_id, update, ctx);
                    }
                    RemoteServerManagerEvent::RepoMetadataDirectoryLoaded {
                        host_id,
                        dir_path,
                        update,
                    } => {
                        me.apply_remote_directory_listing(host_id, dir_path, update, ctx);
                    }
                    RemoteServerManagerEvent::HostDisconnected { host_id } => {
                        me.remove_remote_repositories_for_host(host_id, ctx);
                    }
                    _ => {}
                });
            }

            model
        });
    }

    ctx.add_singleton_model(|_| GitRepoModels::new());

    ctx.add_singleton_model(|ctx| {
        ProjectManagementModel::new(persisted_projects, persistence_writer.sender(), ctx)
    });

    ctx.add_singleton_model(move |_| History::new(command_history));

    ctx.add_singleton_model(CustomSecretRegexUpdater::new);

    // Register initial keybindings prior to creating menus
    ai::init(ctx);
    app_services::init(ctx);
    // // TODO: Temporarily disabling keybindings for WASM builds. Will be implemented in future WASM support.
    #[cfg(not(target_family = "wasm"))]
    code::editor::find::view::init(ctx);
    workspace::init(ctx);
    pane_group::init(ctx);
    terminal::init(ctx);
    input::init(ctx);
    editor::init(ctx);
    onboarding::set_localizer(|key| crate::i18n::t_or(key, key));
    onboarding::init(ctx);
    menu::init(ctx);
    tips::tip_view::init(ctx);
    launch_configs::init(ctx);
    workflows::init(ctx);
    notifications::init(ctx);
    themes::theme_chooser::init(ctx);
    themes::theme_creator_modal::init(ctx);
    themes::theme_deletion_modal::init(ctx);
    root_view::init(ctx);
    voltron::init(ctx);
    auth::init(ctx);
    crate::view_components::find::init(ctx);
    prompt::editor_modal::init(ctx);
    ai::blocklist::agent_view::editor::init(ctx);
    undo_close::init(ctx);
    tab_configs::new_worktree_modal::init(ctx);
    tab_configs::params_modal::init(ctx);
    ai::blocklist::init(ctx);
    ai::blocklist::block::status_bar::init(ctx);
    drive::index::init(ctx);
    ai_assistant::panel::init(ctx);
    // ZapNG Wave 7-2:`settings_view::update_environment_form::init` 随 cloud ambient agent
    // 主体子系统物理删。
    env_vars::env_var_collection_block::init(ctx);
    context_chips::display_menu::init(ctx);
    context_chips::node_version_popup::init(ctx);
    env_vars::view::env_var_collection::init(ctx);
    ai::agent::todos::popup::init(ctx);
    coding_entrypoints::project_buttons::init(ctx);
    if FeatureFlag::CodeReviewSaveChanges.is_enabled() {
        code_review::init(ctx);
    }

    timer.mark_interval_end("SUBSYSTEM_INITS_DONE");

    // 注册 CLI agent 安装状态 model（后台异步扫描 PATH，完成后自动同步 per-agent 设置）
    ctx.add_singleton_model(crate::terminal::cli_agent::CLIAgentInstallModel::new);

    let display_count = ctx.windows().display_count();
    ctx.add_singleton_model(|_| DisplayCount(display_count));

    ctx.add_singleton_model(|_| RelaunchModel::new());
    ctx.add_singleton_model(|_| ChangelogModel::new(update_http_client.clone()));
    ctx.add_singleton_model(|_| GitHubAuthNotifier::new());
    ctx.add_singleton_model(|_| NetworkStatus::new());
    ctx.add_singleton_model(add_on_components::AddOnComponents::new);
    ctx.add_singleton_model(|_| SystemStats::new());
    ctx.add_singleton_model(|_| KeybindingChangedNotifier::new());
    ctx.add_singleton_model(crate::ssh_profiles::SshProfiles::new);
    ctx.add_singleton_model(crate::ssh_profiles::SshAskpass::new);
    ctx.add_singleton_model(crate::ssh_profiles::SshSessions::new);
    ctx.add_singleton_model(crate::ssh_profiles::PortForwards::new);
    ctx.add_singleton_model(crate::ssh_profiles::ZmxSessions::new);
    ctx.add_singleton_model(|_| TabShortcutModifierState::new());
    ctx.add_singleton_model(|_| search::command_palette::SelectedItems::new());
    ctx.add_singleton_model(FileSearchModel::new);
    ctx.add_singleton_model(|_| VimRegisters::new());
    ctx.add_singleton_model(UndoCloseStack::new);
    ctx.add_singleton_model(|_| ToastStack);
    #[cfg(all(feature = "local_fs", not(target_family = "wasm")))]
    ctx.add_singleton_model(|_| plugins::PluginRuns::default());
    ctx.add_singleton_model(|_| GlobalCodeReviewModel);
    ctx.add_singleton_model(workspace::OneTimeModalModel::new);
    ctx.add_singleton_model(
        workspace::bonus_grant_notification_model::BonusGrantNotificationModel::new,
    );
    #[cfg(feature = "local_fs")]
    ctx.add_singleton_model(FileModel::new);
    ctx.add_singleton_model(|ctx| {
        let model = GlobalBufferModel::new(ctx);
        // 客户端 app:订阅 RemoteServerManager 的 buffer push 事件。daemon 不做
        // 这一步(daemon 是 buffer 的服务端),所以这段不能放进
        // GlobalBufferModel::new。RemoteServerManager 已在前面注册过。
        #[cfg(feature = "local_tty")]
        if FeatureFlag::SshRemoteServer.is_enabled()
            && !matches!(launch_mode, LaunchMode::RemoteServerDaemon { .. })
        {
            GlobalBufferModel::subscribe_to_remote_server_manager(ctx);
        }
        model
    });
    #[cfg(feature = "voice_input")]
    ctx.add_singleton_model(voice_input::VoiceInput::new);
    ctx.add_singleton_model(|_| {
        // ZapNG(本地化,Phase 4):原默认注入 `ServerVoiceTranscriber` 走云端 Wispr STT。
        // 本地化场景下云端语音转写不可用,改为 `disabled()` 让上层 `transcriber()` 返 None,
        // 语音输入 UI 变为只采集不转写(后续接入本地 STT 补上)。
        VoiceTranscriber::disabled()
    });

    timer.mark_interval_end("CORE_SINGLETONS_REGISTERED");

    let notebooks = cloud_objects
        .iter()
        .filter_map(|object| {
            let notebook: Option<&CloudNotebook> = object.into();
            notebook
        })
        .cloned()
        .collect::<Vec<_>>();

    let cloud_model = ctx.add_singleton_model(|_ctx| {
        CloudModel::new(
            persistence_writer.sender(),
            cloud_objects,
            time_of_next_force_object_refresh,
        )
    });

    // ZapNG(Wave 4):SyncQueue 整删后,不再有 `unsynced_actions` /
    // `objects_with_pending_changes` 跟踪;本地写入即“完成”。
    let _ = (&cloud_model, &object_actions);
    // 保留 `CloudObjectTypeAndId` import 供同 crate 其他模块按 `crate::` 路径访问。
    let _: Option<CloudObjectTypeAndId> = None;

    timer.mark_interval_end("CLOUD_MODEL_INITIALIZED");

    {
        let conversations = &multi_agent_conversations;
        ctx.add_singleton_model(move |_| {
            // Only wire NLD prompt history when the feature is enabled; disabled
            // (stable/preview) builds skip this so they don't retain the prompt snapshot.
            let nld_prompts = if FeatureFlag::NldPromptHistoryMatch.is_enabled() {
                nld_prompts
            } else {
                Vec::new()
            };
            BlocklistAIHistoryModel::new(ai_queries, nld_prompts, conversations)
        });
    }
    ctx.add_singleton_model(|_| RestoredAgentConversations::new());
    // Per-conversation queued prompts. Registered after the history model
    // since it subscribes to history events for cleanup.
    ctx.add_singleton_model(ai::blocklist::QueuedQueryModel::new);
    ctx.add_singleton_model(|_| ai::agent_harness::AgentHarnessModel::new());
    ctx.add_singleton_model(|_| CLIAgentSessionsModel::new());
    ctx.add_singleton_model(BlocklistAIPermissions::new);
    // The hook runtime reads the registry handle, so the registry is registered first.
    ctx.add_singleton_model(|_| HookRegistry::new());
    ctx.add_singleton_model(|ctx| {
        HookRuntime::new(Arc::new(UnavailableRunner), Arc::new(LogOnlyMessenger), ctx)
    });
    // 通知中心单例 model:必须排在 BlocklistAIHistoryModel
    // 和 CLIAgentSessionsModel 之后注册,因为构造时会订阅这两个 model。
    ctx.add_singleton_model(crate::notifications::model::NotificationsModel::new);

    ctx.add_singleton_model(|_| UserProfiles::new(restored_user_profiles));

    ctx.add_singleton_model(|_| ObjectActions::new(object_actions));

    ctx.add_singleton_model(|_| AudibleBell::new());

    // Drive sync through the user's own storage. The three models are always registered with
    // no client, so startup never waits for the store; when the setting is on,
    // `DriveSyncStartup` opens it in the background and hands it to all three through the same
    // path the settings page uses when the switch is turned on.
    ctx.add_singleton_model(|ctx| SyncQueue::new_optional(Vec::new(), None, ctx));
    let update_manager_sender = persistence_writer.sender();
    ctx.add_singleton_model(move |ctx| UpdateManager::new(update_manager_sender, None, ctx));
    ctx.add_singleton_model(|ctx| Listener::new_optional(None, ctx));
    ctx.add_singleton_model(crate::zap_ng_drive_sync::DriveSyncStartup::new);

    let toml_file_path = settings::user_preferences_toml_file_path();
    // ZapNG(本地化,Phase 5):`CloudPreferencesSyncer` 已物理删除。原同步器负责本地
    // settings.toml 与云端 preferences 双向同步,本地化场景下只保留本地 toml 加载。
    let _ = toml_file_path;
    let _ = startup_toml_parse_error_for_syncer;
    PrivacySettings::handle(ctx).update(ctx, PrivacySettings::update_superseded_default_regexes);

    // LogManager must be registered before any subsystem (e.g. MCP, LSP) that creates file-based loggers.
    ctx.add_singleton_model(|_| simple_logger::manager::LogManager::new());

    let running_mcp_servers = app_state
        .as_ref()
        .map(|app_state| app_state.running_mcp_servers.as_slice())
        .unwrap_or(&[]);

    // FileMCPWatcher must be registered before FileBasedMCPManager, which subscribes to it.
    ctx.add_singleton_model(FileMCPWatcher::new);
    ctx.add_singleton_model(FileBasedMCPManager::new);

    // TemplatableMCPServerManager must be registered after UpdateManager and MCPServerManager so it can migrate legacy MCPs on start up
    // It should also be registered after FileBasedMCPManager so it can receive file-based server updates.
    ctx.add_singleton_model(|ctx| {
        TemplatableMCPServerManager::new(
            persisted_mcp_server_installations,
            mcp_servers_to_restore,
            running_mcp_servers,
            ctx,
        )
    });

    // MCPGalleryManager subscribes to UpdateManager so that it can be notified when gallery items are updated locally.
    // The registration of this singleton must be after UpdateManager is registered.
    ctx.add_singleton_model(MCPGalleryManager::new);

    // SkillManager is used to cache SKILL.md files for all active terminal views and their working directories
    ctx.add_singleton_model(SkillManager::new);

    // CloudViewModel subscribes to UpdateManager so that it can be notified when objects are
    // created or mutated in the local object store.
    ctx.add_singleton_model(CloudViewModel::new);

    // AIDocumentModel subscribes to UpdateManager so that it can be notified when notebooks are created locally.
    ctx.add_singleton_model(AIDocumentModel::new);

    // AgentConversationsModel subscribes to UpdateManager events that still flow through the local updater.
    ctx.add_singleton_model(AgentConversationsModel::new);

    // ByoLlmAuthBannerSessionState tracks dismissal of the BYO LLM auth banner (e.g., AWS Bedrock login).
    ctx.add_singleton_model(ByoLlmAuthBannerSessionState::new);

    ctx.add_singleton_model(ExportManager::new);
    ctx.add_singleton_model(|ctx| NotebookManager::new(notebooks, ctx));
    ctx.add_singleton_model(|_| CodeManager::default());
    ctx.add_singleton_model(|_| OpenedFilesModel::new());
    ctx.add_singleton_model(NotebookKeybindings::new);
    ctx.add_singleton_model(TerminalKeybindings::new);
    ctx.add_singleton_model(|_| ActiveSession::default());
    // ZapNG(本地化,Phase 2d-4a-1):原 `Listener` singleton 负责云端 cloud_objects RTC WebSocket,
    // 2b-1 后 `start_listener` 已是 no-op,本班整个文件与 singleton 注入一起物理删除。

    #[cfg(feature = "local_tty")]
    {
        ctx.add_singleton_model(LocalShellState::new);
        ctx.add_singleton_model(system::SystemInfo::new);
        // Hook processes want the login shell's PATH, so the runner is installed once
        // `LocalShellState` is available to capture it.
        HookRuntime::install_command_runner(ctx);
    }

    // Add a singleton model that holds the current prompt configuration.
    ctx.add_singleton_model(Prompt::new);

    // Add a singleton model for resizable modals whose size should be persisted through restarts.
    ctx.add_singleton_model(|_| ResizableData::default());

    ctx.add_singleton_model(EnvVarCollectionManager::new);
    ctx.add_singleton_model(WorkflowManager::new);

    AutoupdateState::register(ctx, update_http_client.clone());

    ctx.add_singleton_model(LocalWorkflows::new);

    ctx.add_singleton_model(LLMPreferences::new);

    let tip_model_handle = ctx.add_singleton_model(|ctx| {
        ai::agent_tips::AITipModel::<ai::AgentTip>::new_for_agent_tips(ctx)
    });
    {
        // Rebuild the tip pool when AI settings change so tips whose applicability
        // depends on AI settings appear/disappear without waiting for the next cooldown cycle.
        let tip_model_handle_for_ai = tip_model_handle.clone();
        ctx.subscribe_to_model(&AISettings::handle(ctx), move |_, _, ctx| {
            tip_model_handle_for_ai.update(ctx, |model, ctx| {
                model.revalidate_tips(ctx);
            });
        });
        // Also revalidate when workspace/team data changes (e.g. voice toggled at
        // the org level). Billing metadata — including `warp_ai_policy.is_voice_enabled`
        // — lives inside the team data, so `TeamsChanged` covers all policy updates.
        let tip_model_handle_for_teams = tip_model_handle.clone();
        ctx.subscribe_to_model(&UserWorkspaces::handle(ctx), move |_, event, ctx| {
            if matches!(event, UserWorkspacesEvent::TeamsChanged) {
                tip_model_handle_for_teams.update(ctx, |model, ctx| {
                    model.revalidate_tips(ctx);
                });
            }
        });
        // Revalidate when any keybinding changes so tips with `<keybinding>`
        // placeholders are hidden/shown when the referenced binding is cleared
        // or reassigned.
        ctx.subscribe_to_model(&KeybindingChangedNotifier::handle(ctx), move |_, _, ctx| {
            tip_model_handle.update(ctx, |model, ctx| {
                model.revalidate_tips(ctx);
            });
        });
    }

    timer.mark_interval_end("SINGLETON_MODELS_REGISTERED");

    ctx.add_singleton_model(move |_| timer);

    ctx.add_singleton_model(|ctx| AIExecutionProfilesModel::new(launch_mode, ctx));

    ctx.add_singleton_model(DefaultTerminal::new);

    ctx.add_singleton_model(|ctx| {
        ProjectContextModel::new_from_persisted(
            persisted_project_rules,
            read_project_rule_contents,
            ctx,
        )
    });

    // Index global rules (e.g. ~/.agents/AGENTS.md) on a background task so
    // they are available to subsequent agent queries.
    ProjectContextModel::handle(ctx).update(ctx, |me, ctx| me.index_global_rules(ctx));
    #[cfg(all(not(target_family = "wasm"), feature = "local_fs"))]
    {
        ctx.add_singleton_model(ai::remote_agent_context::RemoteAgentContext::new);
    }

    ctx.add_singleton_model(|ctx| {
        crate::ai::project_rules_persister::ProjectRulesPersister::new(
            persistence_writer.sender(),
            ctx,
        )
    });
    ctx.add_singleton_model(move |_| persistence_writer);

    ctx.add_singleton_model(input_classifier::InputClassifierModel::new);

    ctx.add_singleton_model(move |_| IgnoredSuggestionsModel::new(persisted_ignored_suggestions));

    // Subscribe WorkflowAliases to the UpdateManager so that it can be notified when objects are
    // trashed.
    WorkflowAliases::handle(ctx).update(ctx, |aliases, ctx| {
        aliases.connect(ctx);
    });

    // When running natively, add the http server singleton to the application.
    #[cfg(not(target_family = "wasm"))]
    if launch_mode.should_start_local_http_server() {
        ctx.add_singleton_model(move |ctx| {
            let routers = vec![
                app_installation_detection::make_router(),
                profiling::make_router(),
            ];
            http_server::HttpServer::new(routers, ctx)
        });
    }
    #[cfg(not(target_family = "wasm"))]
    if matches!(
        launch_mode,
        LaunchMode::App { .. } | LaunchMode::Test { .. }
    ) && FeatureFlag::WarpControlCli.is_enabled()
    {
        ctx.add_singleton_model(local_control::LocalControlBridge::new);
        ctx.add_singleton_model(local_control::LocalControlServer::new);
    }

    app_state
}

pub(crate) fn app_callbacks(is_integration_test: bool) -> warpui::platform::AppCallbacks {
    warpui::platform::AppCallbacks {
        on_internet_reachability_changed: Some(Box::new(move |reachable, ctx| {
            NetworkStatus::handle(ctx)
                .update(ctx, move |me, ctx| me.reachability_changed(reachable, ctx));
        })),
        on_become_active: None,
        on_screen_changed: Some(Box::new(move |ctx| {
            ctx.dispatch_global_action(
                "root_view:move_quake_mode_window_from_screen_change",
                &KeysSettings::as_ref(ctx)
                    .quake_mode_settings
                    .value()
                    .clone(),
            );

            let new_display_count = ctx.windows().display_count();
            DisplayCount::handle(ctx).update(ctx, |display_count, ctx| {
                display_count.0 = new_display_count;
                ctx.notify();
            });
        })),
        on_cpu_awakened: Some(Box::new(move |ctx| {
            SystemStats::handle(ctx).update(ctx, move |system, ctx| {
                log::info!("System has returned from sleep");
                system.dispatch_cpu_was_awakened(ctx);
            });
        })),
        on_cpu_will_sleep: Some(Box::new(move |ctx| {
            SystemStats::handle(ctx).update(ctx, move |system, ctx| {
                log::info!("System is going to sleep...");
                system.dispatch_cpu_will_sleep(ctx);
            });
        })),
        on_resigned_active: Some(Box::new(move |ctx| {
            let active_window_id = ctx.windows().active_window();
            let update_quake_mode_arg = UpdateQuakeModeEventArg { active_window_id };

            #[cfg(feature = "voice_input")]
            {
                if let voice_input::VoiceInputState::Listening { enabled_from, .. } =
                    voice_input::VoiceInput::as_ref(ctx).state()
                {
                    // Abort the voice input if it's toggled from a key press, as we cannot listen to key events
                    // if the user is focused on a different app - we could miss the release of the key.
                    if matches!(
                        *enabled_from,
                        voice_input::VoiceInputToggledFrom::Key { .. }
                    ) {
                        ctx.dispatch_global_action("root_view:abort_voice_input", &());
                    }
                }
            }
            ctx.dispatch_global_action("root_view:update_quake_mode_state", &update_quake_mode_arg);
        })),
        on_will_terminate: Some(Box::new(move |ctx| {
            NotebookManager::handle(ctx).update(ctx, |manager, ctx| {
                // Notebooks are only saved periodically, so ensure that any pending changes have
                // been sent to the writer thread before terminating.
                manager.close_notebooks(ctx);
            });

            PersistenceWriter::handle(ctx).update(ctx, |writer, _ctx| {
                writer.terminate();
            });

            // The program's port forwards end with it; they stay listed, to be started again.
            crate::ssh_profiles::PortForwards::handle(ctx).update(ctx, |forwards, _| {
                forwards.stop_all_for_quit();
            });
            crate::ssh_profiles::SshSessions::handle(ctx).update(ctx, |sessions, _| {
                sessions.end_own_connections_for_quit();
            });
            crate::ssh_profiles::SshAskpass::handle(ctx).update(ctx, |askpass, _| {
                askpass.remove_socket_for_quit();
            });

            // We want to tear down the terminal server before relaunching for
            // autoupdate, to ensure we're not running any extra Warp processes
            // when we bring up the new process.  Additionally, this must occur
            // after terminating the persistence writer, so we don't keep track
            // of the fact that the shell sessions terminated.
            #[cfg(feature = "local_tty")]
            warp_terminal::local_tty::spawner::PtySpawner::handle(ctx).update(
                ctx,
                |pty_spawner, _| {
                    pty_spawner.prepare_for_app_termination();
                },
            );

            // Tear down app services before spawning the new process, to
            // ensure that the new process doesn't find the old process while
            // attempting to enforce our single-instance policy on Linux.
            app_services::teardown(ctx);
            autoupdate::spawn_child_if_necessary(ctx);

            // Tear down any application profilers that are running, writing
            // results to disk.
            profiling::teardown();

            #[cfg(enable_crash_recovery)]
            crash_recovery::CrashRecovery::handle(ctx).update(ctx, |crash_recovery, _ctx| {
                crash_recovery.teardown();
            });

            // Tear down crash reporting as the last thing we do before the application
            // terminates.
            #[cfg(feature = "crash_reporting")]
            crash_reporting::uninit_crash_reporting();
        })),
        on_should_close_window: Some(Box::new(move |window_id, ctx| {
            let general_settings = GeneralSettings::as_ref(ctx);
            // On Linux, if we're about to close the final window, we should quit the app instead.
            // On Mac, we do this conditionally based on a user setting.
            let quit_on_last_window_closed = cfg!(any(target_os = "linux", target_os = "freebsd"))
                || *general_settings.quit_on_last_window_closed;
            if ctx.window_ids().count() == 1 && quit_on_last_window_closed {
                log::info!("No windows left, terminating app");
                ctx.terminate_app(TerminationMode::Cancellable, None);
                return ApproveTerminateResult::Cancel;
            }

            let summary = UnsavedStateSummary::for_window(window_id, ctx);

            send_telemetry_from_app_ctx!(
                TelemetryEvent::UserInitiatedClose {
                    initiated_on: CloseTarget::Window,
                },
                ctx
            );

            // Don't show dialog on integration test. Machine can't press buttons.
            if !is_integration_test && summary.save_unsaved_code_and_should_warn(ctx) {
                let shown = summary
                    .dialog()
                    .on_confirm(move |ctx| {
                        ctx.windows()
                            .close_window(window_id, TerminationMode::ForceTerminate);
                    })
                    .on_cancel(move |ctx| {
                        on_close_window_cancelled(window_id, false, ctx);
                    })
                    .on_show_processes(move |ctx| {
                        on_close_window_cancelled(window_id, true, ctx);
                    })
                    .show(ctx);
                if shown {
                    ApproveTerminateResult::Cancel
                } else {
                    ApproveTerminateResult::Terminate
                }
            } else {
                ApproveTerminateResult::Terminate
            }
        })),
        on_should_terminate_app: Some(Box::new(move |source, ctx| {
            // Never interrupt a system-initiated termination (logout / restart /
            // scheduled OS update): both cancel paths below return
            // `ApproveTerminateResult::Cancel`, which macOS interprets as Warp
            // refusing to quit. That can abort a scheduled OS update while the
            // quit-warning modal has no visible window to attach to, leaving
            // Warp waiting on a prompt nobody can see (#12441). Skipping
            // `apply_pending_update` here doesn't lose the update: the next
            // update check re-detects it (autoupdate state isn't persisted
            // across restarts, so the artifact may be re-downloaded).
            if source == TerminationRequestSource::System {
                return ApproveTerminateResult::Terminate;
            }

            send_telemetry_from_app_ctx!(
                TelemetryEvent::UserInitiatedClose {
                    initiated_on: CloseTarget::App,
                },
                ctx
            );

            // If there's a pending autoupdate, apply that before showing the unsaved changes
            // dialog. We apply the update first so that the dialog can force-terminate.
            let applying_update = autoupdate::apply_pending_update(ctx, |ctx| {
                // Once the deferred update is applied, re-terminate the app. This termination is
                // cancellable so that we still show the unsaved changes dialog.
                log::info!("Deferred autoupdate applied, terminating app");
                ctx.terminate_app(TerminationMode::Cancellable, None);
            });
            if applying_update {
                return ApproveTerminateResult::Cancel;
            }

            let summary = UnsavedStateSummary::for_app(ctx);
            // Don't show dialog on integration test. Machine can't press buttons.
            if !is_integration_test && summary.save_unsaved_code_and_should_warn(ctx) {
                let shown = summary
                    .dialog()
                    .on_confirm(|ctx| ctx.terminate_app(TerminationMode::ForceTerminate, None))
                    .on_show_processes(|ctx| on_close_app_cancelled(true, ctx))
                    .on_cancel(|ctx| on_close_app_cancelled(false, ctx))
                    .show(ctx);
                if shown {
                    return ApproveTerminateResult::Cancel;
                }
            }

            ApproveTerminateResult::Terminate
        })),
        on_disable_warning_modal: Some(Box::new(move |ctx| {
            GeneralSettings::handle(ctx).update(ctx, |general_settings, ctx| {
                report_if_error!(
                    general_settings
                        .show_warning_before_quitting
                        .toggle_and_save_value(ctx)
                );
            });
            send_telemetry_from_app_ctx!(TelemetryEvent::QuitModalDisabled, ctx);
        })),
        on_notification_clicked: Some(Box::new(move |notification_response, ctx| {
            if let Some(notification_data) = notification_response.data() {
                let context: serde_json::Result<NotificationContext> =
                    serde_json::from_str(notification_data);
                if let Ok(NotificationContext::BlockOrigin {
                    window_id,
                    pane_group_id,
                    pane_id,
                }) = context
                {
                    // Ensure the window ID exists, if so dispatch an action to focus
                    // the correct pane.
                    if ctx.window_ids().contains(&window_id)
                        && let Some(root_view_id) = ctx.root_view_id(window_id)
                    {
                        ctx.dispatch_action(
                            window_id,
                            &[root_view_id],
                            "root_view:handle_notification_click",
                            &PaneViewLocator {
                                pane_group_id,
                                pane_id,
                            },
                            log::Level::Info,
                        );
                    }
                }
            }
        })),
        on_new_window_requested: Some(Box::new(move |ctx| {
            // This one is called when the app is requested to open a new window,
            // e.g. clicking on the Dock icon. It is NOT called from the New Window
            // menu item.
            App::record_last_active_timestamp();
            ctx.dispatch_global_action("root_view:open_new", &());
            ctx.dispatch_global_action("workspace:save_app", &());
        })),
        on_open_urls: Some(Box::new(move |urls, ctx| {
            for url in &urls {
                let parsed_url = Url::parse(url);
                match parsed_url {
                    Ok(url) => uri::handle_incoming_uri(&url, ctx),
                    Err(e) => log::warn!("Unable to parse received url: {e}"),
                }
            }
        })),
        on_os_appearance_changed: Some(Box::new(move |ctx| {
            AppearanceManager::handle(ctx).update(ctx, |appearance_manager, ctx| {
                appearance_manager.refresh_theme_state(ctx);
            });
        })),
        on_active_window_changed: Some(Box::new(move |ctx| {
            let windowing_model = ctx.windows();
            let active_window_id = windowing_model.active_window();
            let key_window_is_modal_panel = windowing_model.key_window_is_modal_panel();

            if !key_window_is_modal_panel {
                let update_quake_mode_arg = UpdateQuakeModeEventArg { active_window_id };
                ctx.dispatch_global_action(
                    "root_view:update_quake_mode_state",
                    &update_quake_mode_arg,
                );
            }

            if let Some(active_window_id) = active_window_id {
                OneTimeModalModel::handle(ctx).update(ctx, |model, ctx| {
                    model.update_target_window_id(active_window_id, ctx);
                });
            }

            ctx.dispatch_global_action("workspace:save_app", &());
        })),
        on_window_will_close: Some(Box::new(move |closed_window_data, ctx| {
            if ctx.windows().stage() == ApplicationStage::Terminating {
                return;
            }

            if let Some(window_data) = closed_window_data {
                UndoCloseStack::handle(ctx).update(ctx, |stack, ctx| {
                    stack.handle_window_closed(window_data, ctx);
                });
            }
            ctx.dispatch_global_action("workspace:save_app", &());
        })),
        on_window_moved: Some(Box::new(move |ctx| {
            // 启动期 winit 会连续触发若干次 move/resize,这阶段的 save_app 没有意义且拖慢启动
            if ctx.windows().stage() == ApplicationStage::Starting {
                return;
            }
            ctx.dispatch_global_action("workspace:save_app", &());
        })),
        on_window_resized: Some(Box::new(move |ctx| {
            if ctx.windows().stage() == ApplicationStage::Starting {
                return;
            }
            ctx.dispatch_global_action("workspace:save_app", &());
        })),
        ..Default::default()
    }
}

/// Focuses the active window or if there isn't one then a window with a running process
/// and then shows the native modal.
fn focus_running_window_and_show_native_modal(
    sessions_summary: RunningSessionSummary,
    dialog_with_callbacks: AlertDialogWithCallbacks<AppModalCallback>,
    ctx: &mut AppContext,
) {
    let windowing_model = ctx.windows();
    let active_window_id = windowing_model.active_window();
    // Show the nav palette in the active window. If there is no active window,
    // arbitrarily pick one of the windows having a running process.
    let window_id_to_focus = active_window_id.unwrap_or_else(|| {
        *sessions_summary
            .windows_running()
            .iter()
            .next()
            .expect("already checked len > 0")
    });
    ctx.windows().show_window_and_focus_app(window_id_to_focus);
    if let Some(workspaces) = ctx.views_of_type::<Workspace>(window_id_to_focus)
        && let Some(handle) = workspaces.first()
    {
        handle.update(ctx, |view, ctx| {
            view.show_native_modal(dialog_with_callbacks, ctx);
        });
    }
}

fn on_close_app_cancelled(open_navigation_palette: bool, ctx: &mut AppContext) {
    autoupdate::cancel_relaunch(ctx);

    send_telemetry_from_app_ctx!(
        TelemetryEvent::QuitModalCancel {
            nav_palette: open_navigation_palette,
            modal_for: CloseTarget::App,
        },
        ctx
    );

    let sessions = SessionNavigationData::all_sessions(ctx).collect_vec();
    let sessions_summary = RunningSessionSummary::new(&sessions);

    // If open_navigation_palette is false, return early. Otherwise, we honor the open_navigation_palette
    // param which is true if the user clicked the modal button for that. However, if the running
    // processes in this window have finished since the modal popped, there is nothing to do now and we
    // can return early
    if !open_navigation_palette || sessions_summary.long_running_cmds.is_empty() {
        return;
    }

    let windowing_model = ctx.windows();
    let active_window_id = windowing_model.active_window();
    // show the nav palette in the active window. if there is no active window,
    // arbitrarily pick one of the windows having a running process
    let window_id_to_focus = active_window_id.unwrap_or_else(|| {
        *sessions_summary
            .windows_running()
            .iter()
            .next()
            .expect("already checked len > 0")
    });

    windowing_model.show_window_and_focus_app(window_id_to_focus);

    // open the nav palette in the selected window
    if let Some(workspaces) = ctx.views_of_type::<Workspace>(window_id_to_focus)
        && let Some(handle) = workspaces.first()
    {
        ctx.dispatch_typed_action_for_view(
            window_id_to_focus,
            handle.id(),
            &WorkspaceAction::OpenPalette {
                mode: PaletteMode::Navigation,
                source: PaletteSource::QuitModal,
                query: Some("running".to_owned()),
            },
        );
    }
}

fn on_close_window_cancelled(
    window_id: WindowId,
    open_navigation_palette: bool,
    ctx: &mut AppContext,
) {
    send_telemetry_from_app_ctx!(
        TelemetryEvent::QuitModalCancel {
            nav_palette: open_navigation_palette,
            modal_for: CloseTarget::Window,
        },
        ctx
    );

    let sessions = SessionNavigationData::all_sessions(ctx).collect_vec();
    let sessions_summary = RunningSessionSummary::new(&sessions);
    let num_processes_in_window = sessions_summary.processes_in_window(&window_id).len();

    // If open_navigation_palette is false, return early. Otherwise, we honor the
    // open_navigation_palette param which is true if the user clicked the modal
    // button for that. However, if the running processes in this window have finished
    // since the modal popped, there is nothing to do now and we can return early
    if !open_navigation_palette || num_processes_in_window == 0 {
        return;
    }

    ctx.windows().show_window_and_focus_app(window_id);

    // if we haven't returned early, it means open_navigation_palette is true as the
    // user pressed the modal button for opening the navigation palette to show their
    // running processes
    if let Some(workspaces) = ctx.views_of_type::<Workspace>(window_id)
        && let Some(handle) = workspaces.first()
    {
        ctx.dispatch_typed_action_for_view(
            window_id,
            handle.id(),
            &WorkspaceAction::OpenPalette {
                mode: PaletteMode::Navigation,
                source: PaletteSource::QuitModal,
                query: Some("running".to_owned()),
            },
        );
    }
}

fn launch(ctx: &mut warpui::AppContext, app_state: Option<AppState>, launch_mode: LaunchMode) {
    IntervalTimer::handle(ctx).update(ctx, |timer, _ctx| {
        timer.mark_interval_end("APP_LAUNCHED");
    });

    keyboard::load_custom_keybindings(ctx);

    IntervalTimer::handle(ctx).update(ctx, |timer, _ctx| {
        timer.mark_interval_end("KEYBINDINGS_LOADED");
    });

    // For now, we only specify application-level fallback fonts on web.
    #[cfg(target_family = "wasm")]
    ctx.set_fallback_font_fn(font_fallback::fallback_font_fn);

    match launch_mode {
        LaunchMode::App { .. } | LaunchMode::Test { .. } => {
            // Attempt to restore windows from the persisted application state.
            let arg = OpenFromRestoredArg { app_state };
            ctx.dispatch_global_action("root_view:open_from_restored", &arg);

            // Process any URLs that were provided on the command line (which may be
            // file:// URLs or ones using our custom URL scheme).
            for url in launch_mode.args().urls.iter() {
                uri::handle_incoming_uri(url, ctx);
            }

            // If, after session restoration and command-line argument handling, we
            // haven't opened any windows, open a new window.
            if ctx.window_ids().count() == 0 {
                ctx.dispatch_global_action("root_view:open_new", &());
            }

            IntervalTimer::handle(ctx).update(ctx, |timer, _| {
                timer.mark_interval_end("WINDOWS_CREATED");
            });
        }
        #[cfg_attr(target_family = "wasm", allow(unused_variables))]
        LaunchMode::CommandLine {
            command,
            global_options,
            ..
        } => {
            cfg_if::cfg_if! {
                if #[cfg(target_family = "wasm")] {
                    panic!("Cannot execute CLI command {command:?} on the web");
                } else {
                    if let Err(err) = crate::ai::agent_sdk::run(ctx, command.clone(), global_options.clone()) {
                        eprintln!("{err:#}");
                        report_error!(err);
                        std::process::exit(1);
                    }
                }
            }
        }
        // Proxy should never reach launch() — it's a thin byte bridge.
        LaunchMode::RemoteServerProxy => {
            report_error!("Proxy mode should not use the launch() path");
            std::process::exit(1);
        }
        // Daemon: bind the Unix socket and register the ServerModel.
        // initialize_app already set up everything else including crash
        // reporting.
        #[cfg(unix)]
        LaunchMode::RemoteServerDaemon { identity_key } => {
            remote_server::unix::launch_daemon(&identity_key, ctx);
        }
        #[cfg(not(unix))]
        LaunchMode::RemoteServerDaemon { .. } => {
            report_error!("RemoteServerDaemon is not supported on this platform");
            std::process::exit(1);
        }
    }
}

/// Initializes the logger before running tests.
///
/// The `ctor` attribute here means that this runs BEFORE main(), whenever the
/// binary is executed. For this reason, we need to ensure that this function
/// only exists within unit test code. Production bundles and integration tests
/// also initialize the logging system, and initializing it twice causes a panic.
///
/// Additionally, we must not write anything to stdout in this function, as it
/// can interfere with test harnesses collecting the set of tests to run. (This
/// is why we're not simply calling the init() function above.)
#[ctor::ctor]
#[cfg(test)]
fn init_logging_for_unit_tests_glue() {
    // Initialize terminal-friendly logging for tests from the shared logger crate.
    warp_logging::init_logging_for_unit_tests();
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;

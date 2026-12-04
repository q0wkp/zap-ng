// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! Connecting to SSH profiles from the workspace.

use std::collections::HashMap;
use std::ffi::OsString;
use std::sync::Arc;

use warpui::{SingletonEntity, View, ViewContext, ViewHandle};
use zap_ng_ssh_manager::profiles::{
    CommandError, CommandOptions, Launch, LoginUser, Profile, after_login_line, asks_for_user,
    control_path, login_user, ssh_command,
};

use super::{DismissibleToast, NewTerminalOptions, PanesLayout, Workspace};
use crate::settings_view::SettingsSection;
use crate::ssh_profiles::{
    SshAskpass, SshProfileLaunch, SshProfileSelector, SshProfileSelectorEvent, SshProfiles,
    SshPromptEvent, UsernameRequest,
};

/// What it takes to connect a new terminal to a profile.
pub(crate) struct SshLaunchPlan {
    /// What the terminal remembers of the launch.
    pub launch: SshProfileLaunch,
    /// The environment of the terminal's local shell, through which ssh finds the program
    /// that shows its questions.
    pub env_vars: HashMap<OsString, OsString>,
    /// The `ssh` line typed into the local shell.
    pub line: String,
    /// What is typed once the remote shell is ready.
    pub after_login: Option<String>,
    /// The tab's title, where the profile fixes it.
    pub title: Option<String>,
}

/// Plans a connection to `profile`, logging in as `asked_user` when the user was asked for
/// one, otherwise as the profile says. The questions of the ssh it starts are answered for
/// this launch from then on.
pub(crate) fn plan_ssh_launch<V: View>(
    profile: &Profile,
    asked_user: Option<String>,
    ctx: &mut ViewContext<V>,
) -> Result<SshLaunchPlan, CommandError> {
    let profiles = SshProfiles::as_ref(ctx);
    let document = profiles.document();
    let resolved = document.resolve(profile);
    // A name given in the dialog is read as the profile's setting is: `$NAME` stands
    // for an environment variable.
    let named = asked_user.as_deref().unwrap_or(&resolved.settings.user);
    let user = match login_user(named, |name| std::env::var(name).ok()) {
        LoginUser::Named(user) => Some(user),
        LoginUser::Ask => None,
    };
    // Sessions of one profile share a connection: ssh makes the first one the shared
    // connection at this socket, and the shell's ssh wrapper is told to go along with it.
    let shares_connection = resolved.settings.reuse_session;
    let options = CommandOptions {
        control_path: shares_connection.then(|| {
            control_path(
                &crate::terminal::local_tty::shell::ssh_socket_dir(),
                &resolved,
                user.as_deref(),
            )
        }),
        verify_host_keys: document.options.verify_host_keys,
        agent_path: document.options.agent_path.clone(),
        proxy_helper: std::env::current_exe()
            .ok()
            .map(|program| program.to_string_lossy().to_string()),
        ..Default::default()
    };
    let command = ssh_command(
        document,
        profiles.builtins(),
        &resolved,
        user.clone(),
        &options,
    )?;
    let mut launch = Launch::new(document, &resolved, user.as_deref().unwrap_or_default());
    launch.ssh_args = command.args.clone();

    let after_login = after_login_line(&resolved.settings);

    // ssh finds its askpass program through the shell's environment, so the command
    // line shown in the tab is the ssh command alone.
    let askpass_env =
        SshAskpass::handle(ctx).update(ctx, |askpass, _| askpass.start_launch(launch));
    let env_vars: HashMap<OsString, OsString> = askpass_env
        .into_iter()
        .map(|(name, value)| (OsString::from(name), OsString::from(value)))
        .collect();
    let mut env_vars = env_vars;
    if shares_connection {
        env_vars.insert("WARP_SSH_REUSE_CONTROL_MASTER".into(), "1".into());
    }
    // The terminal type is for ssh alone, not for the local shell it is typed into.
    let mut line_command = command;
    line_command
        .env
        .retain(|(name, value)| name != "TERM" || value != "xterm-256color");
    let line = line_command.shell_line();

    let title = resolved
        .settings
        .disable_dynamic_title
        .then(|| resolved.name.clone())
        .filter(|name| !name.is_empty());
    Ok(SshLaunchPlan {
        launch: SshProfileLaunch::new(profile, asked_user, line.clone()),
        env_vars,
        line,
        after_login,
        title,
    })
}

/// Plans the connection of `launch` once more, for a pane split from its session or
/// restored with its window: `None` when the profile is gone or can no longer be connected
/// to.
pub(crate) fn plan_ssh_launch_again<V: View>(
    launch: &SshProfileLaunch,
    ctx: &mut ViewContext<V>,
) -> Option<SshLaunchPlan> {
    let Some(profile) = launch.profile(SshProfiles::as_ref(ctx)) else {
        log::info!("ssh profiles: the profile of a session is no longer there");
        return None;
    };
    plan_ssh_launch(&profile, launch.asked_user.clone(), ctx)
        .inspect_err(|error| log::warn!("ssh profiles: {error}"))
        .ok()
}

impl Workspace {
    /// Opens a tab connected to `profile`. `note_recent` puts the profile at the head of the
    /// recent ones, as launching from the selector or the tree does. A profile that names no
    /// user is connected to once the user has said who to log in as.
    pub fn launch_ssh_profile(
        &mut self,
        profile: &Profile,
        note_recent: bool,
        ctx: &mut ViewContext<Self>,
    ) {
        let request = {
            let document = SshProfiles::as_ref(ctx).document();
            let resolved = document.resolve(profile);
            asks_for_user(document, &resolved).then(|| UsernameRequest {
                profile: profile.clone(),
                note_recent,
                profile_name: resolved.name.clone(),
                host: resolved.settings.host.clone(),
            })
        };
        match request {
            Some(request) => self.ssh_prompt.update(ctx, |prompt, ctx| {
                prompt.ask_username(request, ctx);
            }),
            None => self.launch_ssh_profile_as(profile, None, note_recent, ctx),
        }
    }

    /// Opens the SFTP file browser of `profile` in a pane. It connects as a session of the
    /// profile does, over the connection the profile's sessions share where there is one; a
    /// profile that names no user is browsed once the user has said who to log in as.
    pub fn open_ssh_profile_sftp(&mut self, profile: &Profile, ctx: &mut ViewContext<Self>) {
        let request = {
            let document = SshProfiles::as_ref(ctx).document();
            let resolved = document.resolve(profile);
            asks_for_user(document, &resolved).then(|| UsernameRequest {
                profile: profile.clone(),
                note_recent: false,
                profile_name: resolved.name.clone(),
                host: resolved.settings.host.clone(),
            })
        };
        match request {
            Some(request) => {
                self.ssh_sftp_awaiting_user.push(profile.clone());
                self.ssh_prompt.update(ctx, |prompt, ctx| {
                    prompt.ask_username(request, ctx);
                });
            }
            None => self.open_sftp_pane(
                crate::sftp_manager::SftpTarget {
                    profile: profile.clone(),
                    user: None,
                },
                ctx,
            ),
        }
    }

    /// What the dialog for ssh's questions reports.
    pub(super) fn handle_ssh_prompt_event(
        &mut self,
        event: &SshPromptEvent,
        ctx: &mut ViewContext<Self>,
    ) {
        match event {
            SshPromptEvent::Changed => {}
            SshPromptEvent::Closed => self.focus_active_tab(ctx),
            SshPromptEvent::Username { request, user } => {
                // The user was asked for a terminal session, or for the SFTP browser of a
                // profile noted when it was asked for.
                let awaiting = self
                    .ssh_sftp_awaiting_user
                    .iter()
                    .position(|profile| *profile == request.profile);
                let for_sftp = awaiting
                    .map(|index| self.ssh_sftp_awaiting_user.remove(index))
                    .is_some();
                match user {
                    Some(user) => {
                        if for_sftp {
                            self.open_sftp_pane(
                                crate::sftp_manager::SftpTarget {
                                    profile: request.profile.clone(),
                                    user: Some(user.clone()),
                                },
                                ctx,
                            );
                        } else {
                            self.launch_ssh_profile_as(
                                &request.profile,
                                Some(user.clone()),
                                request.note_recent,
                                ctx,
                            );
                        }
                    }
                    None => self.toast_stack.update(ctx, |toast_stack, ctx| {
                        toast_stack.add_ephemeral_toast(
                            DismissibleToast::error(crate::t!("ssh-profiles-prompt-no-username")),
                            ctx,
                        );
                    }),
                }
            }
        }
        ctx.notify();
    }

    /// Opens a tab connected to `profile`, logging in as `asked_user` when the user was
    /// asked for one, otherwise as the profile says.
    fn launch_ssh_profile_as(
        &mut self,
        profile: &Profile,
        asked_user: Option<String>,
        note_recent: bool,
        ctx: &mut ViewContext<Self>,
    ) {
        let plan = match plan_ssh_launch(profile, asked_user, ctx) {
            Ok(plan) => plan,
            Err(error) => {
                self.toast_stack.update(ctx, |toast_stack, ctx| {
                    toast_stack
                        .add_ephemeral_toast(DismissibleToast::error(error.to_string()), ctx);
                });
                return;
            }
        };
        self.add_tab_with_pane_layout(
            PanesLayout::SingleTerminal(Box::new(NewTerminalOptions {
                env_vars: plan.env_vars,
                hide_homepage: true,
                ..Default::default()
            })),
            Arc::new(HashMap::new()),
            plan.title,
            ctx,
        );

        let pane_group = self.active_tab_pane_group();
        let focused_pane_id = pane_group.as_ref(ctx).focused_pane_id(ctx);
        let Some(terminal_view) = pane_group
            .as_ref(ctx)
            .terminal_view_from_pane_id(focused_pane_id, ctx)
        else {
            log::warn!(
                "ssh profiles: no terminal in the tab opened for {}",
                profile.name
            );
            return;
        };
        crate::ssh_profiles::launch::start_session(
            &terminal_view,
            plan.launch,
            &plan.line,
            plan.after_login,
            ctx,
        );

        if note_recent {
            SshProfiles::handle(ctx)
                .update(ctx, |profiles, ctx| profiles.note_launch(profile, ctx));
        }
    }

    /// Opens a tab connected to the profile `id`, for what still names a host by its id
    /// alone.
    pub(super) fn launch_ssh_profile_by_id(&mut self, id: &str, ctx: &mut ViewContext<Self>) {
        match SshProfiles::as_ref(ctx).find(id).cloned() {
            Some(profile) => self.launch_ssh_profile(&profile, true, ctx),
            None => self.toast_stack.update(ctx, |toast_stack, ctx| {
                toast_stack.add_ephemeral_toast(
                    DismissibleToast::error(crate::t!("ssh-profiles-terminal-profile-missing")),
                    ctx,
                );
            }),
        }
    }

    pub(super) fn build_ssh_profile_selector(
        ctx: &mut ViewContext<Self>,
    ) -> ViewHandle<SshProfileSelector> {
        let selector = ctx.add_typed_action_view(SshProfileSelector::new);
        ctx.subscribe_to_view(&selector, |me, _, event, ctx| {
            me.handle_ssh_profile_selector_event(event, ctx);
        });
        selector
    }

    /// Shows the profile selector. One already showing stays as it is.
    pub(super) fn open_ssh_profile_selector(&mut self, ctx: &mut ViewContext<Self>) {
        if self.current_workspace_state.is_ssh_profile_selector_open {
            return;
        }
        self.close_all_overlays(ctx);
        // The selector starts over before it is drawn, so that it never shows what it listed
        // the last time.
        self.ssh_profile_selector
            .update(ctx, |selector, ctx| selector.on_open(ctx));
        self.current_workspace_state.is_ssh_profile_selector_open = true;
        ctx.focus(&self.ssh_profile_selector);
        ctx.notify();
    }

    fn close_ssh_profile_selector(&mut self, ctx: &mut ViewContext<Self>) {
        self.current_workspace_state.is_ssh_profile_selector_open = false;
        self.focus_active_tab(ctx);
        ctx.notify();
    }

    fn handle_ssh_profile_selector_event(
        &mut self,
        event: &SshProfileSelectorEvent,
        ctx: &mut ViewContext<Self>,
    ) {
        self.close_ssh_profile_selector(ctx);
        match event {
            SshProfileSelectorEvent::Close => {}
            SshProfileSelectorEvent::Launch(profiles) => {
                for profile in profiles {
                    self.launch_ssh_profile(profile, true, ctx);
                }
            }
            SshProfileSelectorEvent::ManageProfiles => self.open_ssh_profiles_settings(ctx),
        }
    }

    /// Shows the profile editor on `target`.
    pub(super) fn open_ssh_profile_editor(
        &mut self,
        target: &crate::ssh_profiles::SshEditTarget,
        ctx: &mut ViewContext<Self>,
    ) {
        self.current_workspace_state.is_ssh_profile_editor_open = true;
        self.ssh_profile_editor
            .update(ctx, |editor, ctx| editor.open(target, ctx));
        ctx.notify();
    }

    /// The profile editor is done: hides it and gives the focus back to the terminal.
    pub(super) fn handle_ssh_profile_editor_event(
        &mut self,
        event: &crate::ssh_profiles::SshProfileEditorEvent,
        ctx: &mut ViewContext<Self>,
    ) {
        match event {
            crate::ssh_profiles::SshProfileEditorEvent::Close => {
                self.current_workspace_state.is_ssh_profile_editor_open = false;
                self.focus_active_tab(ctx);
                ctx.notify();
            }
        }
    }

    /// Shows the settings page of the profiles and connections.
    pub(super) fn open_ssh_profiles_settings(&mut self, ctx: &mut ViewContext<Self>) {
        self.show_settings_with_section(Some(SettingsSection::SshProfiles), ctx);
    }
}

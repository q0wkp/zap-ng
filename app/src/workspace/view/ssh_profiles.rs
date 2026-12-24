// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Connecting to SSH profiles from the workspace.

use std::collections::HashMap;
use std::sync::Arc;

use warpui::{AppContext, SingletonEntity, ViewContext, ViewHandle};
use zap_ng_ssh_manager::profiles::{
    Profile, after_login_line, asks_for_user, reattach_after_login_line, zmx_reattach_line,
};

use super::{DismissibleToast, NewTerminalOptions, PaneGroupDirection, PanesLayout, Workspace};
use crate::settings_view::SettingsSection;
use crate::ssh_profiles::{
    SshLaunchPlacement, SshProfileSelector, SshProfileSelectorEvent, SshProfiles, SshPromptEvent,
    SshSessions, UsernameRequest, plan_ssh_launch,
};
use crate::terminal::TerminalView;

/// The zmx session a new tab attaches to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZmxTarget {
    /// Its full name.
    pub session: String,
    /// The `ssh` lines that lead to its host from the profile's, in order; none for a session
    /// of the profile's own host.
    pub through: Vec<String>,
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
        self.launch_ssh_profile_placed(profile, note_recent, SshLaunchPlacement::NewTab, ctx);
    }

    /// Connects to `profile` in a pane split off the active tab's focused pane, whatever that
    /// pane shows (a terminal, the settings, a file), as [`Self::launch_ssh_profile`] does in
    /// a tab.
    pub fn launch_ssh_profile_in_split_pane(
        &mut self,
        profile: &Profile,
        note_recent: bool,
        ctx: &mut ViewContext<Self>,
    ) {
        self.launch_ssh_profile_placed(profile, note_recent, SshLaunchPlacement::SplitPane, ctx);
    }

    fn launch_ssh_profile_placed(
        &mut self,
        profile: &Profile,
        note_recent: bool,
        placement: SshLaunchPlacement,
        ctx: &mut ViewContext<Self>,
    ) {
        let request = {
            let document = SshProfiles::as_ref(ctx).document();
            let resolved = document.resolve(profile);
            asks_for_user(document, &resolved).then(|| UsernameRequest {
                profile: profile.clone(),
                note_recent,
                placement,
                profile_name: resolved.name.clone(),
                host: resolved.settings.host.clone(),
            })
        };
        match request {
            Some(request) => self.ssh_prompt.update(ctx, |prompt, ctx| {
                prompt.ask_username(request, ctx);
            }),
            None => self.launch_ssh_profile_as(profile, None, note_recent, None, placement, ctx),
        }
    }

    /// Opens a tab connected to `profile` that attaches to the zmx session `target` once
    /// logged in, in place of the profile's own zmx session. With
    /// `asked_user`, the login a session of the profile was already given, the user is not
    /// asked for one again.
    pub fn launch_ssh_profile_in_zmx(
        &mut self,
        profile: &Profile,
        target: ZmxTarget,
        asked_user: Option<String>,
        ctx: &mut ViewContext<Self>,
    ) {
        if asked_user.is_some() {
            self.launch_ssh_profile_as(
                profile,
                asked_user,
                false,
                Some(&target),
                SshLaunchPlacement::NewTab,
                ctx,
            );
            return;
        }
        let request = {
            let document = SshProfiles::as_ref(ctx).document();
            let resolved = document.resolve(profile);
            asks_for_user(document, &resolved).then(|| UsernameRequest {
                profile: profile.clone(),
                note_recent: false,
                placement: SshLaunchPlacement::NewTab,
                profile_name: resolved.name.clone(),
                host: resolved.settings.host.clone(),
            })
        };
        match request {
            Some(request) => {
                self.ssh_zmx_awaiting_user.push((profile.clone(), target));
                self.ssh_prompt.update(ctx, |prompt, ctx| {
                    prompt.ask_username(request, ctx);
                });
            }
            None => self.launch_ssh_profile_as(
                profile,
                None,
                false,
                Some(&target),
                SshLaunchPlacement::NewTab,
                ctx,
            ),
        }
    }

    /// Opens a tab of this computer's shell attached to its zmx session `session` (a full
    /// name), which zmx creates when there is none.
    pub fn open_local_zmx_session(&mut self, session: &str, ctx: &mut ViewContext<Self>) {
        self.add_tab_with_pane_layout(
            PanesLayout::SingleTerminal(Box::new(NewTerminalOptions {
                hide_homepage: true,
                ..Default::default()
            })),
            Arc::new(HashMap::new()),
            None,
            ctx,
        );
        let pane_group = self.active_tab_pane_group();
        let focused_pane_id = pane_group.as_ref(ctx).focused_pane_id(ctx);
        let Some(terminal_view) = pane_group
            .as_ref(ctx)
            .terminal_view_from_pane_id(focused_pane_id, ctx)
        else {
            log::warn!("zmx: no terminal in the tab opened for session {session}");
            return;
        };
        let line = zmx_reattach_line(session);
        terminal_view.update(ctx, |view, ctx| {
            view.execute_command_or_set_pending(&line, ctx);
        });
    }

    /// Opens the left panel on the profile tree, whatever it shows now.
    #[cfg(feature = "integration_tests")]
    pub(crate) fn show_ssh_profile_tree(&mut self, ctx: &mut ViewContext<Self>) {
        self.open_left_panel_view(&super::LeftPanelAction::SshManager, ctx);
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
                placement: SshLaunchPlacement::NewTab,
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
                let for_zmx = self
                    .ssh_zmx_awaiting_user
                    .iter()
                    .position(|(profile, _)| *profile == request.profile)
                    .map(|index| self.ssh_zmx_awaiting_user.remove(index).1);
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
                                for_zmx.as_ref(),
                                request.placement,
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

    /// Opens a tab connected to `profile`, or with [`SshLaunchPlacement::SplitPane`] a pane
    /// split off the focused pane, logging in as `asked_user` when the user was asked
    /// for one, otherwise as the profile says. With `zmx` the session attaches to that zmx
    /// session once logged in, in place of the profile's own.
    fn launch_ssh_profile_as(
        &mut self,
        profile: &Profile,
        asked_user: Option<String>,
        note_recent: bool,
        zmx: Option<&ZmxTarget>,
        placement: SshLaunchPlacement,
        ctx: &mut ViewContext<Self>,
    ) {
        let plan = match plan_ssh_launch(profile, asked_user, ctx) {
            Ok(mut plan) => {
                if let Some(target) = zmx {
                    let mut resolved = SshProfiles::as_ref(ctx).document().resolve(profile);
                    // The profile's login scripts and directory, then this session in place
                    // of the profile's; one of a further host is attached to over there.
                    plan.connection.setup.after_login = if target.through.is_empty() {
                        let session = &target.session;
                        Some(reattach_after_login_line(&resolved.settings, session, true))
                    } else {
                        resolved.settings.zmx_session.clear();
                        after_login_line(&resolved.settings)
                    };
                }
                plan
            }
            Err(error) => {
                self.toast_stack.update(ctx, |toast_stack, ctx| {
                    toast_stack
                        .add_ephemeral_toast(DismissibleToast::error(error.to_string()), ctx);
                });
                return;
            }
        };
        let split = match placement {
            SshLaunchPlacement::SplitPane => self.split_pane_for_ssh_launch(&plan.env_vars, ctx),
            SshLaunchPlacement::NewTab => None,
        };
        let terminal_view = split.or_else(|| {
            self.add_tab_with_pane_layout(
                PanesLayout::SingleTerminal(Box::new(NewTerminalOptions {
                    env_vars: plan.env_vars.clone(),
                    hide_homepage: true,
                    ..Default::default()
                })),
                Arc::new(HashMap::new()),
                plan.title.clone(),
                ctx,
            );
            let pane_group = self.active_tab_pane_group().as_ref(ctx);
            pane_group.terminal_view_from_pane_id(pane_group.focused_pane_id(ctx), ctx)
        });
        let Some(terminal_view) = terminal_view else {
            log::warn!(
                "ssh profiles: no terminal in the tab opened for {}",
                profile.name
            );
            return;
        };
        crate::ssh_profiles::launch::start_session(
            &terminal_view,
            plan,
            true, /* types_after_login */
            ctx,
        );
        if let Some(target) = zmx.filter(|target| !target.through.is_empty()) {
            let ZmxTarget { session, through } = target.clone();
            SshSessions::handle(ctx).update(ctx, |sessions, _| {
                sessions.go_to_further_host(terminal_view.id(), through, session);
            });
        }

        if note_recent {
            SshProfiles::handle(ctx)
                .update(ctx, |profiles, ctx| profiles.note_launch(profile, ctx));
        }
    }

    /// Splits a terminal pane off the active tab's focused pane, whatever that pane shows, to
    /// the right as the app's other splits go by default; its local shell starts with
    /// `env_vars`, and it takes the focus. `None`, with no pane left behind, where the pane
    /// group could not split (the focused pane is not in its layout).
    fn split_pane_for_ssh_launch(
        &mut self,
        env_vars: &HashMap<std::ffi::OsString, std::ffi::OsString>,
        ctx: &mut ViewContext<Self>,
    ) -> Option<ViewHandle<TerminalView>> {
        let pane_group = self.active_tab_pane_group().clone();
        pane_group.update(ctx, |pane_group, ctx| {
            let pane_id = pane_group.add_terminal_pane_for_ssh_launch(
                PaneGroupDirection::Right,
                env_vars.clone(),
                ctx,
            );
            pane_group.terminal_view_from_pane_id(pane_id, ctx)
        })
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

    /// Whether the window shows its tab bar now, which a setting may hide while it is not
    /// hovered.
    pub(crate) fn shows_tab_bar(&self, app: &AppContext) -> bool {
        self.tab_bar_mode(app).has_tab_bar()
    }

    /// Whether the session toolbar of the active tab's focused pane keeps in view a tab bar
    /// that is shown only while it is hovered, so that the panes do not move under the pointer
    /// on its way from the one to the other. A terminal or a toolbar that is being updated
    /// cannot be asked, and holds nothing: who changes what it answers asks again afterwards.
    pub(super) fn session_toolbar_holds_tab_bar(&self, app: &AppContext) -> bool {
        self.active_tab_pane_group()
            .as_ref(app)
            .focused_session_view(app)
            .as_ref()
            .and_then(|terminal| terminal.try_as_ref(app))
            .and_then(|terminal| terminal.ssh_session_toolbar())
            .and_then(|toolbar| toolbar.try_as_ref(app))
            .is_some_and(|toolbar| toolbar.holds_tab_bar(app))
    }

    /// Shows the settings page of the profiles and connections.
    pub(super) fn open_ssh_profiles_settings(&mut self, ctx: &mut ViewContext<Self>) {
        self.show_settings_with_section(Some(SettingsSection::SshProfiles), ctx);
    }
}

#[cfg(test)]
#[path = "ssh_profiles_tests.rs"]
mod tests;

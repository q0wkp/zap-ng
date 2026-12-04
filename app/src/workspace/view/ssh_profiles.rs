// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! Connecting to SSH profiles from the workspace.

use std::collections::HashMap;
use std::sync::Arc;

use warpui::{SingletonEntity, ViewContext, ViewHandle};
use zap_ng_ssh_manager::profiles::{Profile, asks_for_user};

use super::{DismissibleToast, NewTerminalOptions, PanesLayout, Workspace};
use crate::settings_view::SettingsSection;
use crate::ssh_profiles::{
    SshProfileSelector, SshProfileSelectorEvent, SshProfiles, SshPromptEvent, UsernameRequest,
    plan_ssh_launch,
};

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
                env_vars: plan.env_vars.clone(),
                hide_homepage: true,
                ..Default::default()
            })),
            Arc::new(HashMap::new()),
            plan.title.clone(),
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
            plan,
            true, /* types_after_login */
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

// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The calls of plugins that run beside the application: how each is going, and stopping one.

use std::time::Duration;

use warpui::r#async::Timer;
use warpui::elements::MouseStateHandle;
use warpui::{Entity, ModelContext, SingletonEntity, WindowId};
use zap_ng_plugin::{Run, RunState};

use crate::view_components::{DismissibleToast, ToastLink};
use crate::workspace::{ToastStack, WorkspaceAction};

/// How often the calls are looked at while there are any.
const INTERVAL: Duration = Duration::from_millis(250);

/// A call that runs.
pub struct PluginRun {
    pub id: u64,
    pub plugin: String,
    pub hook: String,
    /// How it is going, as last looked at.
    pub state: RunState,
    /// Of the button that stops it, in the plugin settings.
    pub stop_button_state: MouseStateHandle,
    /// The window it was started from, which says so when it stops responding.
    window: WindowId,
    /// Whether the user wants no more notices that it does not respond.
    ignored: bool,
    run: Run,
}

/// Every call that runs, in the order they were started.
#[derive(Default)]
pub struct PluginRuns {
    runs: Vec<PluginRun>,
    last_id: u64,
    looks: bool,
}

/// A call was started, ended or changed its state.
pub struct PluginRunsChanged;

/// The notice that the call `id` does not respond.
fn toast_id(id: u64) -> String {
    format!("plugin-run-{id}")
}

impl Entity for PluginRuns {
    type Event = PluginRunsChanged;
}

impl SingletonEntity for PluginRuns {}

impl PluginRuns {
    /// Notes a call of `plugin` for `hook` that is about to be made, and returns what to make it
    /// with. Whoever makes it says that it ended ([`Run::end`]).
    pub fn start(
        &mut self,
        plugin: &str,
        hook: &str,
        window: WindowId,
        ctx: &mut ModelContext<Self>,
    ) -> Run {
        let run = Run::default();
        self.add(plugin, hook, window, run.clone(), ctx);
        run
    }

    fn add(
        &mut self,
        plugin: &str,
        hook: &str,
        window: WindowId,
        run: Run,
        ctx: &mut ModelContext<Self>,
    ) {
        self.last_id += 1;
        self.runs.push(PluginRun {
            id: self.last_id,
            plugin: plugin.to_owned(),
            hook: hook.to_owned(),
            state: RunState::Running,
            stop_button_state: MouseStateHandle::default(),
            window,
            ignored: false,
            run,
        });
        ctx.emit(PluginRunsChanged);
        if !self.looks {
            self.looks = true;
            self.look_later(ctx);
        }
    }

    pub fn of_plugin<'a>(&'a self, plugin: &'a str) -> impl Iterator<Item = &'a PluginRun> {
        self.runs.iter().filter(move |run| run.plugin == plugin)
    }

    /// Whether `plugin` runs for `hook`.
    pub fn is_running(&self, plugin: &str, hook: &str) -> bool {
        self.of_plugin(plugin).any(|run| run.hook == hook)
    }

    /// Stops the call `id`, if it still runs.
    pub fn stop(&self, id: u64) {
        if let Some(run) = self.runs.iter().find(|run| run.id == id) {
            run.run.stop();
        }
    }

    /// Takes the notice that the call `id` does not respond away, and shows none again for it. The
    /// plugin settings go on saying so.
    pub fn ignore(&mut self, id: u64, ctx: &mut ModelContext<Self>) {
        if let Some(run) = self.runs.iter_mut().find(|run| run.id == id) {
            run.ignored = true;
            let window = run.window;
            ToastStack::handle(ctx).update(ctx, |toasts, ctx| {
                toasts.remove_toast_by_identifier(toast_id(id), window, ctx);
            });
        }
    }

    fn look_later(&self, ctx: &mut ModelContext<Self>) {
        let _ = ctx.spawn(async { Timer::after(INTERVAL).await }, |me, _, ctx| {
            me.look(ctx);
            me.looks = !me.runs.is_empty();
            if me.looks {
                me.look_later(ctx);
            }
        });
    }

    /// Takes in how the calls are going, and tells the user of one that stopped responding.
    fn look(&mut self, ctx: &mut ModelContext<Self>) {
        let mut changed = false;
        for run in &mut self.runs {
            let state = run.run.state();
            if state == run.state {
                continue;
            }
            changed = true;
            let (id, window) = (run.id, run.window);
            ToastStack::handle(ctx).update(ctx, |toasts, ctx| {
                if state == RunState::NotResponding && !run.ignored {
                    let toast = DismissibleToast::default(format!(
                        "{}\n{}",
                        crate::t!(
                            "plugins-not-responding-toast",
                            plugin = super::name_of(&run.plugin)
                        ),
                        crate::t!("plugins-not-responding-note")
                    ))
                    .with_object_id(toast_id(id))
                    .with_link(
                        ToastLink::new(crate::t!("common-stop"))
                            .with_onclick_action(WorkspaceAction::StopPluginRun(id)),
                    )
                    .with_dismiss_link(
                        ToastLink::new(crate::t!("common-ignore"))
                            .with_onclick_action(WorkspaceAction::IgnorePluginRun(id)),
                    );
                    toasts.add_persistent_toast(toast, window, ctx);
                } else {
                    toasts.remove_toast_by_identifier(toast_id(id), window, ctx);
                }
            });
            run.state = state;
            if state == RunState::Ended && run.run.is_over_memory_limit() {
                super::memory_limit::tell(&run.plugin, window, ctx);
            }
        }
        if changed {
            self.runs.retain(|run| run.state != RunState::Ended);
            ctx.emit(PluginRunsChanged);
        }
    }
}

#[cfg(test)]
#[path = "runs_tests.rs"]
mod tests;

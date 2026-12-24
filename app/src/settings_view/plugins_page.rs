// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The plugin settings: the plugins on this machine, each with a switch that turns it on or
//! off, a switch for every setting of its manifest and a button for whatever the manifest
//! offers to start from here; and restoring the factory settings.

use warp_core::ui::appearance::Appearance;
use warp_core::ui::theme::color::internal_colors;
use warpui::elements::{
    Container, CrossAxisAlignment, Element, Flex, MouseStateHandle, ParentElement, SavePosition,
    Shrinkable,
};
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::ui_components::switch::SwitchStateHandle;
use warpui::{AppContext, Entity, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle};

use super::settings_page::{
    MatchData, PageType, SettingsPageMeta, SettingsPageViewHandle, SettingsWidget,
    render_body_item, render_page_title,
};
use super::{LocalOnlyIconState, SettingsSection, ToggleState};
use crate::plugins::{
    self, Origin, PluginInfo, PluginRun, PluginRuns, RunState, SkipReason, UnusablePlugin,
};
use crate::user_config::{WarpConfig, WarpConfigUpdateEvent};
use crate::workspace::WorkspaceAction;

/// The space between a plugin and the next one.
const PLUGIN_BOTTOM_MARGIN: f32 = 24.;

/// How far a plugin's own settings stand in from its name.
const SETTING_LEFT_MARGIN: f32 = 16.;

#[derive(Clone, Debug, PartialEq)]
pub enum PluginsPageAction {
    /// Turn the plugin with this id on or off.
    SetEnabled { id: String, enabled: bool },
    /// Turn a setting of the plugin with this id on or off.
    SetSetting {
        id: String,
        key: String,
        enabled: bool,
    },
}

pub struct PluginsPageView {
    page: PageType<Self>,
    plugins: Vec<PluginInfo>,
    /// The controls of each plugin, in the order of `plugins`.
    rows: Vec<PluginRow>,
    unusable: Vec<UnusablePlugin>,
}

impl PluginsPageView {
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        // The page is built once and shown many times, while zap-ng.toml changes under it: a
        // question's own button turns that question off, and the file is edited by hand.
        ctx.subscribe_to_model(&WarpConfig::handle(ctx), |view, _, event, ctx| {
            if matches!(event, WarpConfigUpdateEvent::Settings) {
                let (plugins, unusable) = plugins::list();
                view.set_plugins(plugins, unusable);
                ctx.notify();
            }
        });
        ctx.subscribe_to_model(&PluginRuns::handle(ctx), |_, _, _, ctx| ctx.notify());
        let (plugins, unusable) = plugins::list();
        let widgets: Vec<Box<dyn SettingsWidget<View = Self>>> = vec![
            Box::new(HeaderWidget),
            Box::new(PluginListWidget {
                search_terms: plugins
                    .iter()
                    .map(|plugin| format!("{} {} {}", plugin.id, plugin.name, plugin.description))
                    .collect::<Vec<_>>()
                    .join(" "),
            }),
            Box::new(UnusablePluginsWidget),
            Box::new(FactoryResetWidget::default()),
        ];
        let mut view = Self {
            page: PageType::new_uncategorized(widgets, None),
            plugins: Vec::new(),
            rows: Vec::new(),
            unusable: Vec::new(),
        };
        view.set_plugins(plugins, unusable);
        view
    }

    /// Shows these plugins, each with controls of its own.
    fn set_plugins(&mut self, plugins: Vec<PluginInfo>, unusable: Vec<UnusablePlugin>) {
        self.rows = plugins
            .iter()
            .map(|plugin| PluginRow {
                switch_state: SwitchStateHandle::default(),
                action_button_states: plugin
                    .actions
                    .iter()
                    .map(|_| MouseStateHandle::default())
                    .collect(),
                setting_switch_states: plugin
                    .settings
                    .iter()
                    .map(|_| SwitchStateHandle::default())
                    .collect(),
            })
            .collect();
        self.plugins = plugins;
        self.unusable = unusable;
    }
}

impl Entity for PluginsPageView {
    type Event = ();
}

impl TypedActionView for PluginsPageView {
    type Action = PluginsPageAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        let written = match action {
            PluginsPageAction::SetEnabled { id, enabled } => plugins::set_enabled(id, *enabled),
            PluginsPageAction::SetSetting { id, key, enabled } => {
                plugins::set_setting(id, key, *enabled)
            }
        };
        if let Err(error) = written {
            log::warn!("{error:#}");
            return;
        }
        // The settings hold the file that was just changed in memory, and would write their
        // copy over the change.
        if let Err(error) = settings::PublicPreferences::as_ref(ctx).reload_from_disk() {
            log::warn!("Can't read the settings again: {error}");
        }
        // Turning one plugin off can keep another from loading.
        let (plugins, unusable) = plugins::list();
        self.set_plugins(plugins, unusable);
        ctx.notify();
    }
}

impl View for PluginsPageView {
    fn ui_name() -> &'static str {
        "PluginsSettingsPage"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        self.page.render(self, app)
    }
}

impl SettingsPageMeta for PluginsPageView {
    fn section() -> SettingsSection {
        SettingsSection::Plugins
    }

    fn should_render(&self, _ctx: &AppContext) -> bool {
        true
    }

    fn update_filter(&mut self, query: &str, ctx: &mut ViewContext<Self>) -> MatchData {
        self.page
            .index_shown_text(self, &Self::section().to_string(), query, ctx);
        self.page.update_filter(query, ctx)
    }

    fn scroll_to_widget(&mut self, widget_id: &'static str) {
        self.page.scroll_to_widget(widget_id)
    }

    fn clear_highlighted_widget(&mut self) {
        self.page.clear_highlighted_widget();
    }
}

impl From<ViewHandle<PluginsPageView>> for SettingsPageViewHandle {
    fn from(view_handle: ViewHandle<PluginsPageView>) -> Self {
        SettingsPageViewHandle::Plugins(view_handle)
    }
}

/// A paragraph in the smaller, dimmer text that descriptions use.
fn render_note(text: String, appearance: &Appearance) -> Box<dyn Element> {
    appearance
        .ui_builder()
        .paragraph(text)
        .with_style(UiComponentStyles {
            font_color: Some(internal_colors::text_sub(
                appearance.theme(),
                appearance.theme().surface_1(),
            )),
            font_size: Some(12.),
            ..Default::default()
        })
        .build()
        .finish()
}

/// A paragraph that says what went wrong.
fn render_error(text: String, appearance: &Appearance) -> Box<dyn Element> {
    appearance
        .ui_builder()
        .paragraph(text)
        .with_style(UiComponentStyles {
            font_color: Some(appearance.theme().ui_error_color()),
            font_size: Some(12.),
            ..Default::default()
        })
        .build()
        .finish()
}

/// A button with a note beside it saying what it does.
fn render_button_row(
    button: Box<dyn Element>,
    note: String,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let mut row = Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_child(button);
    if !note.is_empty() {
        row.add_child(
            Shrinkable::new(
                1.,
                Container::new(render_note(note, appearance))
                    .with_margin_left(12.)
                    .finish(),
            )
            .finish(),
        );
    }
    Container::new(row.finish()).with_margin_top(8.).finish()
}

/// The page's title, and where plugins come from.
struct HeaderWidget;

impl SettingsWidget for HeaderWidget {
    type View = PluginsPageView;

    fn search_terms(&self) -> &str {
        "plugins extensions wasm webassembly"
    }

    fn render(
        &self,
        _view: &Self::View,
        appearance: &Appearance,
        _app: &AppContext,
    ) -> Box<dyn Element> {
        let directory = plugins::user_plugins_dir()
            .map(|dir| warp_core::paths::home_relative_path(&dir))
            .unwrap_or_default();
        Flex::column()
            .with_child(render_page_title(
                &crate::t!("settings-section-plugins"),
                appearance,
            ))
            .with_child(
                Container::new(render_note(
                    crate::t!("settings-plugins-intro", directory = directory),
                    appearance,
                ))
                .with_margin_bottom(PLUGIN_BOTTOM_MARGIN)
                .finish(),
            )
            .finish()
    }
}

/// The plugins, each with its name and version, a switch, what it does, why it is not loaded
/// if it is not, and a button for each thing it offers.
struct PluginListWidget {
    search_terms: String,
}

/// What the controls of one plugin keep between frames.
struct PluginRow {
    switch_state: SwitchStateHandle,
    action_button_states: Vec<MouseStateHandle>,
    setting_switch_states: Vec<SwitchStateHandle>,
}

/// Why a plugin that is turned on is not loaded, in the interface's language.
fn not_loaded_text(reason: &SkipReason) -> Option<String> {
    match reason {
        // The switch already says so.
        SkipReason::Disabled => None,
        SkipReason::SameId => Some(crate::t!("settings-plugins-not-loaded-same-id")),
        SkipReason::AsksForCapabilities => {
            Some(crate::t!("settings-plugins-not-loaded-capabilities"))
        }
        SkipReason::Missing(names) => Some(crate::t!(
            "settings-plugins-not-loaded-missing",
            names = names.join(", ")
        )),
    }
}

impl SettingsWidget for PluginListWidget {
    type View = PluginsPageView;

    fn search_terms(&self) -> &str {
        &self.search_terms
    }

    fn render(
        &self,
        view: &Self::View,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let mut list = Flex::column();
        for (plugin, row) in view.plugins.iter().zip(&view.rows) {
            let runs = PluginRuns::as_ref(app).of_plugin(&plugin.id).collect();
            list.add_child(render_plugin(plugin, row, runs, appearance));
        }
        list.finish()
    }
}

fn render_plugin(
    plugin: &PluginInfo,
    row: &PluginRow,
    mut runs: Vec<&PluginRun>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let origin = match plugin.origin {
        Origin::Bundled => crate::t!("settings-plugins-origin-bundled"),
        Origin::User => crate::t!("settings-plugins-origin-user"),
    };
    let (id, enabled) = (plugin.id.clone(), plugin.enabled);
    let switch = appearance
        .ui_builder()
        .switch(row.switch_state.clone())
        .check(enabled)
        .build()
        .on_click(move |ctx, _, _| {
            ctx.dispatch_typed_action(PluginsPageAction::SetEnabled {
                id: id.clone(),
                enabled: !enabled,
            });
        })
        .finish();
    let mut column = Flex::column().with_child(render_body_item::<PluginsPageAction>(
        format!("{} {} · {origin}", plugin.name, plugin.version),
        None,
        LocalOnlyIconState::Hidden,
        ToggleState::Enabled,
        appearance,
        switch,
        (!plugin.description.is_empty()).then(|| plugin.description.clone()),
    ));
    if let Some(reason) = plugin.not_loaded.as_ref().and_then(not_loaded_text) {
        column.add_child(render_note(reason, appearance));
    }
    for error in &plugin.migration_errors {
        column.add_child(render_error(
            crate::t!("settings-plugins-migration-failed", error = error.as_str()),
            appearance,
        ));
    }
    for (setting, switch_state) in plugin.settings.iter().zip(&row.setting_switch_states) {
        let (id, key, enabled) = (plugin.id.clone(), setting.key.clone(), setting.enabled);
        let switch = appearance
            .ui_builder()
            .switch(switch_state.clone())
            .check(enabled)
            .build()
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(PluginsPageAction::SetSetting {
                    id: id.clone(),
                    key: key.clone(),
                    enabled: !enabled,
                });
            })
            .finish();
        column.add_child(
            Container::new(render_body_item::<PluginsPageAction>(
                setting.title.clone(),
                None,
                LocalOnlyIconState::Hidden,
                ToggleState::Enabled,
                appearance,
                switch,
                (!setting.description.is_empty()).then(|| setting.description.clone()),
            ))
            .with_margin_left(SETTING_LEFT_MARGIN)
            .finish(),
        );
    }
    // A plugin that is not loaded can't be called.
    if plugin.not_loaded.is_none() {
        for (action, mouse_state) in plugin.actions.iter().zip(&row.action_button_states) {
            if let Some(running) = runs.iter().position(|run| run.hook == action.hook) {
                let start = appearance
                    .ui_builder()
                    .button(ButtonVariant::Secondary, mouse_state.clone())
                    .with_text_label(action.title.clone())
                    .disabled()
                    .build()
                    .finish();
                column.add_child(render_run(Some(start), runs.remove(running), appearance));
                continue;
            }
            let workspace_action = WorkspaceAction::RunPluginAction {
                plugin: plugin.id.clone(),
                hook: action.hook.clone(),
                title: action.title.clone(),
            };
            let button = appearance
                .ui_builder()
                .button(ButtonVariant::Secondary, mouse_state.clone())
                .with_text_label(action.title.clone())
                .build()
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(workspace_action.clone());
                })
                .finish();
            let button =
                SavePosition::new(button, &start_button_position_id(&plugin.id, &action.hook));
            column.add_child(render_button_row(
                button.finish(),
                action.description.clone(),
                appearance,
            ));
        }
    }
    // What the application called the plugin for by itself.
    for run in runs {
        column.add_child(render_run(None, run, appearance));
    }
    Container::new(column.finish())
        .with_margin_bottom(PLUGIN_BOTTOM_MARGIN)
        .finish()
}

/// Where the button that starts `hook` of a plugin is, for whoever has to find it on the screen.
pub(crate) fn start_button_position_id(plugin: &str, hook: &str) -> String {
    format!("plugin_start:{plugin}:{hook}")
}

/// The same for the button that stops it.
pub(crate) fn stop_button_position_id(plugin: &str, hook: &str) -> String {
    format!("plugin_stop:{plugin}:{hook}")
}

/// A call that runs: the button that started it, if one did, a button that stops it, and how it
/// is going.
fn render_run(
    start: Option<Box<dyn Element>>,
    run: &PluginRun,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let id = run.id;
    let stop = appearance
        .ui_builder()
        .button(ButtonVariant::Secondary, run.stop_button_state.clone())
        .with_text_label(crate::t!("common-stop"))
        .build()
        .on_click(move |ctx, _, _| {
            ctx.dispatch_typed_action(WorkspaceAction::StopPluginRun(id));
        })
        .finish();
    let state = if run.state == RunState::NotResponding {
        let status = appearance
            .ui_builder()
            .paragraph(crate::t!("plugins-not-responding"))
            .with_style(UiComponentStyles {
                font_color: Some(appearance.theme().ui_warning_color()),
                font_size: Some(12.),
                ..Default::default()
            })
            .build()
            .finish();
        let note = render_note(crate::t!("plugins-not-responding-note"), appearance);
        Flex::column()
            .with_child(status)
            .with_child(Container::new(note).with_margin_top(2.).finish())
            .finish()
    } else {
        render_note(crate::t!("plugins-running"), appearance)
    };
    let mut row = Flex::row().with_cross_axis_alignment(CrossAxisAlignment::Center);
    if let Some(start) = start {
        row.add_child(Container::new(start).with_margin_right(8.).finish());
    }
    let stop = SavePosition::new(stop, &stop_button_position_id(&run.plugin, &run.hook));
    row.add_child(stop.finish());
    row.add_child(
        Shrinkable::new(1., Container::new(state).with_margin_left(12.).finish()).finish(),
    );
    Container::new(row.finish()).with_margin_top(8.).finish()
}

/// The directories that hold a manifest ZapNG can't use, each with the reason.
struct UnusablePluginsWidget;

impl SettingsWidget for UnusablePluginsWidget {
    type View = PluginsPageView;

    fn search_terms(&self) -> &str {
        "plugins unusable rejected manifest error"
    }

    fn render(
        &self,
        view: &Self::View,
        appearance: &Appearance,
        _app: &AppContext,
    ) -> Box<dyn Element> {
        if view.unusable.is_empty() {
            return Flex::column().finish();
        }
        let mut column = Flex::column().with_child(render_body_item::<PluginsPageAction>(
            crate::t!("settings-plugins-unusable-title"),
            None,
            LocalOnlyIconState::Hidden,
            ToggleState::Enabled,
            appearance,
            Flex::row().finish(),
            None,
        ));
        for unusable in &view.unusable {
            column.add_child(render_note(
                format!("{}: {}", unusable.dir, unusable.reason),
                appearance,
            ));
        }
        Container::new(column.finish())
            .with_margin_bottom(PLUGIN_BOTTOM_MARGIN)
            .finish()
    }
}

/// Restoring the factory settings. The workspace asks before anything is removed.
#[derive(Default)]
struct FactoryResetWidget {
    button_state: MouseStateHandle,
}

impl SettingsWidget for FactoryResetWidget {
    type View = PluginsPageView;

    fn search_terms(&self) -> &str {
        "restore factory settings reset erase everything new install"
    }

    fn render(
        &self,
        _view: &Self::View,
        appearance: &Appearance,
        _app: &AppContext,
    ) -> Box<dyn Element> {
        let button = appearance
            .ui_builder()
            .button(ButtonVariant::Secondary, self.button_state.clone())
            .with_text_label(crate::t!("factory-reset-button"))
            .with_style(UiComponentStyles::default().set_padding(Coords::uniform(6.)))
            .build()
            .on_click(|ctx, _, _| {
                ctx.dispatch_typed_action(WorkspaceAction::RestoreFactorySettings);
            })
            .finish();
        render_body_item::<PluginsPageAction>(
            crate::t!("factory-reset-title"),
            None,
            LocalOnlyIconState::Hidden,
            ToggleState::Enabled,
            appearance,
            button,
            Some(crate::t!("factory-reset-description")),
        )
    }
}

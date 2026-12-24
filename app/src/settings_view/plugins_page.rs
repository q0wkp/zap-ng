// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The plugin settings: the plugins on this machine, each with a switch that turns it on or
//! off, a switch for every setting of its manifest and a button for whatever the manifest
//! offers to start from here; restoring the factory settings; and a page for each plugin alone,
//! which holds what the user can set about it.

use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::color::internal_colors;
use warpui::elements::{
    ConstrainedBox, Container, CrossAxisAlignment, Element, Empty, Flex, MouseStateHandle,
    ParentElement, SavePosition, Shrinkable,
};
use warpui::platform::Cursor;
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::ui_components::switch::SwitchStateHandle;
use warpui::{AppContext, Entity, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle};

use super::settings_page::{
    MatchData, PageType, SettingsPageMeta, SettingsPageViewHandle, SettingsWidget,
    render_body_item, render_page_title,
};
use super::{LocalOnlyIconState, SettingsSection, ToggleState};
use crate::editor::{EditorView, Event as EditorEvent, SingleLineEditorOptions, TextOptions};
use crate::plugins::{
    self, BadMemoryLimit, MemoryLimit, Origin, PluginInfo, PluginRun, PluginRuns, RunState,
    SkipReason, UnusablePlugin,
};
use crate::ui_components::buttons::icon_button;
use crate::user_config::{WarpConfig, WarpConfigUpdateEvent};
use crate::workspace::WorkspaceAction;

/// The space between a plugin and the next one.
const PLUGIN_BOTTOM_MARGIN: f32 = 24.;

/// How far a plugin's own settings stand in from its name.
const SETTING_LEFT_MARGIN: f32 = 16.;

/// The width of the field for an amount of memory.
const MEMORY_LIMIT_WIDTH: f32 = 160.;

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
    /// Show the page of the plugin with this id, or with `None` the list of all.
    Open(Option<String>),
    /// Turn the memory limit of the open plugin on or off.
    LimitMemory(bool),
}

pub struct PluginsPageView {
    page: PageType<Self>,
    /// The page of a single plugin.
    plugin_page: PageType<Self>,
    /// The id of the plugin whose page is shown; `None` for the list of all.
    open: Option<String>,
    memory_limit_editor: ViewHandle<EditorView>,
    /// Why the text of that field is no limit.
    bad_memory_limit: Option<BadMemoryLimit>,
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
                let limit = view.open_memory_limit();
                view.set_plugins(plugins, unusable);
                if view.open_memory_limit() != limit {
                    view.show_memory_limit(ctx);
                }
                ctx.notify();
            }
        });
        ctx.subscribe_to_model(&PluginRuns::handle(ctx), |_, _, _, ctx| ctx.notify());
        let memory_limit_editor = ctx.add_typed_action_view(|ctx| {
            let appearance = Appearance::as_ref(ctx);
            let options = SingleLineEditorOptions {
                text: TextOptions {
                    font_size_override: Some(appearance.ui_font_size()),
                    font_family_override: Some(appearance.ui_font_family()),
                    ..Default::default()
                },
                ..Default::default()
            };
            EditorView::single_line(options, ctx)
        });
        ctx.subscribe_to_view(&memory_limit_editor, |view, _, event, ctx| match event {
            EditorEvent::Edited(_) => {
                view.bad_memory_limit = view.typed_memory_limit(ctx).err();
                ctx.notify();
            }
            EditorEvent::Enter | EditorEvent::Blurred => view.save_memory_limit(ctx),
            _ => {}
        });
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
            plugin_page: PageType::new_uncategorized(
                vec![Box::new(PluginPageWidget::default())],
                None,
            ),
            open: None,
            memory_limit_editor,
            bad_memory_limit: None,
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
                page_button_state: MouseStateHandle::default(),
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

    /// Shows the page of the plugin `id`.
    pub(super) fn open_plugin(&mut self, id: &str, ctx: &mut ViewContext<Self>) {
        self.open = Some(id.to_owned());
        self.show_memory_limit(ctx);
        ctx.notify();
    }

    /// The plugin whose page is shown; `None` for the list, also once that plugin is gone.
    fn open_plugin_info(&self) -> Option<&PluginInfo> {
        let open = self.open.as_ref()?;
        self.plugins.iter().find(|plugin| plugin.id == *open)
    }

    fn open_memory_limit(&self) -> Option<MemoryLimit> {
        self.open_plugin_info()?.memory_limit
    }

    /// Puts the memory limit that is set into its field.
    fn show_memory_limit(&mut self, ctx: &mut ViewContext<Self>) {
        let text = self
            .open_memory_limit()
            .map(|limit| limit.to_string())
            .unwrap_or_default();
        self.bad_memory_limit = None;
        self.memory_limit_editor.update(ctx, |editor, ctx| {
            if editor.buffer_text(ctx) != text {
                editor.set_buffer_text(&text, ctx);
            }
        });
    }

    fn typed_memory_limit(&self, ctx: &AppContext) -> Result<MemoryLimit, BadMemoryLimit> {
        self.memory_limit_editor
            .as_ref(ctx)
            .buffer_text(ctx)
            .parse()
    }

    /// Sets the limit the field holds, if it holds one.
    fn save_memory_limit(&mut self, ctx: &mut ViewContext<Self>) {
        // The field is left also when the limit is turned off and when the page is.
        let (Some(id), Some(set)) = (self.open.clone(), self.open_memory_limit()) else {
            return;
        };
        match self.typed_memory_limit(ctx) {
            Ok(limit) => {
                if limit != set {
                    self.write(plugins::set_memory_limit(&id, Some(limit)), ctx);
                }
                self.show_memory_limit(ctx);
            }
            Err(bad) => self.bad_memory_limit = Some(bad),
        }
        ctx.notify();
    }

    /// Takes in a change that was written to `zap-ng.toml`.
    fn write(&mut self, written: anyhow::Result<()>, ctx: &mut ViewContext<Self>) {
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
            PluginsPageAction::Open(Some(id)) => return self.open_plugin(id, ctx),
            PluginsPageAction::Open(None) => {
                self.save_memory_limit(ctx);
                self.open = None;
                ctx.notify();
                return;
            }
            PluginsPageAction::LimitMemory(on) => {
                let Some(id) = self.open.clone() else { return };
                let limit = on.then_some(MemoryLimit::DEFAULT);
                self.write(plugins::set_memory_limit(&id, limit), ctx);
                self.show_memory_limit(ctx);
                if *on {
                    ctx.focus(&self.memory_limit_editor);
                    self.memory_limit_editor
                        .update(ctx, |editor, ctx| editor.select_all(ctx));
                }
                return;
            }
        };
        self.write(written, ctx);
    }
}

impl View for PluginsPageView {
    fn ui_name() -> &'static str {
        "PluginsSettingsPage"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        if self.open_plugin_info().is_some() {
            self.plugin_page.render(self, app)
        } else {
            self.page.render(self, app)
        }
    }
}

impl SettingsPageMeta for PluginsPageView {
    fn section() -> SettingsSection {
        SettingsSection::Plugins
    }

    fn should_render(&self, _ctx: &AppContext) -> bool {
        true
    }

    fn on_page_selected(&mut self, _allow_steal_focus: bool, ctx: &mut ViewContext<Self>) {
        self.open = None;
        ctx.notify();
    }

    fn update_filter(&mut self, query: &str, ctx: &mut ViewContext<Self>) -> MatchData {
        if !query.is_empty() {
            // What is searched is the list.
            self.open = None;
        }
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
    page_button_state: MouseStateHandle,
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
    let open = PluginsPageAction::Open(Some(plugin.id.clone()));
    let button = appearance
        .ui_builder()
        .button(ButtonVariant::Secondary, row.page_button_state.clone())
        .with_text_label(crate::t!("settings-plugins-open-page"))
        .build()
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(open.clone()))
        .finish();
    let button = SavePosition::new(button, &page_button_position_id(&plugin.id));
    column.add_child(render_button_row(
        button.finish(),
        String::new(),
        appearance,
    ));
    // What the application called the plugin for by itself.
    for run in runs {
        column.add_child(render_run(None, run, appearance));
    }
    Container::new(column.finish())
        .with_margin_bottom(PLUGIN_BOTTOM_MARGIN)
        .finish()
}

/// Where the button that opens a plugin's own page is, for whoever has to find it on the screen.
pub(crate) fn page_button_position_id(plugin: &str) -> String {
    format!("plugin_page:{plugin}")
}

/// Where the switch of the memory limit, its field and the way back are on that page.
pub(crate) const MEMORY_LIMIT_SWITCH_POSITION_ID: &str = "plugin_memory_limit_switch";
pub(crate) const MEMORY_LIMIT_FIELD_POSITION_ID: &str = "plugin_memory_limit_field";
pub(crate) const BACK_BUTTON_POSITION_ID: &str = "plugin_page_back";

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

/// The page of a single plugin: its name with the way back to the list, and a row for each thing
/// the user can set about it.
#[derive(Default)]
struct PluginPageWidget {
    back_button_state: MouseStateHandle,
    memory_limit_switch_state: SwitchStateHandle,
}

impl PluginPageWidget {
    fn render_header(&self, plugin: &PluginInfo, appearance: &Appearance) -> Box<dyn Element> {
        let back = icon_button(
            appearance,
            Icon::ArrowLeft,
            false,
            self.back_button_state.clone(),
        )
        .build()
        .on_click(|ctx, _, _| ctx.dispatch_typed_action(PluginsPageAction::Open(None)))
        .with_cursor(Cursor::PointingHand)
        .finish();
        let title = appearance
            .ui_builder()
            .wrappable_text(plugin.name.clone(), true)
            .with_style(UiComponentStyles {
                font_size: Some(appearance.ui_font_size() * 23. / 12.),
                font_color: Some(appearance.theme().active_ui_text_color().into()),
                ..Default::default()
            })
            .build()
            .finish();
        let row = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(SavePosition::new(back, BACK_BUTTON_POSITION_ID).finish())
            .with_child(
                Shrinkable::new(1., Container::new(title).with_margin_left(8.).finish()).finish(),
            );
        Container::new(row.finish())
            .with_margin_bottom(PLUGIN_BOTTOM_MARGIN)
            .finish()
    }

    /// The memory limit: a switch, and once it is on a field for the amount.
    fn render_memory_limit(
        &self,
        view: &PluginsPageView,
        plugin: &PluginInfo,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let limited = plugin.memory_limit.is_some();
        let switch = appearance
            .ui_builder()
            .switch(self.memory_limit_switch_state.clone())
            .check(limited)
            .build()
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(PluginsPageAction::LimitMemory(!limited));
            })
            .finish();
        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Start)
            .with_child(render_body_item::<PluginsPageAction>(
                crate::t!("settings-plugins-memory-limit"),
                None,
                LocalOnlyIconState::Hidden,
                ToggleState::Enabled,
                appearance,
                SavePosition::new(switch, MEMORY_LIMIT_SWITCH_POSITION_ID).finish(),
                None,
            ));
        if limited {
            let field = appearance
                .ui_builder()
                .text_input(view.memory_limit_editor.clone())
                .with_style(UiComponentStyles {
                    padding: Some(Coords::uniform(8.)),
                    background: Some(appearance.theme().surface_2().into()),
                    border_color: view
                        .bad_memory_limit
                        .map(|_| appearance.theme().ui_error_color().into()),
                    ..Default::default()
                })
                .build()
                .finish();
            let field = ConstrainedBox::new(field)
                .with_width(MEMORY_LIMIT_WIDTH)
                .finish();
            column.add_child(SavePosition::new(field, MEMORY_LIMIT_FIELD_POSITION_ID).finish());
        }
        if let (true, Some(bad)) = (limited, view.bad_memory_limit) {
            let reason = match bad {
                BadMemoryLimit::NoAmount => crate::t!("settings-plugins-memory-limit-no-amount"),
                BadMemoryLimit::TooMuch => crate::t!("settings-plugins-memory-limit-too-much"),
            };
            column.add_child(
                Container::new(render_error(reason, appearance))
                    .with_margin_top(4.)
                    .finish(),
            );
        }
        column.finish()
    }
}

impl SettingsWidget for PluginPageWidget {
    type View = PluginsPageView;

    fn search_terms(&self) -> &str {
        "plugin memory limit"
    }

    fn render(
        &self,
        view: &Self::View,
        appearance: &Appearance,
        _app: &AppContext,
    ) -> Box<dyn Element> {
        let Some(plugin) = view.open_plugin_info() else {
            return Empty::new().finish();
        };
        Flex::column()
            .with_child(self.render_header(plugin, appearance))
            .with_child(self.render_memory_limit(view, plugin, appearance))
            .finish()
    }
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

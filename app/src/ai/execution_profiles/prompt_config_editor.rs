// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The editor of a prompt configuration, shown inside the profile editor.
//!
//! It lists the sections the agent system prompt is assembled from, with the user's changes laid
//! over the default configuration: each can be turned off, reworded, moved and given another
//! condition, sections can be added, and model rules say which models have which traits. Save
//! writes only what differs from the default, as a file in the custom prompts directory (see
//! [`crate::ai::agent_providers::system_prompt`] for the format); the same file can be edited
//! as text.

use std::collections::HashMap;
use std::path::PathBuf;

use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::color::internal_colors;
use warpui::elements::{
    Border, ChildView, ClippedScrollStateHandle, ClippedScrollable, ConstrainedBox, Container,
    CornerRadius, CrossAxisAlignment, Fill, Flex, Hoverable, MainAxisAlignment, MainAxisSize,
    MouseStateHandle, ParentElement, Radius, ScrollbarWidth, Shrinkable, Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::platform::Cursor;
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::ui_components::switch::SwitchStateHandle;
use warpui::{
    AppContext, Element, Entity, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle,
};

use crate::ai::agent_providers::custom_prompts;
use crate::ai::agent_providers::prompt_config_form::{PromptConfigForm, parse_id_patterns};
use crate::ai::agent_providers::system_prompt::{ModelRule, PromptConfig, ToolCalls, When};
use crate::editor::{
    EditorOptions, EditorView, EnterAction, EnterSettings, Event as EditorEvent, InteractionState,
    SingleLineEditorOptions, TextColors, TextOptions,
};
use crate::settings::AgentProviderApiType;
use crate::view_components::action_button::{
    ActionButton, ButtonSize, DangerSecondaryTheme, NakedTheme, PrimaryTheme, SecondaryTheme,
};
use crate::view_components::{
    Dropdown, DropdownItem, SubmittableTextInput, SubmittableTextInputEvent,
};
use crate::workspace::WorkspaceAction;

/// The most a section's text box grows before it scrolls.
const TEXT_MAX_HEIGHT: f32 = 320.;
const TEXT_MIN_HEIGHT: f32 = 60.;
const ORDER_FIELD_WIDTH: f32 = 90.;
const DROPDOWN_WIDTH: f32 = 220.;

#[derive(Debug, Clone)]
pub enum PromptConfigEditorEvent {
    /// The configuration was written as the file `relative` of the custom prompts directory.
    Saved {
        relative: String,
    },
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PromptConfigEditorAction {
    Save,
    Close,
    EditFile,
    /// Shows the section's fields, or hides them when it is the one shown.
    ToggleSection(String),
    SetEnabled {
        name: String,
        enabled: bool,
    },
    SetWhen(When),
    /// Puts the shown section back as the default has it, or removes it when the user added it.
    ResetSection,
    SetRuleApi(Option<AgentProviderApiType>),
    SetRuleToolCalls(ToolCalls),
    ToggleRuleTrait(RuleTrait),
    AddRule,
    RemoveRule(usize),
}

/// The on-or-off traits of a model rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleTrait {
    Persistence,
    ResponseChannels,
    Lean,
}

/// What the three editors of the view are for.
#[derive(Debug, Clone, Copy)]
enum Field {
    Name,
    Text,
    Order,
    RulePatterns,
}

pub struct PromptConfigEditorView {
    dir: PathBuf,
    /// The file being edited, relative to `dir`; `None` for a configuration not yet saved.
    file: Option<String>,
    form: PromptConfigForm,
    /// What the file holds, to tell whether there is anything to save.
    saved: PromptConfig,
    /// Why the file could not be read; the form is then not shown, so that saving cannot
    /// replace a file the user has to repair.
    load_error: Option<String>,
    save_error: Option<String>,
    /// The section whose fields are shown.
    selected: Option<String>,
    order_is_invalid: bool,
    /// The rule being put together in the "add a rule" row.
    new_rule: ModelRule,

    name_editor: ViewHandle<EditorView>,
    text_editor: ViewHandle<EditorView>,
    order_editor: ViewHandle<EditorView>,
    rule_patterns_editor: ViewHandle<EditorView>,
    when_dropdown: ViewHandle<Dropdown<PromptConfigEditorAction>>,
    rule_api_dropdown: ViewHandle<Dropdown<PromptConfigEditorAction>>,
    rule_tool_calls_dropdown: ViewHandle<Dropdown<PromptConfigEditorAction>>,
    add_section_input: ViewHandle<SubmittableTextInput>,
    save_button: ViewHandle<ActionButton>,
    close_button: ViewHandle<ActionButton>,
    edit_file_button: ViewHandle<ActionButton>,
    reset_button: ViewHandle<ActionButton>,
    remove_button: ViewHandle<ActionButton>,
    add_rule_button: ViewHandle<ActionButton>,

    text_scroll_state: ClippedScrollStateHandle,
    section_switches: HashMap<String, SwitchStateHandle>,
    section_mouse_states: HashMap<String, MouseStateHandle>,
    rule_mouse_states: Vec<MouseStateHandle>,
    rule_trait_switches: [SwitchStateHandle; 3],
}

fn text_options(appearance: &Appearance, monospace: bool) -> TextOptions {
    let theme = appearance.theme();
    TextOptions {
        font_size_override: Some(appearance.ui_font_size()),
        font_family_override: Some(if monospace {
            appearance.monospace_font_family()
        } else {
            appearance.ui_font_family()
        }),
        text_colors_override: Some(TextColors {
            default_color: theme.active_ui_text_color(),
            disabled_color: theme.disabled_ui_text_color(),
            hint_color: theme.disabled_ui_text_color(),
        }),
        ..Default::default()
    }
}

fn when_label(when: When) -> String {
    match when {
        When::Always => crate::t!("prompt-config-editor-when-always"),
        When::Full => crate::t!("prompt-config-editor-when-full"),
        When::Lean => crate::t!("prompt-config-editor-when-lean"),
        When::ParallelToolCalls => crate::t!("prompt-config-editor-when-parallel-tool-calls"),
        When::SerialToolCalls => crate::t!("prompt-config-editor-when-serial-tool-calls"),
        When::Persistence => crate::t!("prompt-config-editor-when-persistence"),
        When::ResponseChannels => crate::t!("prompt-config-editor-when-response-channels"),
    }
}

fn tool_calls_label(tool_calls: ToolCalls) -> String {
    match tool_calls {
        ToolCalls::Parallel => crate::t!("prompt-config-editor-tool-calls-parallel"),
        ToolCalls::Serial => crate::t!("prompt-config-editor-tool-calls-serial"),
    }
}

fn rule_trait_label(rule_trait: RuleTrait) -> String {
    match rule_trait {
        RuleTrait::Persistence => crate::t!("prompt-config-editor-trait-persistence"),
        RuleTrait::ResponseChannels => crate::t!("prompt-config-editor-trait-response-channels"),
        RuleTrait::Lean => crate::t!("prompt-config-editor-trait-lean"),
    }
}

const API_TYPES: [AgentProviderApiType; 6] = [
    AgentProviderApiType::OpenAi,
    AgentProviderApiType::OpenAiResp,
    AgentProviderApiType::Gemini,
    AgentProviderApiType::Anthropic,
    AgentProviderApiType::Ollama,
    AgentProviderApiType::DeepSeek,
];

fn api_label(api: Option<AgentProviderApiType>) -> String {
    match api {
        None => crate::t!("prompt-config-editor-api-any"),
        Some(AgentProviderApiType::OpenAi) => "OpenAI Chat Completions".to_owned(),
        Some(AgentProviderApiType::OpenAiResp) => "OpenAI Responses".to_owned(),
        Some(AgentProviderApiType::Gemini) => "Gemini".to_owned(),
        Some(AgentProviderApiType::Anthropic) => "Anthropic".to_owned(),
        Some(AgentProviderApiType::Ollama) => "Ollama".to_owned(),
        Some(AgentProviderApiType::DeepSeek) => "DeepSeek".to_owned(),
    }
}

impl PromptConfigEditorView {
    /// An editor of the configuration file `file` of `dir`, or of a new configuration, which
    /// starts as the default.
    pub fn new(dir: PathBuf, file: Option<String>, ctx: &mut ViewContext<Self>) -> Self {
        let (config, load_error) = match &file {
            Some(relative) => match custom_prompts::read_config(&dir, relative)
                .and_then(|config| PromptConfigForm::new(&config).map(|_| config))
            {
                Ok(config) => (config, None),
                Err(e) => (PromptConfig::default(), Some(format!("{e:#}"))),
            },
            None => (PromptConfig::default(), None),
        };
        let form = PromptConfigForm::new(&config)
            .expect("a configuration checked above, or the empty one, resolves");

        let single_line = |ctx: &mut ViewContext<Self>, field: Field, placeholder: String| {
            let editor = ctx.add_typed_action_view(move |ctx| {
                let options = SingleLineEditorOptions {
                    clear_selections_on_blur: true,
                    text: text_options(Appearance::as_ref(ctx), false),
                    ..Default::default()
                };
                let mut editor = EditorView::single_line(options, ctx);
                // A blank placeholder keeps the line's height in an empty field.
                editor.set_placeholder_text(
                    if placeholder.is_empty() {
                        " ".to_owned()
                    } else {
                        placeholder
                    },
                    ctx,
                );
                editor
            });
            ctx.subscribe_to_view(&editor, move |me, _, event, ctx| {
                me.handle_editor_event(field, event, ctx);
            });
            editor
        };
        let name_editor = single_line(
            ctx,
            Field::Name,
            crate::t!("prompt-config-editor-name-placeholder"),
        );
        let order_editor = single_line(ctx, Field::Order, String::new());
        let rule_patterns_editor = single_line(
            ctx,
            Field::RulePatterns,
            crate::t!("prompt-config-editor-rule-patterns-placeholder"),
        );

        let text_editor = ctx.add_typed_action_view(|ctx| {
            let options = EditorOptions {
                text: text_options(Appearance::as_ref(ctx), true),
                soft_wrap: true,
                autogrow: true,
                supports_vim_mode: false,
                clear_selections_on_blur: true,
                enter_settings: EnterSettings {
                    enter: EnterAction::InsertNewLineIfMultiLine,
                    shift_enter: EnterAction::InsertNewLineIfMultiLine,
                    alt_enter: EnterAction::InsertNewLineIfMultiLine,
                    ..Default::default()
                },
                ..Default::default()
            };
            EditorView::new(options, ctx)
        });
        ctx.subscribe_to_view(&text_editor, |me, _, event, ctx| {
            me.handle_editor_event(Field::Text, event, ctx);
        });

        let dropdown = |ctx: &mut ViewContext<Self>,
                        items: Vec<DropdownItem<PromptConfigEditorAction>>| {
            ctx.add_typed_action_view(move |ctx| {
                let mut dropdown = Dropdown::new(ctx);
                dropdown.set_menu_width(DROPDOWN_WIDTH, ctx);
                dropdown.set_items(items, ctx);
                dropdown
            })
        };
        let when_dropdown = dropdown(
            ctx,
            When::ALL
                .into_iter()
                .map(|when| {
                    DropdownItem::new(when_label(when), PromptConfigEditorAction::SetWhen(when))
                })
                .collect(),
        );
        let rule_api_dropdown = dropdown(
            ctx,
            std::iter::once(None)
                .chain(API_TYPES.into_iter().map(Some))
                .map(|api| {
                    DropdownItem::new(api_label(api), PromptConfigEditorAction::SetRuleApi(api))
                })
                .collect(),
        );
        let rule_tool_calls_dropdown = dropdown(
            ctx,
            [ToolCalls::Parallel, ToolCalls::Serial]
                .into_iter()
                .map(|tool_calls| {
                    DropdownItem::new(
                        tool_calls_label(tool_calls),
                        PromptConfigEditorAction::SetRuleToolCalls(tool_calls),
                    )
                })
                .collect(),
        );

        let add_section_input = ctx.add_typed_action_view(|ctx| {
            let mut input = SubmittableTextInput::new(ctx);
            input.set_placeholder_text(
                crate::t!("prompt-config-editor-add-section-placeholder"),
                ctx,
            );
            input
        });
        ctx.subscribe_to_view(&add_section_input, |me, _, event, ctx| {
            if let SubmittableTextInputEvent::Submit(name) = event {
                me.add_section(name.trim(), ctx);
            }
        });

        let button = |ctx: &mut ViewContext<Self>,
                      button: ActionButton,
                      action: PromptConfigEditorAction| {
            ctx.add_typed_action_view(move |_| {
                button
                    .with_size(ButtonSize::Small)
                    .on_click(move |ctx| ctx.dispatch_typed_action(action.clone()))
            })
        };
        let save_button = button(
            ctx,
            ActionButton::new(crate::t!("common-save"), PrimaryTheme).with_icon(Icon::Check),
            PromptConfigEditorAction::Save,
        );
        let close_button = button(
            ctx,
            ActionButton::new(crate::t!("common-close"), SecondaryTheme),
            PromptConfigEditorAction::Close,
        );
        let edit_file_button = button(
            ctx,
            ActionButton::new(crate::t!("prompt-config-editor-edit-file"), NakedTheme)
                .with_icon(Icon::Code2)
                .with_tooltip(crate::t!("prompt-config-editor-edit-file-tooltip")),
            PromptConfigEditorAction::EditFile,
        );
        let reset_button = button(
            ctx,
            ActionButton::new(
                crate::t!("prompt-config-editor-reset-section"),
                SecondaryTheme,
            ),
            PromptConfigEditorAction::ResetSection,
        );
        let remove_button = button(
            ctx,
            ActionButton::new(
                crate::t!("prompt-config-editor-remove-section"),
                DangerSecondaryTheme,
            )
            .with_icon(Icon::Trash),
            PromptConfigEditorAction::ResetSection,
        );
        let add_rule_button = button(
            ctx,
            ActionButton::new(crate::t!("prompt-config-editor-add-rule"), SecondaryTheme)
                .with_icon(Icon::Plus),
            PromptConfigEditorAction::AddRule,
        );

        let mut view = Self {
            dir,
            file,
            form,
            saved: config,
            load_error,
            save_error: None,
            selected: None,
            order_is_invalid: false,
            new_rule: ModelRule::default(),
            name_editor,
            text_editor,
            order_editor,
            rule_patterns_editor,
            when_dropdown,
            rule_api_dropdown,
            rule_tool_calls_dropdown,
            add_section_input,
            save_button,
            close_button,
            edit_file_button,
            reset_button,
            remove_button,
            add_rule_button,
            text_scroll_state: Default::default(),
            section_switches: HashMap::new(),
            section_mouse_states: HashMap::new(),
            rule_mouse_states: Vec::new(),
            rule_trait_switches: Default::default(),
        };
        if let Some(relative) = view.file.clone() {
            let name = custom_prompts::config_display_name(&relative).to_owned();
            view.name_editor.update(ctx, |editor, ctx| {
                editor.system_reset_buffer_text(&name, ctx);
                editor.set_interaction_state(InteractionState::Disabled, ctx);
            });
        }
        view.sync_new_rule_controls(ctx);
        view.sync(ctx);
        view
    }

    /// The file being edited, relative to the custom prompts directory, once it is saved.
    pub fn file(&self) -> Option<&str> {
        self.file.as_deref()
    }

    pub fn form(&self) -> &PromptConfigForm {
        &self.form
    }

    /// Whether there is anything Save would write.
    pub fn is_dirty(&self) -> bool {
        self.file.is_none() || self.form.to_config() != self.saved
    }

    /// Brings the per-row state and the buttons in line with the form.
    fn sync(&mut self, ctx: &mut ViewContext<Self>) {
        for section in self.form.sections() {
            self.section_switches
                .entry(section.name.clone())
                .or_default();
            self.section_mouse_states
                .entry(section.name.clone())
                .or_default();
        }
        self.rule_mouse_states
            .resize_with(self.form.own_rules().len(), Default::default);
        let can_save = self.load_error.is_none() && self.is_dirty();
        self.save_button.update(ctx, |button, ctx| {
            button.set_disabled(!can_save, ctx);
        });
        ctx.notify();
    }

    fn sync_new_rule_controls(&mut self, ctx: &mut ViewContext<Self>) {
        let api = self.new_rule.api;
        self.rule_api_dropdown.update(ctx, |dropdown, ctx| {
            dropdown.set_selected_by_action(PromptConfigEditorAction::SetRuleApi(api), ctx);
        });
        let tool_calls = self.new_rule.tool_calls;
        self.rule_tool_calls_dropdown.update(ctx, |dropdown, ctx| {
            dropdown.set_selected_by_action(
                PromptConfigEditorAction::SetRuleToolCalls(tool_calls),
                ctx,
            );
        });
    }

    /// Shows the fields of `name`, filled from the form.
    fn select(&mut self, name: Option<String>, ctx: &mut ViewContext<Self>) {
        self.selected = name;
        self.order_is_invalid = false;
        let Some(section) = self
            .selected
            .as_deref()
            .and_then(|name| self.form.section(name))
            .cloned()
        else {
            self.selected = None;
            ctx.notify();
            return;
        };
        self.text_editor.update(ctx, |editor, ctx| {
            editor.system_reset_buffer_text(&section.text, ctx);
        });
        self.order_editor.update(ctx, |editor, ctx| {
            editor.system_reset_buffer_text(&section.order.to_string(), ctx);
        });
        self.when_dropdown.update(ctx, |dropdown, ctx| {
            dropdown.set_selected_by_action(PromptConfigEditorAction::SetWhen(section.when), ctx);
        });
        ctx.notify();
    }

    fn handle_editor_event(
        &mut self,
        field: Field,
        event: &EditorEvent,
        ctx: &mut ViewContext<Self>,
    ) {
        if !matches!(event, EditorEvent::Edited(_)) {
            return;
        }
        match field {
            Field::Name | Field::RulePatterns => {
                self.save_error = None;
            }
            Field::Text => {
                let text = self.text_editor.as_ref(ctx).buffer_text(ctx);
                if let Some(name) = self.selected.clone() {
                    self.form.set_text(&name, &text);
                }
            }
            Field::Order => {
                let text = self.order_editor.as_ref(ctx).buffer_text(ctx);
                match (text.trim().parse::<i32>(), self.selected.clone()) {
                    (Ok(order), Some(name)) => {
                        self.order_is_invalid = false;
                        self.form.set_order(&name, order);
                    }
                    _ => self.order_is_invalid = true,
                }
            }
        }
        self.sync(ctx);
    }

    fn add_section(&mut self, name: &str, ctx: &mut ViewContext<Self>) {
        match self.form.add_section(name) {
            Ok(()) => {
                self.save_error = None;
                self.sync(ctx);
                self.select(Some(name.to_owned()), ctx);
            }
            Err(e) => {
                self.save_error = Some(format!("{e:#}"));
                ctx.notify();
            }
        }
    }

    fn save(&mut self, ctx: &mut ViewContext<Self>) {
        if self.load_error.is_some() {
            return;
        }
        let relative = match &self.file {
            Some(relative) => Ok(relative.clone()),
            None => {
                let name = self.name_editor.as_ref(ctx).buffer_text(ctx);
                custom_prompts::config_file_name(&name).and_then(|relative| {
                    if self.dir.join(&relative).exists() {
                        anyhow::bail!("there is already a configuration named {}", name.trim());
                    }
                    Ok(relative)
                })
            }
        };
        let config = self.form.to_config();
        let written = relative.and_then(|relative| {
            custom_prompts::save_config(&self.dir, &relative, &config).map(|()| relative)
        });
        match written {
            Ok(relative) => {
                self.saved = config;
                self.save_error = None;
                if self.file.is_none() {
                    self.name_editor.update(ctx, |editor, ctx| {
                        editor.set_interaction_state(InteractionState::Disabled, ctx);
                    });
                }
                self.file = Some(relative.clone());
                ctx.emit(PromptConfigEditorEvent::Saved { relative });
            }
            Err(e) => self.save_error = Some(format!("{e:#}")),
        }
        self.sync(ctx);
    }

    // -- Drawing -------------------------------------------------------------------------

    fn label(&self, appearance: &Appearance, text: String) -> Box<dyn Element> {
        Text::new(text, appearance.ui_font_family(), 13.)
            .with_color(appearance.theme().active_ui_text_color().into())
            .finish()
    }

    fn hint(&self, appearance: &Appearance, text: String) -> Box<dyn Element> {
        let theme = appearance.theme();
        Text::new(text, appearance.ui_font_family(), 11.)
            .with_color(theme.sub_text_color(theme.surface_1()).into())
            .finish()
    }

    fn error(&self, appearance: &Appearance, text: String) -> Box<dyn Element> {
        Text::new(
            text,
            appearance.ui_font_family(),
            appearance.ui_font_footnote(),
        )
        .with_color(appearance.theme().ui_error_color())
        .finish()
    }

    fn section_heading(&self, appearance: &Appearance, text: String) -> Box<dyn Element> {
        Container::new(
            Text::new(text, appearance.ui_font_family(), 12.)
                .with_color(appearance.theme().disabled_ui_text_color().into())
                .finish(),
        )
        .with_margin_top(16.)
        .with_margin_bottom(8.)
        .finish()
    }

    /// A small boxed word beside a row's name.
    fn chip(&self, appearance: &Appearance, text: String, accent: bool) -> Box<dyn Element> {
        let theme = appearance.theme();
        let color = if accent {
            theme.active_ui_text_color()
        } else {
            theme.sub_text_color(theme.surface_2())
        };
        Container::new(
            Text::new_inline(text, appearance.ui_font_family(), 11.)
                .with_color(color.into())
                .finish(),
        )
        .with_background(theme.surface_2())
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
        .with_horizontal_padding(6.)
        .with_vertical_padding(1.)
        .finish()
    }

    /// The box around a single-line field.
    fn input(
        &self,
        appearance: &Appearance,
        editor: &ViewHandle<EditorView>,
        invalid: bool,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let border = if invalid {
            theme.ui_error_color()
        } else {
            internal_colors::neutral_3(theme)
        };
        appearance
            .ui_builder()
            .text_input(editor.clone())
            .with_style(UiComponentStyles {
                padding: Some(Coords {
                    left: 10.,
                    right: 10.,
                    top: 6.,
                    bottom: 6.,
                }),
                background: Some(theme.surface_2().into()),
                border_color: Some(border.into()),
                border_width: Some(1.0),
                border_radius: Some(CornerRadius::with_all(Radius::Pixels(4.0))),
                ..Default::default()
            })
            .build()
            .finish()
    }

    fn render_header(&self, appearance: &Appearance) -> Box<dyn Element> {
        let title = Text::new(
            crate::t!("prompt-config-editor-title"),
            appearance.ui_font_family(),
            14.,
        )
        .with_style(Properties {
            weight: Weight::Bold,
            ..Default::default()
        })
        .with_color(appearance.theme().active_ui_text_color().into())
        .finish();
        let mut buttons = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.);
        if self.file.is_some() {
            buttons.add_child(ChildView::new(&self.edit_file_button).finish());
        }
        if self.load_error.is_none() {
            buttons.add_child(ChildView::new(&self.save_button).finish());
        }
        buttons.add_child(ChildView::new(&self.close_button).finish());
        Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(Shrinkable::new(1., title).finish())
            .with_child(buttons.finish())
            .finish()
    }

    fn render_name(&self, appearance: &Appearance) -> Box<dyn Element> {
        let dir = warp_core::paths::home_relative_path(&self.dir);
        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(4.)
            .with_child(self.label(appearance, crate::t!("prompt-config-editor-name")))
            .with_child(self.input(appearance, &self.name_editor, false))
            .with_child(self.hint(
                appearance,
                crate::t!("prompt-config-editor-name-desc", dir = dir),
            ));
        if let Some(error) = &self.save_error {
            column.add_child(self.error(appearance, error.clone()));
        }
        Container::new(column.finish())
            .with_margin_top(12.)
            .finish()
    }

    fn render_section_row(
        &self,
        appearance: &Appearance,
        name: &str,
        enabled: bool,
        when: When,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let expanded = self.selected.as_deref() == Some(name);
        let text_color = if enabled {
            theme.active_ui_text_color()
        } else {
            theme.disabled_ui_text_color()
        };
        let chevron = if expanded {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let font_family = appearance.monospace_font_family();
        let font_size = appearance.ui_font_size();
        let mut chips = vec![self.chip(appearance, when_label(when), false)];
        if !self.form.is_builtin(name) {
            chips.push(self.chip(
                appearance,
                crate::t!("prompt-config-editor-chip-added"),
                true,
            ));
        } else if self.form.is_changed(name) {
            chips.push(self.chip(
                appearance,
                crate::t!("prompt-config-editor-chip-changed"),
                true,
            ));
        }
        let mouse_state = self
            .section_mouse_states
            .get(name)
            .cloned()
            .unwrap_or_default();
        let row_name = name.to_owned();
        let action_name = name.to_owned();
        let title = Hoverable::new(mouse_state, move |_| {
            Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_main_axis_size(MainAxisSize::Min)
                .with_spacing(6.)
                .with_child(
                    ConstrainedBox::new(chevron.to_warpui_icon(text_color.into()).finish())
                        .with_width(font_size)
                        .with_height(font_size)
                        .finish(),
                )
                .with_child(
                    Text::new_inline(row_name.clone(), font_family, font_size)
                        .with_color(text_color.into())
                        .finish(),
                )
                .finish()
        })
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| {
            ctx.dispatch_typed_action(PromptConfigEditorAction::ToggleSection(action_name.clone()));
        })
        .finish();

        let switch_name = name.to_owned();
        let switch = appearance
            .ui_builder()
            .switch(self.section_switches.get(name).cloned().unwrap_or_default())
            .check(enabled)
            .build()
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(PromptConfigEditorAction::SetEnabled {
                    name: switch_name.clone(),
                    enabled: !enabled,
                });
            })
            .finish();

        let left = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_child(title)
            .with_children(chips)
            .finish();
        Container::new(
            Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(8.)
                .with_child(Shrinkable::new(1., left).finish())
                .with_child(switch)
                .finish(),
        )
        .with_vertical_padding(4.)
        .finish()
    }

    /// The fields of the shown section, under its row.
    fn render_section_fields(&self, appearance: &Appearance, name: &str) -> Box<dyn Element> {
        let theme = appearance.theme();
        let text_box = ConstrainedBox::new(
            Container::new(
                ClippedScrollable::vertical(
                    self.text_scroll_state.clone(),
                    ConstrainedBox::new(ChildView::new(&self.text_editor).finish())
                        .with_min_height(TEXT_MIN_HEIGHT)
                        .finish(),
                    ScrollbarWidth::Auto,
                    theme.nonactive_ui_detail().into(),
                    theme.active_ui_detail().into(),
                    Fill::None,
                )
                .finish(),
            )
            .with_background(theme.surface_2())
            .with_border(Border::all(1.).with_border_color(internal_colors::neutral_4(theme)))
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
            .with_padding_left(10.)
            .with_vertical_padding(6.)
            .finish(),
        )
        .with_max_height(TEXT_MAX_HEIGHT)
        .finish();

        let mut order_column = Flex::column()
            .with_spacing(4.)
            .with_child(self.label(appearance, crate::t!("prompt-config-editor-order")))
            .with_child(
                ConstrainedBox::new(self.input(
                    appearance,
                    &self.order_editor,
                    self.order_is_invalid,
                ))
                .with_width(ORDER_FIELD_WIDTH)
                .finish(),
            );
        if self.order_is_invalid {
            order_column
                .add_child(self.error(appearance, crate::t!("prompt-config-editor-order-invalid")));
        }
        let when_column = Flex::column()
            .with_spacing(4.)
            .with_child(self.label(appearance, crate::t!("prompt-config-editor-when")))
            .with_child(ChildView::new(&self.when_dropdown).finish())
            .finish();
        let mut controls = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Start)
            .with_spacing(16.)
            .with_child(order_column.finish())
            .with_child(when_column);
        if !self.form.is_builtin(name) {
            controls.add_child(
                Container::new(ChildView::new(&self.remove_button).finish())
                    .with_margin_top(20.)
                    .finish(),
            );
        } else if self.form.is_changed(name) {
            controls.add_child(
                Container::new(ChildView::new(&self.reset_button).finish())
                    .with_margin_top(20.)
                    .finish(),
            );
        }

        Container::new(
            Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_spacing(8.)
                .with_child(text_box)
                .with_child(self.hint(appearance, crate::t!("prompt-config-editor-text-desc")))
                .with_child(controls.finish())
                .with_child(self.hint(appearance, crate::t!("prompt-config-editor-order-desc")))
                .finish(),
        )
        .with_margin_left(20.)
        .with_margin_bottom(12.)
        .finish()
    }

    fn render_sections(&self, appearance: &Appearance) -> Box<dyn Element> {
        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(
                self.section_heading(appearance, crate::t!("prompt-config-editor-sections")),
            )
            .with_child(self.hint(appearance, crate::t!("prompt-config-editor-sections-desc")));
        for section in self.form.sections() {
            column.add_child(self.render_section_row(
                appearance,
                &section.name,
                section.enabled,
                section.when,
            ));
            if self.selected.as_deref() == Some(section.name.as_str()) {
                column.add_child(self.render_section_fields(appearance, &section.name));
            }
        }
        column.add_child(
            Container::new(ChildView::new(&self.add_section_input).finish())
                .with_margin_top(8.)
                .finish(),
        );
        column.finish()
    }

    /// A model rule as a row: the models it matches, then a chip for each trait it gives.
    fn render_rule(
        &self,
        appearance: &Appearance,
        rule: &ModelRule,
        own_index: Option<usize>,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let models = if rule.id_contains.is_empty() {
            crate::t!("prompt-config-editor-rule-any-model")
        } else {
            rule.id_contains.join(", ")
        };
        let color = if own_index.is_some() {
            theme.active_ui_text_color()
        } else {
            theme.disabled_ui_text_color()
        };
        let mut chips = Vec::new();
        if rule.api.is_some() {
            chips.push(self.chip(appearance, api_label(rule.api), false));
        }
        if rule.tool_calls == ToolCalls::Serial {
            chips.push(self.chip(appearance, tool_calls_label(ToolCalls::Serial), false));
        }
        for (on, rule_trait) in [
            (rule.persistence, RuleTrait::Persistence),
            (rule.response_channels, RuleTrait::ResponseChannels),
            (rule.lean, RuleTrait::Lean),
        ] {
            if on {
                chips.push(self.chip(appearance, rule_trait_label(rule_trait), false));
            }
        }
        let left = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_child(
                Text::new_inline(
                    models,
                    appearance.monospace_font_family(),
                    appearance.ui_font_size(),
                )
                .with_color(color.into())
                .finish(),
            )
            .with_children(chips)
            .finish();
        let mut row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_child(Shrinkable::new(1., left).finish());
        if let Some(index) = own_index {
            let mouse_state = self
                .rule_mouse_states
                .get(index)
                .cloned()
                .unwrap_or_default();
            row.add_child(
                appearance
                    .ui_builder()
                    .close_button(16., mouse_state)
                    .build()
                    .on_click(move |ctx, _, _| {
                        ctx.dispatch_typed_action(PromptConfigEditorAction::RemoveRule(index));
                    })
                    .finish(),
            );
        }
        Container::new(row.finish())
            .with_vertical_padding(4.)
            .finish()
    }

    fn render_new_rule(&self, appearance: &Appearance) -> Box<dyn Element> {
        let field = |label: String, control: Box<dyn Element>| {
            Flex::column()
                .with_spacing(4.)
                .with_child(self.label(appearance, label))
                .with_child(control)
                .finish()
        };
        let mut switches = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(16.);
        for (index, (on, rule_trait)) in [
            (self.new_rule.persistence, RuleTrait::Persistence),
            (self.new_rule.response_channels, RuleTrait::ResponseChannels),
            (self.new_rule.lean, RuleTrait::Lean),
        ]
        .into_iter()
        .enumerate()
        {
            let switch = appearance
                .ui_builder()
                .switch(self.rule_trait_switches[index].clone())
                .check(on)
                .build()
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(PromptConfigEditorAction::ToggleRuleTrait(
                        rule_trait,
                    ));
                })
                .finish();
            switches.add_child(
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(6.)
                    .with_child(switch)
                    .with_child(self.label(appearance, rule_trait_label(rule_trait)))
                    .finish(),
            );
        }
        Container::new(
            Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_spacing(8.)
                .with_child(field(
                    crate::t!("prompt-config-editor-rule-patterns"),
                    self.input(appearance, &self.rule_patterns_editor, false),
                ))
                .with_child(
                    Flex::row()
                        .with_cross_axis_alignment(CrossAxisAlignment::Start)
                        .with_spacing(16.)
                        .with_child(field(
                            crate::t!("prompt-config-editor-rule-api"),
                            ChildView::new(&self.rule_api_dropdown).finish(),
                        ))
                        .with_child(field(
                            crate::t!("prompt-config-editor-rule-tool-calls"),
                            ChildView::new(&self.rule_tool_calls_dropdown).finish(),
                        ))
                        .finish(),
                )
                .with_child(switches.finish())
                .with_child(
                    Flex::row()
                        .with_child(ChildView::new(&self.add_rule_button).finish())
                        .finish(),
                )
                .finish(),
        )
        .with_margin_top(8.)
        .with_margin_bottom(8.)
        .finish()
    }

    fn render_rules(&self, appearance: &Appearance) -> Box<dyn Element> {
        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(self.section_heading(appearance, crate::t!("prompt-config-editor-rules")))
            .with_child(self.hint(appearance, crate::t!("prompt-config-editor-rules-desc")));
        for (index, rule) in self.form.own_rules().iter().enumerate() {
            column.add_child(self.render_rule(appearance, rule, Some(index)));
        }
        column.add_child(self.render_new_rule(appearance));
        column.add_child(self.hint(appearance, crate::t!("prompt-config-editor-builtin-rules")));
        for rule in self.form.builtin_rules() {
            column.add_child(self.render_rule(appearance, rule, None));
        }
        column.finish()
    }
}

impl Entity for PromptConfigEditorView {
    type Event = PromptConfigEditorEvent;
}

impl View for PromptConfigEditorView {
    fn ui_name() -> &'static str {
        "PromptConfigEditorView"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(self.render_header(appearance))
            .with_child(self.render_name(appearance));
        match &self.load_error {
            Some(error) => column.add_child(
                Container::new(self.error(
                    appearance,
                    crate::t!("prompt-config-editor-load-error", error = error.clone()),
                ))
                .with_margin_top(12.)
                .finish(),
            ),
            None => {
                column.add_child(self.render_sections(appearance));
                column.add_child(self.render_rules(appearance));
            }
        }
        Container::new(column.finish())
            .with_background(theme.surface_1())
            .with_border(Border::all(1.).with_border_color(internal_colors::neutral_3(theme)))
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
            .with_uniform_padding(12.)
            .with_margin_bottom(16.)
            .finish()
    }
}

impl TypedActionView for PromptConfigEditorView {
    type Action = PromptConfigEditorAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            PromptConfigEditorAction::Save => self.save(ctx),
            PromptConfigEditorAction::Close => ctx.emit(PromptConfigEditorEvent::Close),
            PromptConfigEditorAction::EditFile => {
                if let Some(relative) = &self.file {
                    ctx.dispatch_typed_action(&WorkspaceAction::OpenFileInNewTab {
                        full_path: self.dir.join(relative),
                        line_and_column: None,
                    });
                }
            }
            PromptConfigEditorAction::ToggleSection(name) => {
                let next = (self.selected.as_deref() != Some(name.as_str())).then(|| name.clone());
                self.select(next, ctx);
            }
            PromptConfigEditorAction::SetEnabled { name, enabled } => {
                self.form.set_enabled(name, *enabled);
                self.sync(ctx);
            }
            PromptConfigEditorAction::SetWhen(when) => {
                if let Some(name) = self.selected.clone() {
                    self.form.set_when(&name, *when);
                    self.sync(ctx);
                }
            }
            PromptConfigEditorAction::ResetSection => {
                if let Some(name) = self.selected.clone() {
                    self.form.reset_section(&name);
                    self.sync(ctx);
                    // A default section shows its default again; one the user added is gone.
                    self.select(Some(name), ctx);
                }
            }
            PromptConfigEditorAction::SetRuleApi(api) => {
                self.new_rule.api = *api;
                ctx.notify();
            }
            PromptConfigEditorAction::SetRuleToolCalls(tool_calls) => {
                self.new_rule.tool_calls = *tool_calls;
                ctx.notify();
            }
            PromptConfigEditorAction::ToggleRuleTrait(rule_trait) => {
                let flag = match rule_trait {
                    RuleTrait::Persistence => &mut self.new_rule.persistence,
                    RuleTrait::ResponseChannels => &mut self.new_rule.response_channels,
                    RuleTrait::Lean => &mut self.new_rule.lean,
                };
                *flag = !*flag;
                ctx.notify();
            }
            PromptConfigEditorAction::AddRule => {
                let patterns = self.rule_patterns_editor.as_ref(ctx).buffer_text(ctx);
                let mut rule = std::mem::take(&mut self.new_rule);
                rule.id_contains = parse_id_patterns(&patterns);
                self.form.add_rule(rule);
                self.rule_patterns_editor.update(ctx, |editor, ctx| {
                    editor.system_reset_buffer_text("", ctx);
                });
                self.sync_new_rule_controls(ctx);
                self.sync(ctx);
            }
            PromptConfigEditorAction::RemoveRule(index) => {
                self.form.remove_rule(*index);
                self.sync(ctx);
            }
        }
    }
}

#[cfg(test)]
#[path = "prompt_config_editor_tests.rs"]
mod tests;

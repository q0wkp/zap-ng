// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: added a models.dev catalog download toggle, a per-provider model filter with hidden models, and enabling or disabling a provider; renamed the Warp and Zap names to ZapNG.

//! 自定义 Agent Provider 设置面板 widget。
//!
//! UI 形态:
//! - Sub-header (标题左 + 右上角 `+ 添加提供商` 小按钮) + 简短说明
//! - 每条 provider 一张卡片,卡片内含:
//!   · `Name` / `Base URL` / `API Key` 三个输入框(仅编辑,不自动保存)
//!   · 模型列表区: 表头 `显示名 | 模型 ID`,每行两个输入框 + `×` 删除按钮
//!   · 底部按钮行: `+ 添加模型` `Fetch from API` `保存` `Remove` (provider)
//!
//! **保存行为**: 点"保存"按钮会把表单状态一次性下发到 `AISettings`
//! 与 `AgentProviderSecrets`。输入框失焦/按 Enter 不会保存 —— 这是为了
//! 避免用户边改边被“隐式提交”。会重建页面的结构性操作(添加/删除模型行、
//! 添加/删除 header 行、API 协议 chip、模型能力 chip)会先提交当前卡片草稿,
//! 再执行原操作,避免重建时丢失未保存输入。
//!
//! 当 provider 列表大小或某条 provider 的 models 数量变化时,
//! `AISettingsPageView::rebuild_current_page` 会被触发以重建整个 widget,
//! 从而让新增/删除的条目获得自己的 EditorView handle。
//! `rebuild_current_page` 内部会复用旧 PageType 的 vertical scroll handle,
//! 滚动位置不会被重置。
//!
//! provider 元数据(name/base_url/models) 走 `settings.toml`,
//! `api_key` 走 OS keychain (`AgentProviderSecrets`)。

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use settings::Setting;
use strum::IntoEnumIterator;
use warp_core::ui::appearance::{Appearance, AppearanceEvent};
use warpui::elements::{
    ChildView, Container, CornerRadius, CrossAxisAlignment, Expanded, Flex, MainAxisAlignment,
    MouseStateHandle, ParentElement, Radius, Text, Wrap,
};
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::{AppContext, Element, SingletonEntity, ViewContext, ViewHandle};

use super::ai_page::{
    AISettingsPageAction, AISettingsPageView, ModelCapabilityKind, RedactedString,
};
use super::settings_page::{HEADER_PADDING, SettingsWidget, build_sub_header};
use crate::ai::agent_providers::AgentProviderSecrets;
use crate::editor::{
    EditorView, Event as EditorEvent, SingleLineEditorOptions, TextColors, TextOptions,
};
use crate::settings::{AISettings, AgentProvider, AgentProviderApiType, AgentProviderModel};

const CARD_BUTTON_PADDING: f32 = 6.0;
const FIELD_LABEL_MARGIN_TOP: f32 = 6.0;
const FIELD_LABEL_MARGIN_BOTTOM: f32 = 2.0;
const MODEL_ROW_GAP: f32 = 6.0;
/// A provider with at least this many models gets a filter box over its model list.
const MODEL_FILTER_MIN_MODELS: usize = 10;

// ---------------------------------------------------------------------------
// 模型行展开状态(process-local,thread_local 单线程 UI 安全;不持久化)
// ---------------------------------------------------------------------------

std::thread_local! {
    /// {provider_id => Set<model_index>} 当前展开的模型条目。
    /// 关 settings 页就丢,行为类似 `models_dev::chips_expanded()` 的 AtomicBool。
    static EXPANDED_MODELS: RefCell<HashMap<String, HashSet<usize>>> = RefCell::new(HashMap::new());
}

pub(super) fn is_model_expanded(provider_id: &str, model_index: usize) -> bool {
    EXPANDED_MODELS.with(|m| {
        m.borrow()
            .get(provider_id)
            .is_some_and(|set| set.contains(&model_index))
    })
}

pub(super) fn toggle_model_expanded(provider_id: &str, model_index: usize) {
    EXPANDED_MODELS.with(|m| {
        let mut map = m.borrow_mut();
        let set = map.entry(provider_id.to_string()).or_default();
        if !set.insert(model_index) {
            set.remove(&model_index);
        }
    });
}

/// 删除 provider 时连带清掉它的展开记录,避免索引漂移。
pub(super) fn clear_expanded_models_for_provider(provider_id: &str) {
    EXPANDED_MODELS.with(|m| {
        m.borrow_mut().remove(provider_id);
    });
}

// The model filter of each provider card and whether its hidden models are listed. Kept
// for the process like the expanded rows above, so a page rebuild doesn't reset them.
std::thread_local! {
    static MODEL_FILTERS: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    static HIDDEN_MODELS_LISTED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

pub(super) fn model_filter(provider_id: &str) -> String {
    MODEL_FILTERS.with(|f| f.borrow().get(provider_id).cloned().unwrap_or_default())
}

pub(super) fn set_model_filter(provider_id: &str, query: String) {
    MODEL_FILTERS.with(|f| {
        f.borrow_mut().insert(provider_id.to_string(), query);
    });
}

fn hidden_models_listed(provider_id: &str) -> bool {
    HIDDEN_MODELS_LISTED.with(|l| l.borrow().contains(provider_id))
}

pub(super) fn toggle_hidden_models_listed(provider_id: &str) {
    HIDDEN_MODELS_LISTED.with(|l| {
        let mut listed = l.borrow_mut();
        if !listed.remove(provider_id) {
            listed.insert(provider_id.to_string());
        }
    });
}

/// Forgets a removed provider's filter and hidden-models state.
pub(super) fn clear_model_filter_for_provider(provider_id: &str) {
    MODEL_FILTERS.with(|f| {
        f.borrow_mut().remove(provider_id);
    });
    HIDDEN_MODELS_LISTED.with(|l| {
        l.borrow_mut().remove(provider_id);
    });
}

/// 一条模型条目(name + id + context + output)的可编辑 view handle。
struct ModelRow {
    name_editor: ViewHandle<EditorView>,
    id_editor: ViewHandle<EditorView>,
    context_editor: ViewHandle<EditorView>,
    output_editor: ViewHandle<EditorView>,
    /// detail panel 内的删除按钮。
    remove_button_state: MouseStateHandle,
    /// row 末尾 chevron 右侧的快速删除按钮。
    quick_remove_button_state: MouseStateHandle,
    /// row 末尾的展开/折叠 chevron。
    expand_button_state: MouseStateHandle,
    /// detail panel 内 image/pdf/audio 三态 chip 的鼠标状态。
    image_chip_state: MouseStateHandle,
    pdf_chip_state: MouseStateHandle,
    audio_chip_state: MouseStateHandle,
    /// detail panel 内 reasoning / tool_call 两个 bool toggle 的状态。
    reasoning_chip_state: MouseStateHandle,
    tool_call_chip_state: MouseStateHandle,
    /// The row's button that offers the model in the picker or hides it.
    enabled_toggle_state: MouseStateHandle,
}

struct HeaderRow {
    key_editor: ViewHandle<EditorView>,
    val_editor: ViewHandle<EditorView>,
    remove_button_state: MouseStateHandle,
}

/// 一条 provider 行的所有可编辑 view handle。
struct ProviderRow {
    name_editor: ViewHandle<EditorView>,
    base_url_editor: ViewHandle<EditorView>,
    api_key_editor: ViewHandle<EditorView>,
    fetch_button_state: MouseStateHandle,
    sync_models_dev_button_state: MouseStateHandle,
    save_button_state: MouseStateHandle,
    remove_button_state: MouseStateHandle,
    toggle_enabled_button_state: MouseStateHandle,
    add_model_button_state: MouseStateHandle,
    header_rows: Vec<HeaderRow>,
    add_header_button_state: MouseStateHandle,
    /// 5 个 ApiType chip 各自的鼠标状态。HashMap 由 chip 显示名映射。
    api_type_chip_states: RefCell<HashMap<AgentProviderApiType, MouseStateHandle>>,
    model_rows: Vec<ModelRow>,
    model_filter_editor: ViewHandle<EditorView>,
    show_matching_button_state: MouseStateHandle,
    hide_matching_button_state: MouseStateHandle,
    hidden_models_toggle_state: MouseStateHandle,
}

type ModelDraftEditorHandles = (
    usize,
    ViewHandle<EditorView>,
    ViewHandle<EditorView>,
    ViewHandle<EditorView>,
    ViewHandle<EditorView>,
);

#[derive(Clone)]
struct ProviderDraftEditors {
    provider_id: String,
    name_editor: ViewHandle<EditorView>,
    base_url_editor: ViewHandle<EditorView>,
    api_key_editor: ViewHandle<EditorView>,
    header_editors: Vec<(ViewHandle<EditorView>, ViewHandle<EditorView>)>,
    model_editors: Vec<ModelDraftEditorHandles>,
}

impl ProviderDraftEditors {
    fn from_row(provider_id: String, row: &ProviderRow) -> Self {
        Self {
            provider_id,
            name_editor: row.name_editor.clone(),
            base_url_editor: row.base_url_editor.clone(),
            api_key_editor: row.api_key_editor.clone(),
            header_editors: row
                .header_rows
                .iter()
                .map(|h| (h.key_editor.clone(), h.val_editor.clone()))
                .collect(),
            model_editors: row
                .model_rows
                .iter()
                .enumerate()
                .map(|(idx, m)| {
                    (
                        idx,
                        m.name_editor.clone(),
                        m.id_editor.clone(),
                        m.context_editor.clone(),
                        m.output_editor.clone(),
                    )
                })
                .collect(),
        }
    }

    fn to_save_action(&self, app: &AppContext) -> AISettingsPageAction {
        self.to_save_action_with(
            app,
            |provider_id, name, base_url, api_key, headers, models| {
                AISettingsPageAction::SaveAgentProviderEdits {
                    provider_id,
                    name,
                    base_url,
                    api_key,
                    headers,
                    models,
                }
            },
        )
    }

    fn to_save_then_action(
        &self,
        app: &AppContext,
        action: AISettingsPageAction,
    ) -> AISettingsPageAction {
        self.to_save_action_with(
            app,
            |provider_id, name, base_url, api_key, headers, models| {
                AISettingsPageAction::SaveAgentProviderEditsThen {
                    provider_id,
                    name,
                    base_url,
                    api_key,
                    headers,
                    models,
                    action: Box::new(action),
                }
            },
        )
    }

    fn to_save_action_with(
        &self,
        app: &AppContext,
        build: impl FnOnce(
            String,
            String,
            String,
            RedactedString,
            Vec<(String, RedactedString)>,
            Vec<(usize, String, String, u32, u32)>,
        ) -> AISettingsPageAction,
    ) -> AISettingsPageAction {
        let name = self.name_editor.as_ref(app).buffer_text(app);
        let base_url = self.base_url_editor.as_ref(app).buffer_text(app);
        // The key and the header values go into an action, and actions are logged when
        // dispatched: wrap them so that they are not.
        let api_key = RedactedString::new(self.api_key_editor.as_ref(app).buffer_text(app));
        let headers: Vec<(String, RedactedString)> = self
            .header_editors
            .iter()
            .map(|(k, v)| {
                (
                    k.as_ref(app).buffer_text(app),
                    RedactedString::new(v.as_ref(app).buffer_text(app)),
                )
            })
            .collect();
        let models: Vec<(usize, String, String, u32, u32)> = self
            .model_editors
            .iter()
            .map(|(idx, name_e, id_e, ctx_e, out_e)| {
                let m_name = name_e.as_ref(app).buffer_text(app);
                let m_id = id_e.as_ref(app).buffer_text(app);
                let context_window = parse_token_count(&ctx_e.as_ref(app).buffer_text(app));
                let max_output_tokens = parse_token_count(&out_e.as_ref(app).buffer_text(app));
                (*idx, m_name, m_id, context_window, max_output_tokens)
            })
            .collect();

        build(
            self.provider_id.clone(),
            name,
            base_url,
            api_key,
            headers,
            models,
        )
    }
}

/// 自定义 Agent Provider 设置 widget。
pub(super) struct AgentProvidersWidget {
    add_button_state: MouseStateHandle,
    refresh_catalog_button_state: MouseStateHandle,
    catalog_download_button_state: MouseStateHandle,
    expand_chips_button_state: MouseStateHandle,
    /// 快速添加 chip 行的搜索框。
    search_editor: ViewHandle<EditorView>,
    /// 每个 catalog provider id 一个按钮 state — chip 行使用。
    quick_add_button_states: RefCell<HashMap<String, MouseStateHandle>>,
    rows: RefCell<HashMap<String, ProviderRow>>,
}

impl AgentProvidersWidget {
    pub(super) fn new(ctx: &mut ViewContext<AISettingsPageView>) -> Self {
        let providers = AISettings::as_ref(ctx).agent_providers.value().clone();
        let mut rows = HashMap::with_capacity(providers.len());
        for provider in &providers {
            let row = Self::build_row(provider, ctx);
            rows.insert(provider.id.clone(), row);
        }

        // 进入页面即触发一次目录加载(磁盘缓存 + 必要时网络)。
        ctx.dispatch_typed_action_deferred(AISettingsPageAction::EnsureModelsDevLoaded);

        // ---- 搜索框 ----
        let initial_query = crate::ai::agent_providers::models_dev::search_query();
        let search_editor = ctx.add_typed_action_view(move |ctx| {
            let appearance = Appearance::handle(ctx).as_ref(ctx);
            let options = single_line_editor_options(appearance, false);
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text(
                crate::t!("settings-agent-providers-search-placeholder"),
                ctx,
            );
            if !initial_query.is_empty() {
                editor.set_buffer_text(&initial_query, ctx);
            }
            editor
        });
        ctx.subscribe_to_view(&search_editor, move |_, editor, event, ctx| {
            if matches!(event, EditorEvent::Edited(_)) {
                let buffer_text = editor.as_ref(ctx).buffer_text(ctx);
                ctx.dispatch_typed_action_deferred(AISettingsPageAction::SetModelsDevSearchQuery(
                    buffer_text,
                ));
            }
        });

        Self {
            add_button_state: MouseStateHandle::default(),
            refresh_catalog_button_state: MouseStateHandle::default(),
            catalog_download_button_state: MouseStateHandle::default(),
            expand_chips_button_state: MouseStateHandle::default(),
            search_editor,
            quick_add_button_states: RefCell::new(HashMap::new()),
            rows: RefCell::new(rows),
        }
    }

    /// 构造单条模型行的 EditorView 与订阅。
    fn build_model_row(
        model: &AgentProviderModel,
        ctx: &mut ViewContext<AISettingsPageView>,
    ) -> ModelRow {
        // ---- name 编辑器 ----
        let initial_name = model.name.clone();
        let name_editor = ctx.add_typed_action_view(move |ctx| {
            let appearance = Appearance::handle(ctx).as_ref(ctx);
            let options = single_line_editor_options(appearance, false);
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text(
                crate::t!("settings-agent-providers-model-name-placeholder"),
                ctx,
            );
            if !initial_name.is_empty() {
                editor.set_buffer_text(&initial_name, ctx);
            }
            editor
        });
        // 仅负责失焦时收拢选区；不再隐式保存，保存走底部“保存”按钮。
        ctx.subscribe_to_view(&name_editor, move |_, editor, event, ctx| {
            collapse_selection_if_blurred(&editor, event, ctx);
        });

        // ---- id 编辑器 ----
        let initial_id = model.id.clone();
        let id_editor = ctx.add_typed_action_view(move |ctx| {
            let appearance = Appearance::handle(ctx).as_ref(ctx);
            let options = single_line_editor_options(appearance, false);
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text(
                crate::t!("settings-agent-providers-model-id-placeholder"),
                ctx,
            );
            if !initial_id.is_empty() {
                editor.set_buffer_text(&initial_id, ctx);
            }
            editor
        });
        ctx.subscribe_to_view(&id_editor, move |_, editor, event, ctx| {
            collapse_selection_if_blurred(&editor, event, ctx);
        });

        // ---- context_window 编辑器(数字,空 = 0 = 未指定) ----
        let initial_context = if model.context_window == 0 {
            String::new()
        } else {
            model.context_window.to_string()
        };
        let context_editor = ctx.add_typed_action_view(move |ctx| {
            let appearance = Appearance::handle(ctx).as_ref(ctx);
            let options = single_line_editor_options(appearance, false);
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text(
                crate::t!("settings-agent-providers-model-context-placeholder"),
                ctx,
            );
            if !initial_context.is_empty() {
                editor.set_buffer_text(&initial_context, ctx);
            }
            editor
        });
        ctx.subscribe_to_view(&context_editor, move |_, editor, event, ctx| {
            collapse_selection_if_blurred(&editor, event, ctx);
        });

        // ---- max_output_tokens 编辑器 ----
        let initial_output = if model.max_output_tokens == 0 {
            String::new()
        } else {
            model.max_output_tokens.to_string()
        };
        let output_editor = ctx.add_typed_action_view(move |ctx| {
            let appearance = Appearance::handle(ctx).as_ref(ctx);
            let options = single_line_editor_options(appearance, false);
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text(
                crate::t!("settings-agent-providers-model-output-placeholder"),
                ctx,
            );
            if !initial_output.is_empty() {
                editor.set_buffer_text(&initial_output, ctx);
            }
            editor
        });
        ctx.subscribe_to_view(&output_editor, move |_, editor, event, ctx| {
            collapse_selection_if_blurred(&editor, event, ctx);
        });

        ModelRow {
            name_editor,
            id_editor,
            context_editor,
            output_editor,
            remove_button_state: MouseStateHandle::default(),
            quick_remove_button_state: MouseStateHandle::default(),
            expand_button_state: MouseStateHandle::default(),
            image_chip_state: MouseStateHandle::default(),
            pdf_chip_state: MouseStateHandle::default(),
            audio_chip_state: MouseStateHandle::default(),
            reasoning_chip_state: MouseStateHandle::default(),
            tool_call_chip_state: MouseStateHandle::default(),
            enabled_toggle_state: MouseStateHandle::default(),
        }
    }

    fn build_header_row(
        key: &str,
        value: &str,
        ctx: &mut ViewContext<AISettingsPageView>,
    ) -> HeaderRow {
        let initial_key = key.to_owned();
        let key_editor = ctx.add_typed_action_view(move |ctx| {
            let appearance = Appearance::handle(ctx).as_ref(ctx);
            let options = single_line_editor_options(appearance, false);
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text("x-portkey-provider", ctx);
            if !initial_key.is_empty() {
                editor.set_buffer_text(&initial_key, ctx);
            }
            editor
        });

        let initial_value = value.to_owned();
        let val_editor = ctx.add_typed_action_view(move |ctx| {
            let appearance = Appearance::handle(ctx).as_ref(ctx);
            let options = single_line_editor_options(appearance, false);
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text("openai", ctx);
            if !initial_value.is_empty() {
                editor.set_buffer_text(&initial_value, ctx);
            }
            editor
        });

        // header 行的保存同样走底部"保存"按钮；这里仅负责失焦选区收拢。
        // （header_index / provider_id / val_editor 仍会在 build_row 里作为 `HeaderRow` 现场读取。）
        ctx.subscribe_to_view(&key_editor, move |_, editor, event, ctx| {
            collapse_selection_if_blurred(&editor, event, ctx);
        });

        ctx.subscribe_to_view(&val_editor, move |_, editor, event, ctx| {
            collapse_selection_if_blurred(&editor, event, ctx);
        });

        HeaderRow {
            key_editor,
            val_editor,
            remove_button_state: MouseStateHandle::default(),
        }
    }

    /// 为一条 provider 构造它的所有 view handle 与按钮 mouse state。
    fn build_row(
        provider: &AgentProvider,
        ctx: &mut ViewContext<AISettingsPageView>,
    ) -> ProviderRow {
        let provider_id = provider.id.clone();

        // ---- Name 编辑器 ----
        let initial_name = provider.name.clone();
        let name_editor = ctx.add_typed_action_view(move |ctx| {
            let appearance = Appearance::handle(ctx).as_ref(ctx);
            let options = single_line_editor_options(appearance, false);
            let mut editor = EditorView::single_line(options, ctx);
            editor
                .set_placeholder_text(crate::t!("settings-agent-providers-name-placeholder"), ctx);
            if !initial_name.is_empty() {
                editor.set_buffer_text(&initial_name, ctx);
            }
            editor
        });
        // 仅负责失焦选区收拢；保存走底部“保存”按钮。
        ctx.subscribe_to_view(&name_editor, move |_, editor, event, ctx| {
            collapse_selection_if_blurred(&editor, event, ctx);
        });

        // ---- Base URL 编辑器 ----
        let initial_base_url = provider.base_url.clone();
        let base_url_editor = ctx.add_typed_action_view(move |ctx| {
            let appearance = Appearance::handle(ctx).as_ref(ctx);
            let options = single_line_editor_options(appearance, false);
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text(
                crate::t!("settings-agent-providers-base-url-placeholder"),
                ctx,
            );
            if !initial_base_url.is_empty() {
                editor.set_buffer_text(&initial_base_url, ctx);
            }
            editor
        });
        ctx.subscribe_to_view(&base_url_editor, move |_, editor, event, ctx| {
            collapse_selection_if_blurred(&editor, event, ctx);
        });

        // ---- API Key 编辑器(密码模式) ----
        let initial_api_key = AgentProviderSecrets::as_ref(ctx)
            .get(&provider_id)
            .map(str::to_owned)
            .unwrap_or_default();
        let api_key_editor = ctx.add_typed_action_view(move |ctx| {
            let appearance = Appearance::handle(ctx).as_ref(ctx);
            let options = single_line_editor_options(appearance, true);
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text(
                crate::t!("settings-agent-providers-api-key-placeholder"),
                ctx,
            );
            if !initial_api_key.is_empty() {
                editor.set_buffer_text(&initial_api_key, ctx);
            }
            editor
        });
        ctx.subscribe_to_view(&api_key_editor, move |_, editor, event, ctx| {
            collapse_selection_if_blurred(&editor, event, ctx);
        });

        // Editor text colors are snapshotted at construction via
        // `text_colors_override`, so refresh them whenever the theme changes.
        let themed_editors = [
            name_editor.clone(),
            base_url_editor.clone(),
            api_key_editor.clone(),
        ];
        ctx.subscribe_to_model(
            &Appearance::handle(ctx),
            move |_, _appearance, event, ctx| {
                if let AppearanceEvent::ThemeChanged = event {
                    let text_colors =
                        crate::settings_view::editor_text_colors(Appearance::as_ref(ctx));
                    for editor in &themed_editors {
                        let colors = text_colors.clone();
                        editor.update(ctx, move |editor, ctx| {
                            editor.set_text_colors(colors, ctx);
                        });
                    }
                }
            },
        );

        // ---- 模型行 ----
        let model_rows: Vec<ModelRow> = provider
            .models
            .iter()
            .map(|m| Self::build_model_row(m, ctx))
            .collect();

        let header_rows: Vec<HeaderRow> = provider
            .extra_headers
            .iter()
            .map(|(k, v)| Self::build_header_row(k, v, ctx))
            .collect();
        let add_header_button_state = MouseStateHandle::default();

        // ---- Model filter ----
        let initial_filter = model_filter(&provider_id);
        let model_filter_editor = ctx.add_typed_action_view(move |ctx| {
            let appearance = Appearance::handle(ctx).as_ref(ctx);
            let options = single_line_editor_options(appearance, false);
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text(
                crate::t!("settings-agent-providers-model-filter-placeholder"),
                ctx,
            );
            if !initial_filter.is_empty() {
                editor.set_buffer_text(&initial_filter, ctx);
            }
            editor
        });
        let filter_provider_id = provider_id.clone();
        ctx.subscribe_to_view(&model_filter_editor, move |_, editor, event, ctx| {
            if matches!(event, EditorEvent::Edited(_)) {
                let query = editor.as_ref(ctx).buffer_text(ctx);
                ctx.dispatch_typed_action_deferred(
                    AISettingsPageAction::SetAgentProviderModelFilter {
                        provider_id: filter_provider_id.clone(),
                        query,
                    },
                );
            }
        });

        ProviderRow {
            name_editor,
            base_url_editor,
            api_key_editor,
            fetch_button_state: MouseStateHandle::default(),
            sync_models_dev_button_state: MouseStateHandle::default(),
            save_button_state: MouseStateHandle::default(),
            remove_button_state: MouseStateHandle::default(),
            toggle_enabled_button_state: MouseStateHandle::default(),
            add_model_button_state: MouseStateHandle::default(),
            header_rows,
            add_header_button_state,
            api_type_chip_states: RefCell::new(HashMap::new()),
            model_rows,
            model_filter_editor,
            show_matching_button_state: MouseStateHandle::default(),
            hide_matching_button_state: MouseStateHandle::default(),
            hidden_models_toggle_state: MouseStateHandle::default(),
        }
    }

    /// 渲染 "API Type" 行:5 个 chip 横排,当前选中的高亮显示。
    /// 点击 chip 即 dispatch `SetAgentProviderApiType`,后端会顺手填默认 endpoint。
    fn render_api_type_field(
        &self,
        provider: &AgentProvider,
        row: &ProviderRow,
        draft_editors: ProviderDraftEditors,
        label_color: warp_core::ui::theme::Fill,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let label_text = Container::new(
            Text::new(
                crate::t!("settings-agent-providers-field-api-type"),
                appearance.ui_font_family(),
                appearance.ui_font_size(),
            )
            .with_color(label_color.into())
            .finish(),
        )
        .with_margin_top(FIELD_LABEL_MARGIN_TOP)
        .with_margin_bottom(FIELD_LABEL_MARGIN_BOTTOM)
        .finish();

        let mut chip_row = Flex::row().with_cross_axis_alignment(CrossAxisAlignment::Center);
        {
            let mut states = row.api_type_chip_states.borrow_mut();
            for variant in AgentProviderApiType::iter() {
                let state = states.entry(variant).or_default().clone();
                let is_selected = provider.api_type == variant;
                let label = if is_selected {
                    format!("● {}", variant.display_name())
                } else {
                    variant.display_name().to_owned()
                };
                let chip = Self::render_card_button_preserving_draft(
                    label,
                    state,
                    draft_editors.clone(),
                    AISettingsPageAction::SetAgentProviderApiType {
                        provider_id: provider.id.clone(),
                        api_type: variant,
                    },
                    appearance,
                );
                chip_row = chip_row.with_child(Container::new(chip).with_margin_right(6.).finish());
            }
        }

        let hint_text = Container::new(
            Text::new(
                crate::t!(
                    "settings-agent-providers-api-type-hint",
                    url = provider.api_type.default_base_url()
                ),
                appearance.ui_font_family(),
                appearance.ui_font_size(),
            )
            .with_color(appearance.theme().disabled_ui_text_color().into())
            .soft_wrap(true)
            .finish(),
        )
        .with_margin_top(2.)
        .finish();

        Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(label_text)
            .with_child(chip_row.finish())
            .with_child(hint_text)
            .finish()
    }

    fn render_card_button(
        label: impl Into<String>,
        mouse_state: MouseStateHandle,
        action: AISettingsPageAction,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        appearance
            .ui_builder()
            .button(ButtonVariant::Secondary, mouse_state)
            .with_style(UiComponentStyles {
                font_size: Some(appearance.ui_font_body()),
                padding: Some(Coords::uniform(CARD_BUTTON_PADDING)),
                ..Default::default()
            })
            .with_centered_text_label(label.into())
            .build()
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(action.clone());
            })
            .finish()
    }

    fn render_card_button_preserving_draft(
        label: impl Into<String>,
        mouse_state: MouseStateHandle,
        draft_editors: ProviderDraftEditors,
        action: AISettingsPageAction,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        appearance
            .ui_builder()
            .button(ButtonVariant::Secondary, mouse_state)
            .with_style(UiComponentStyles {
                font_size: Some(appearance.ui_font_body()),
                padding: Some(Coords::uniform(CARD_BUTTON_PADDING)),
                ..Default::default()
            })
            .with_centered_text_label(label.into())
            .build()
            .on_click(move |ctx, app, _| {
                ctx.dispatch_typed_action(draft_editors.to_save_then_action(app, action.clone()));
            })
            .finish()
    }

    fn render_model_row(
        provider: &AgentProvider,
        index: usize,
        model: &AgentProviderModel,
        row: &ModelRow,
        draft_editors: ProviderDraftEditors,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let provider_id = provider.id.as_str();
        let is_expanded = is_model_expanded(provider_id, index);

        // chevron:展开 ▾ / 折叠 ▸。复用 render_card_button 的视觉风格。
        let chevron_label = if is_expanded { "▾" } else { "▸" };
        let chevron_button = Self::render_card_button_preserving_draft(
            chevron_label,
            row.expand_button_state.clone(),
            draft_editors.clone(),
            AISettingsPageAction::ToggleAgentProviderModelExpanded {
                provider_id: provider.id.clone(),
                model_index: index,
            },
            appearance,
        );
        let quick_remove_button = Self::render_card_button_preserving_draft(
            "×",
            row.quick_remove_button_state.clone(),
            draft_editors.clone(),
            AISettingsPageAction::RemoveAgentProviderModel {
                provider_id: provider.id.clone(),
                model_index: index,
            },
            appearance,
        );
        // ● offers the model in the picker, ○ hides it there.
        let enabled_toggle = Self::render_card_button_preserving_draft(
            if model.enabled { "●" } else { "○" },
            row.enabled_toggle_state.clone(),
            draft_editors.clone(),
            AISettingsPageAction::ToggleAgentProviderModelEnabled {
                provider_id: provider.id.clone(),
                model_index: index,
            },
            appearance,
        );
        let row_controls = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(
                Container::new(enabled_toggle)
                    .with_margin_right(MODEL_ROW_GAP)
                    .finish(),
            )
            .with_child(
                Container::new(chevron_button)
                    .with_margin_right(MODEL_ROW_GAP)
                    .finish(),
            )
            .with_child(quick_remove_button)
            .finish();

        let cell = |flex: f32, view: &ViewHandle<EditorView>| -> Box<dyn Element> {
            Expanded::new(
                flex,
                Container::new(ChildView::new(view).finish())
                    .with_margin_right(MODEL_ROW_GAP)
                    .finish(),
            )
            .finish()
        };

        let header_row = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(cell(2., &row.name_editor))
            .with_child(cell(2., &row.id_editor))
            .with_child(cell(1., &row.context_editor))
            .with_child(cell(1., &row.output_editor))
            .with_child(row_controls)
            .finish();

        let mut col = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(header_row);

        if is_expanded {
            col = col.with_child(Self::render_model_detail_panel(
                provider,
                index,
                model,
                row,
                draft_editors,
                appearance,
            ));
        }

        Container::new(col.finish())
            .with_margin_bottom(MODEL_ROW_GAP)
            .finish()
    }

    /// 单条模型的展开 detail 面板:
    /// - Modalities: image / pdf / audio 三态 chip(Auto / On / Off)
    /// - Capabilities: reasoning / tool_call 两个 bool chip
    /// - 底部 Remove 按钮
    fn render_model_detail_panel(
        provider: &AgentProvider,
        index: usize,
        model: &AgentProviderModel,
        row: &ModelRow,
        draft_editors: ProviderDraftEditors,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let label_color = theme.active_ui_text_color();

        // ---- Modalities 区 ----
        let modalities_label = Container::new(
            Text::new(
                crate::t!("settings-agent-providers-modalities"),
                appearance.ui_font_family(),
                appearance.ui_font_size(),
            )
            .with_color(label_color.into())
            .finish(),
        )
        .with_margin_top(FIELD_LABEL_MARGIN_TOP)
        .with_margin_bottom(FIELD_LABEL_MARGIN_BOTTOM)
        .finish();

        let modality_chip = |label: &str,
                             slot: Option<bool>,
                             state: MouseStateHandle,
                             kind: ModelCapabilityKind|
         -> Box<dyn Element> {
            // 三态视觉:Auto = 裸标签 / On = `● label` / Off = `○ label`。
            // 沿用现有 ApiType / ReasoningEffort chip 的 `● {label}` selected 风格,
            // Off 用空心圆 ○ 跟实心 ● 对照,Auto 不带前缀(跟未选中态一致)。
            let chip_label = match slot {
                None => label.to_string(),
                Some(true) => format!("● {label}"),
                Some(false) => format!("○ {label}"),
            };
            Self::render_card_button_preserving_draft(
                chip_label,
                state,
                draft_editors.clone(),
                AISettingsPageAction::CycleAgentProviderModelCapability {
                    provider_id: provider.id.clone(),
                    model_index: index,
                    kind,
                },
                appearance,
            )
        };

        let modalities_row = Wrap::row()
            .with_spacing(6.)
            .with_run_spacing(4.)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(modality_chip(
                &crate::t!("settings-agent-providers-modality-image"),
                model.image,
                row.image_chip_state.clone(),
                ModelCapabilityKind::Image,
            ))
            .with_child(modality_chip(
                "PDF",
                model.pdf,
                row.pdf_chip_state.clone(),
                ModelCapabilityKind::Pdf,
            ))
            .with_child(modality_chip(
                &crate::t!("settings-agent-providers-modality-audio"),
                model.audio,
                row.audio_chip_state.clone(),
                ModelCapabilityKind::Audio,
            ))
            .finish();

        // ---- Capabilities 区(reasoning / tool_call) ----
        let capabilities_label = Container::new(
            Text::new(
                crate::t!("settings-agent-providers-capabilities"),
                appearance.ui_font_family(),
                appearance.ui_font_size(),
            )
            .with_color(label_color.into())
            .finish(),
        )
        .with_margin_top(FIELD_LABEL_MARGIN_TOP)
        .with_margin_bottom(FIELD_LABEL_MARGIN_BOTTOM)
        .finish();

        let bool_chip = |label: &str,
                         on: bool,
                         state: MouseStateHandle,
                         action: AISettingsPageAction|
         -> Box<dyn Element> {
            let chip_label = if on {
                format!("● {label}")
            } else {
                format!("○ {label}")
            };
            Self::render_card_button_preserving_draft(
                chip_label,
                state,
                draft_editors.clone(),
                action,
                appearance,
            )
        };

        let capabilities_row = Wrap::row()
            .with_spacing(6.)
            .with_run_spacing(4.)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(bool_chip(
                &crate::t!("settings-agent-providers-capability-reasoning"),
                model.reasoning,
                row.reasoning_chip_state.clone(),
                AISettingsPageAction::ToggleAgentProviderModelReasoning {
                    provider_id: provider.id.clone(),
                    model_index: index,
                },
            ))
            .with_child(bool_chip(
                &crate::t!("settings-agent-providers-capability-tool-calling"),
                model.tool_call,
                row.tool_call_chip_state.clone(),
                AISettingsPageAction::ToggleAgentProviderModelToolCall {
                    provider_id: provider.id.clone(),
                    model_index: index,
                },
            ))
            .finish();

        // ---- Remove 按钮(展开后才出现,避免折叠态误删)----
        let remove_button = Self::render_card_button_preserving_draft(
            &crate::t!("settings-agent-providers-remove-model"),
            row.remove_button_state.clone(),
            draft_editors,
            AISettingsPageAction::RemoveAgentProviderModel {
                provider_id: provider.id.clone(),
                model_index: index,
            },
            appearance,
        );

        let remove_row = Container::new(
            Flex::row()
                .with_main_axis_alignment(MainAxisAlignment::End)
                .with_child(remove_button)
                .finish(),
        )
        .with_margin_top(FIELD_LABEL_MARGIN_TOP)
        .finish();

        // 整体 detail panel 用一个稍内缩 + 边框样式,跟主 row 拉开层级。
        Container::new(
            Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_child(modalities_label)
                .with_child(modalities_row)
                .with_child(capabilities_label)
                .with_child(capabilities_row)
                .with_child(remove_row)
                .finish(),
        )
        .with_margin_top(4.)
        .with_margin_left(12.)
        .with_margin_bottom(8.)
        .finish()
    }

    fn render_provider_card(
        &self,
        provider: &AgentProvider,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let is_any_ai_enabled = AISettings::as_ref(app).is_any_ai_enabled(app);
        let label_color = if is_any_ai_enabled {
            appearance.theme().active_ui_text_color()
        } else {
            appearance.theme().disabled_ui_text_color()
        };
        let detail_color = if is_any_ai_enabled {
            appearance.theme().foreground()
        } else {
            appearance.theme().disabled_ui_text_color()
        };

        let rows = self.rows.borrow();
        let row = match rows.get(&provider.id) {
            Some(row) => row,
            None => {
                return Container::new(
                    Text::new(
                        crate::t!(
                            "settings-agent-providers-row-missing",
                            id = provider.id.as_str()
                        ),
                        appearance.ui_font_family(),
                        appearance.ui_font_size(),
                    )
                    .with_color(detail_color.into())
                    .finish(),
                )
                .with_margin_bottom(8.)
                .finish();
            }
        };
        if !provider.enabled {
            return Self::render_disabled_provider_card(provider, row, label_color, appearance);
        }
        let draft_editors = ProviderDraftEditors::from_row(provider.id.clone(), row);

        let name_field = field_block(
            &crate::t!("settings-agent-providers-field-name"),
            ChildView::new(&row.name_editor).finish(),
            label_color,
            appearance,
        );
        let api_type_field = self.render_api_type_field(
            provider,
            row,
            draft_editors.clone(),
            label_color,
            appearance,
        );
        let base_url_field = field_block(
            &crate::t!("settings-agent-providers-field-base-url"),
            ChildView::new(&row.base_url_editor).finish(),
            label_color,
            appearance,
        );
        let api_key_field = field_block(
            &crate::t!("settings-agent-providers-field-api-key"),
            ChildView::new(&row.api_key_editor).finish(),
            label_color,
            appearance,
        );

        let headers_label = Container::new(
            Text::new(
                crate::t!("settings-agent-providers-extra-headers"),
                appearance.ui_font_family(),
                appearance.ui_font_size(),
            )
            .with_color(label_color.into())
            .finish(),
        )
        .with_margin_top(FIELD_LABEL_MARGIN_TOP)
        .with_margin_bottom(FIELD_LABEL_MARGIN_BOTTOM)
        .finish();
        let mut headers_column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(headers_label);

        for (idx, h_row) in row.header_rows.iter().enumerate() {
            let remove_header_button = Self::render_card_button_preserving_draft(
                "×",
                h_row.remove_button_state.clone(),
                draft_editors.clone(),
                AISettingsPageAction::RemoveAgentProviderHeader {
                    provider_id: provider.id.clone(),
                    header_index: idx,
                },
                appearance,
            );
            let header_row = Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(
                    Expanded::new(
                        1.,
                        Container::new(ChildView::new(&h_row.key_editor).finish())
                            .with_margin_right(MODEL_ROW_GAP)
                            .finish(),
                    )
                    .finish(),
                )
                .with_child(
                    Expanded::new(
                        1.,
                        Container::new(ChildView::new(&h_row.val_editor).finish())
                            .with_margin_right(MODEL_ROW_GAP)
                            .finish(),
                    )
                    .finish(),
                )
                .with_child(remove_header_button)
                .finish();
            headers_column.add_child(
                Container::new(header_row)
                    .with_margin_bottom(MODEL_ROW_GAP)
                    .finish(),
            );
        }

        let add_header_button = Self::render_card_button_preserving_draft(
            &crate::t!("settings-agent-providers-add-header"),
            row.add_header_button_state.clone(),
            draft_editors.clone(),
            AISettingsPageAction::AddAgentProviderHeader {
                provider_id: provider.id.clone(),
            },
            appearance,
        );
        headers_column.add_child(add_header_button);

        // ---- 模型列表区 ----
        let hidden_count = provider.models.iter().filter(|m| !m.enabled).count();
        let models_label_text = if hidden_count == 0 {
            crate::t!(
                "settings-agent-providers-models-label",
                count = provider.models.len()
            )
        } else {
            crate::t!(
                "settings-agent-providers-models-label-with-hidden",
                count = provider.models.len(),
                hidden = hidden_count
            )
        };
        let models_label = Container::new(
            Text::new(
                models_label_text,
                appearance.ui_font_family(),
                appearance.ui_font_size(),
            )
            .with_color(label_color.into())
            .finish(),
        )
        .with_margin_top(FIELD_LABEL_MARGIN_TOP)
        .with_margin_bottom(FIELD_LABEL_MARGIN_BOTTOM)
        .finish();

        let mut models_column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(models_label);

        if provider.models.is_empty() {
            let empty_hint = Container::new(
                Text::new(
                    crate::t!("settings-agent-providers-models-empty-hint"),
                    appearance.ui_font_family(),
                    appearance.ui_font_size(),
                )
                .with_color(appearance.theme().disabled_ui_text_color().into())
                .soft_wrap(true)
                .finish(),
            )
            .with_margin_bottom(MODEL_ROW_GAP)
            .finish();
            models_column.add_child(empty_hint);
        } else {
            // 表头: 显示名 | 模型 ID | 上下文 | 输出
            let dim = appearance.theme().disabled_ui_text_color();
            let header_cell = |flex: f32, label: &str| -> Box<dyn Element> {
                Expanded::new(
                    flex,
                    Container::new(
                        Text::new(
                            label.to_string(),
                            appearance.ui_font_family(),
                            appearance.ui_font_size(),
                        )
                        .with_color(dim.into())
                        .finish(),
                    )
                    .with_margin_right(MODEL_ROW_GAP)
                    .finish(),
                )
                .finish()
            };
            let header = Container::new(
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(header_cell(
                        2.,
                        &crate::t!("settings-agent-providers-models-header-name"),
                    ))
                    .with_child(header_cell(
                        2.,
                        &crate::t!("settings-agent-providers-models-header-id"),
                    ))
                    .with_child(header_cell(
                        1.,
                        &crate::t!("settings-agent-providers-models-header-context"),
                    ))
                    .with_child(header_cell(
                        1.,
                        &crate::t!("settings-agent-providers-models-header-output"),
                    ))
                    // 占位,与下方展开/删除两个按钮对齐。
                    .with_child(
                        Flex::row()
                            .with_cross_axis_alignment(CrossAxisAlignment::Center)
                            .with_child(
                                Container::new(
                                    Text::new(
                                        "  ".to_string(),
                                        appearance.ui_font_family(),
                                        appearance.ui_font_size(),
                                    )
                                    .with_color(dim.into())
                                    .finish(),
                                )
                                .with_margin_right(MODEL_ROW_GAP)
                                .finish(),
                            )
                            .with_child(
                                Container::new(
                                    Text::new(
                                        "  ".to_string(),
                                        appearance.ui_font_family(),
                                        appearance.ui_font_size(),
                                    )
                                    .with_color(dim.into())
                                    .finish(),
                                )
                                .with_margin_right(MODEL_ROW_GAP)
                                .finish(),
                            )
                            .with_child(
                                Text::new(
                                    "  ".to_string(),
                                    appearance.ui_font_family(),
                                    appearance.ui_font_size(),
                                )
                                .with_color(dim.into())
                                .finish(),
                            )
                            .finish(),
                    )
                    .finish(),
            )
            .with_margin_bottom(2.)
            .finish();

            // Large catalogs get a filter box; the query only applies while it is shown.
            let show_filter = provider.models.len() >= MODEL_FILTER_MIN_MODELS;
            let query = if show_filter {
                model_filter(&provider.id)
            } else {
                String::new()
            };
            if show_filter {
                models_column.add_child(self.render_model_filter_bar(
                    provider,
                    row,
                    &query,
                    draft_editors.clone(),
                    appearance,
                ));
            }
            models_column.add_child(header);

            // Offered models first; the hidden ones go into a group of their own, folded
            // unless the user opens it.
            let mut hidden_matches = Vec::new();
            let mut any_match = false;
            for (idx, m_row) in row.model_rows.iter().enumerate() {
                let model = match provider.models.get(idx) {
                    Some(m) => m,
                    // 极端情况:rebuild 间隙 settings 又被改了,model_rows 与 provider.models
                    // 长度暂时不一致;跳过避免 panic,下一帧会自然修正。
                    None => continue,
                };
                if !model.matches_filter(&query) {
                    continue;
                }
                any_match = true;
                if !model.enabled {
                    hidden_matches.push((idx, model, m_row));
                    continue;
                }
                models_column.add_child(Self::render_model_row(
                    provider,
                    idx,
                    model,
                    m_row,
                    draft_editors.clone(),
                    appearance,
                ));
            }

            if !any_match {
                models_column.add_child(
                    Container::new(
                        Text::new(
                            crate::t!(
                                "settings-agent-providers-models-no-match",
                                query = query.trim()
                            ),
                            appearance.ui_font_family(),
                            appearance.ui_font_size(),
                        )
                        .with_color(dim.into())
                        .finish(),
                    )
                    .with_margin_bottom(MODEL_ROW_GAP)
                    .finish(),
                );
            }

            if !hidden_matches.is_empty() {
                let listed = hidden_models_listed(&provider.id);
                let toggle_label = if listed {
                    crate::t!(
                        "settings-agent-providers-hidden-models-collapse",
                        count = hidden_matches.len()
                    )
                } else {
                    crate::t!(
                        "settings-agent-providers-hidden-models-expand",
                        count = hidden_matches.len()
                    )
                };
                models_column.add_child(
                    Container::new(
                        Flex::row()
                            .with_main_axis_alignment(MainAxisAlignment::Start)
                            .with_child(Self::render_card_button(
                                toggle_label,
                                row.hidden_models_toggle_state.clone(),
                                AISettingsPageAction::ToggleAgentProviderHiddenModelsListed {
                                    provider_id: provider.id.clone(),
                                },
                                appearance,
                            ))
                            .finish(),
                    )
                    .with_margin_top(2.)
                    .with_margin_bottom(MODEL_ROW_GAP)
                    .finish(),
                );
                if listed {
                    for (idx, model, m_row) in hidden_matches {
                        models_column.add_child(Self::render_model_row(
                            provider,
                            idx,
                            model,
                            m_row,
                            draft_editors.clone(),
                            appearance,
                        ));
                    }
                }
            }
        }

        // ---- 底部按钮行 ----
        let add_model_button = Self::render_card_button_preserving_draft(
            crate::t!("settings-agent-providers-add-model"),
            row.add_model_button_state.clone(),
            draft_editors.clone(),
            AISettingsPageAction::AddAgentProviderModel {
                provider_id: provider.id.clone(),
            },
            appearance,
        );
        let fetch_button = Self::render_card_button_preserving_draft(
            crate::t!("settings-agent-providers-fetch-from-api"),
            row.fetch_button_state.clone(),
            draft_editors.clone(),
            AISettingsPageAction::FetchAgentProviderModels {
                provider_id: provider.id.clone(),
            },
            appearance,
        );
        let sync_models_dev_button = Self::render_card_button_preserving_draft(
            crate::t!("settings-agent-providers-sync-models-dev"),
            row.sync_models_dev_button_state.clone(),
            draft_editors.clone(),
            AISettingsPageAction::SyncProviderModelsFromModelsDev {
                provider_id: provider.id.clone(),
            },
            appearance,
        );
        let remove_button = Self::render_card_button(
            crate::t!("settings-agent-providers-remove"),
            row.remove_button_state.clone(),
            AISettingsPageAction::RemoveAgentProvider {
                provider_id: provider.id.clone(),
            },
            appearance,
        );
        // Saves the card's draft first, so disabling doesn't drop unsaved edits.
        let disable_button = Self::render_card_button_preserving_draft(
            crate::t!("settings-agent-providers-disable"),
            row.toggle_enabled_button_state.clone(),
            draft_editors.clone(),
            AISettingsPageAction::ToggleAgentProviderEnabled {
                provider_id: provider.id.clone(),
            },
            appearance,
        );

        // ---- 保存按钮:在 on_click 闭包里现场读取所有表单 buffer。
        // 这里不能预先 build action(表单值随输入变化),所以过 draft editor handle
        // 随闭包走,点击时一起 dispatch SaveAgentProviderEdits。
        let save_button = {
            let draft_editors = draft_editors.clone();

            appearance
                .ui_builder()
                .button(ButtonVariant::Accent, row.save_button_state.clone())
                .with_style(UiComponentStyles {
                    font_size: Some(appearance.ui_font_body()),
                    padding: Some(Coords::uniform(CARD_BUTTON_PADDING)),
                    ..Default::default()
                })
                .with_centered_text_label(crate::t!("settings-agent-providers-save"))
                .build()
                .on_click(move |ctx, app, _| {
                    ctx.dispatch_typed_action(draft_editors.to_save_action(app));
                })
                .finish()
        };

        let bottom_row = Flex::row()
            .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(
                        Container::new(add_model_button)
                            .with_margin_right(8.)
                            .finish(),
                    )
                    .with_child(Container::new(fetch_button).with_margin_right(8.).finish())
                    .with_child(sync_models_dev_button)
                    .finish(),
            )
            .with_child(
                Container::new(
                    Flex::row()
                        .with_cross_axis_alignment(CrossAxisAlignment::Center)
                        .with_child(Container::new(save_button).with_margin_right(8.).finish())
                        .with_child(
                            Container::new(disable_button)
                                .with_margin_right(8.)
                                .finish(),
                        )
                        .with_child(remove_button)
                        .finish(),
                )
                // 与左侧主操作组（添加模型 / 抓取 / 同步）拉开明显间隔，
                // 避免 SpaceBetween 在卡片宽不够时两组贴在一起。
                .with_margin_left(16.)
                .finish(),
            )
            .finish();

        // 用透明 detail_color 触发它被读取(避免 unused 警告);仅用于潜在配色。
        let _ = detail_color;

        Container::new(
            Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_child(name_field)
                .with_child(api_type_field)
                .with_child(base_url_field)
                .with_child(api_key_field)
                .with_child(
                    Container::new(headers_column.finish())
                        .with_margin_top(8.)
                        .finish(),
                )
                .with_child(
                    Container::new(models_column.finish())
                        .with_margin_top(8.)
                        .finish(),
                )
                .with_child(Container::new(bottom_row).with_margin_top(10.).finish())
                .finish(),
        )
        .with_background(appearance.theme().surface_1())
        .with_uniform_padding(12.)
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
        .with_margin_bottom(8.)
        .finish()
    }

    /// The filter box over a large model list, with buttons that offer or hide every model
    /// the filter matches (every model while the filter is empty).
    fn render_model_filter_bar(
        &self,
        provider: &AgentProvider,
        row: &ProviderRow,
        query: &str,
        draft_editors: ProviderDraftEditors,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let (mut to_show, mut to_hide) = (0, 0);
        for model in provider.models.iter().filter(|m| m.matches_filter(query)) {
            if model.enabled {
                to_hide += 1;
            } else {
                to_show += 1;
            }
        }

        let mut bar = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(
                Expanded::new(
                    1.,
                    Container::new(ChildView::new(&row.model_filter_editor).finish())
                        .with_margin_right(MODEL_ROW_GAP)
                        .finish(),
                )
                .finish(),
            );
        if to_show > 0 {
            bar.add_child(
                Container::new(Self::render_card_button_preserving_draft(
                    crate::t!(
                        "settings-agent-providers-models-show-matching",
                        count = to_show
                    ),
                    row.show_matching_button_state.clone(),
                    draft_editors.clone(),
                    AISettingsPageAction::SetAgentProviderModelsEnabled {
                        provider_id: provider.id.clone(),
                        query: query.to_string(),
                        enabled: true,
                    },
                    appearance,
                ))
                .with_margin_right(MODEL_ROW_GAP)
                .finish(),
            );
        }
        if to_hide > 0 {
            bar.add_child(Self::render_card_button_preserving_draft(
                crate::t!(
                    "settings-agent-providers-models-hide-matching",
                    count = to_hide
                ),
                row.hide_matching_button_state.clone(),
                draft_editors,
                AISettingsPageAction::SetAgentProviderModelsEnabled {
                    provider_id: provider.id.clone(),
                    query: query.to_string(),
                    enabled: false,
                },
                appearance,
            ));
        }

        Container::new(bar.finish())
            .with_margin_bottom(MODEL_ROW_GAP)
            .finish()
    }

    /// A disabled provider shows as one line: its name, a "Disabled" note, and the Enable
    /// and Remove buttons. Its settings and API key are kept; enabling it brings the full
    /// card back.
    fn render_disabled_provider_card(
        provider: &AgentProvider,
        row: &ProviderRow,
        label_color: warp_core::ui::theme::Fill,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let dim = appearance.theme().disabled_ui_text_color();
        let label = if provider.name.trim().is_empty() {
            provider.id.clone()
        } else {
            provider.name.clone()
        };
        let name = Text::new(
            label,
            appearance.ui_font_family(),
            appearance.ui_font_size(),
        )
        .with_color(label_color.into())
        .finish();
        let note = Container::new(
            Text::new(
                crate::t!("settings-agent-providers-disabled-note"),
                appearance.ui_font_family(),
                appearance.ui_font_size(),
            )
            .with_color(dim.into())
            .soft_wrap(true)
            .finish(),
        )
        .with_margin_left(8.)
        .finish();
        let enable_button = Self::render_card_button(
            crate::t!("settings-agent-providers-enable"),
            row.toggle_enabled_button_state.clone(),
            AISettingsPageAction::ToggleAgentProviderEnabled {
                provider_id: provider.id.clone(),
            },
            appearance,
        );
        let remove_button = Self::render_card_button(
            crate::t!("settings-agent-providers-remove"),
            row.remove_button_state.clone(),
            AISettingsPageAction::RemoveAgentProvider {
                provider_id: provider.id.clone(),
            },
            appearance,
        );

        Container::new(
            Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(name)
                .with_child(Expanded::new(1., note).finish())
                .with_child(
                    Container::new(enable_button)
                        .with_margin_left(16.)
                        .with_margin_right(8.)
                        .finish(),
                )
                .with_child(remove_button)
                .finish(),
        )
        .with_background(appearance.theme().surface_1())
        .with_uniform_padding(12.)
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
        .with_margin_bottom(8.)
        .finish()
    }
}

/// 把用户输入解析成 token 数。容忍 `128k` / `128K` / `128 000` / `128,000` / 空白,
/// 解析失败一律返回 0(语义:未指定)。
fn parse_token_count(input: &str) -> u32 {
    let cleaned: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',' && *c != '_')
        .collect();
    if cleaned.is_empty() {
        return 0;
    }
    let lower = cleaned.to_lowercase();
    let (num_part, multiplier): (&str, u64) = if let Some(stripped) = lower.strip_suffix('k') {
        (stripped, 1_000)
    } else if let Some(stripped) = lower.strip_suffix('m') {
        (stripped, 1_000_000)
    } else {
        (lower.as_str(), 1)
    };
    num_part
        .parse::<f64>()
        .ok()
        .map(|n| (n * multiplier as f64).round() as u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(0)
}

/// 失焦时把编辑器选区折叠到末尾。
///
/// 每个输入框是一个独立的 `EditorView`,各自维护自己的 selection range。
/// 选区高亮的绘制不受焦点状态影响(见 `app/src/editor/view/element.rs:1091`),
/// 所以双击/三击/拖选后失焦,旧选区会一直留在 buffer 上,与其它编辑器的选区
/// 同时显示,看起来像"多个 select 状态"。这里在 Blurred 时把 head/tail 都
/// 收到末尾,视觉上释放选中。
fn collapse_selection_if_blurred(
    editor: &ViewHandle<EditorView>,
    event: &EditorEvent,
    ctx: &mut ViewContext<AISettingsPageView>,
) {
    if matches!(event, EditorEvent::Blurred) {
        editor.update(ctx, |editor, ctx| editor.move_to_buffer_end(ctx));
    }
}

fn single_line_editor_options(
    appearance: &Appearance,
    is_password: bool,
) -> SingleLineEditorOptions {
    SingleLineEditorOptions {
        is_password,
        clear_selections_on_blur: true,
        text: TextOptions {
            font_size_override: Some(appearance.ui_font_size()),
            font_family_override: Some(appearance.monospace_font_family()),
            text_colors_override: Some(TextColors {
                default_color: appearance.theme().active_ui_text_color(),
                disabled_color: appearance.theme().disabled_ui_text_color(),
                hint_color: appearance.theme().disabled_ui_text_color(),
            }),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn field_block(
    label: &str,
    editor_element: Box<dyn Element>,
    label_color: warp_core::ui::theme::Fill,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let label_text = Container::new(
        Text::new(
            label.to_string(),
            appearance.ui_font_family(),
            appearance.ui_font_size(),
        )
        .with_color(label_color.into())
        .finish(),
    )
    .with_margin_top(FIELD_LABEL_MARGIN_TOP)
    .with_margin_bottom(FIELD_LABEL_MARGIN_BOTTOM)
    .finish();

    Flex::column()
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(label_text)
        .with_child(editor_element)
        .finish()
}

impl AgentProvidersWidget {
    /// 渲染 "来自 models.dev 的已知 provider 快速添加" 区:
    /// - 标题 + "刷新目录" 按钮
    /// - 一行 chip(每个对应一个 catalog provider id),点击即新建本地 provider 并预填模型
    /// - 目录尚未加载时,显示 "正在拉取..."
    fn render_models_dev_section(
        &self,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        use crate::ai::agent_providers::models_dev;

        let label_color = appearance.theme().active_ui_text_color();
        let dim_color = appearance.theme().disabled_ui_text_color();

        let title = Text::new(
            crate::t!("settings-agent-providers-quick-add-title"),
            appearance.ui_font_family(),
            appearance.ui_font_size(),
        )
        .with_color(label_color.into())
        .finish();

        let download_enabled = *AISettings::as_ref(app).models_dev_download.value();
        let download_label = crate::t!("settings-agent-providers-catalog-download");
        let download_button = Self::render_card_button(
            if download_enabled {
                format!("● {download_label}")
            } else {
                format!("○ {download_label}")
            },
            self.catalog_download_button_state.clone(),
            AISettingsPageAction::ToggleModelsDevDownload,
            appearance,
        );

        let search_box = Container::new(ChildView::new(&self.search_editor).finish())
            .with_margin_left(8.)
            .with_margin_right(8.)
            .finish();

        let mut header_row = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(title)
            .with_child(Expanded::new(1., search_box).finish());
        // Refreshing means downloading, so the button goes away while downloads are off.
        if download_enabled {
            header_row.add_child(
                Container::new(Self::render_card_button(
                    crate::t!("settings-agent-providers-refresh-catalog"),
                    self.refresh_catalog_button_state.clone(),
                    AISettingsPageAction::RefreshModelsDev,
                    appearance,
                ))
                .with_margin_right(6.)
                .finish(),
            );
        }
        header_row.add_child(download_button);
        let header_row = header_row.finish();

        let mut body = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
        body.add_child(header_row);

        // 收起时显示前 N 个(够撑约 1 行 — 实际换行交给 Wrap layout 处理)。
        const COLLAPSED_LIMIT: usize = 8;
        let expanded = models_dev::chips_expanded();

        match models_dev::cached() {
            None => {
                let catalog_text = if models_dev::last_fetch_failed() {
                    crate::t!("settings-agent-providers-catalog-load-failed")
                } else {
                    crate::t!("settings-agent-providers-loading-catalog")
                };
                body.add_child(
                    Container::new(
                        Text::new(
                            catalog_text,
                            appearance.ui_font_family(),
                            appearance.ui_font_size(),
                        )
                        .with_color(dim_color.into())
                        .finish(),
                    )
                    .with_margin_top(4.)
                    .finish(),
                );
            }
            Some(catalog) if catalog.is_empty() => {
                body.add_child(
                    Container::new(
                        Text::new(
                            crate::t!("settings-agent-providers-catalog-empty"),
                            appearance.ui_font_family(),
                            appearance.ui_font_size(),
                        )
                        .with_color(dim_color.into())
                        .finish(),
                    )
                    .with_margin_top(4.)
                    .finish(),
                );
            }
            Some(catalog) => {
                // 按搜索 query 过滤;空 query → 全部条目顺序。
                let query = models_dev::search_query();
                let filtered = models_dev::filter_catalog(&catalog, &query);
                let total = filtered.len();
                let has_query = !query.trim().is_empty();
                // 搜索激活时一律展开全部匹配,不做折叠(否则结果数 ≤ 折叠上限就看不全)。
                let visible_count = if expanded || has_query {
                    total
                } else {
                    COLLAPSED_LIMIT.min(total)
                };

                let mut wrap = Wrap::row()
                    .with_spacing(6.)
                    .with_run_spacing(6.)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center);
                {
                    let mut states = self.quick_add_button_states.borrow_mut();
                    for (cat_id, cat_provider) in filtered.iter().take(visible_count) {
                        let label = if cat_provider.name.is_empty() {
                            cat_id.clone()
                        } else {
                            cat_provider.name.clone()
                        };
                        let state = states.entry(cat_id.clone()).or_default().clone();
                        let model_count = cat_provider.models.len();
                        let display_label = format!("+ {label} ({model_count})");
                        let chip = Self::render_card_button(
                            display_label,
                            state,
                            AISettingsPageAction::AddProviderFromModelsDev {
                                catalog_provider_id: cat_id.clone(),
                            },
                            appearance,
                        );
                        wrap = wrap.with_child(chip);
                    }
                }
                body.add_child(Container::new(wrap.finish()).with_margin_top(4.).finish());

                if has_query && total == 0 {
                    body.add_child(
                        Container::new(
                            Text::new(
                                crate::t!(
                                    "settings-agent-providers-no-match",
                                    query = query.as_str()
                                ),
                                appearance.ui_font_family(),
                                appearance.ui_font_size(),
                            )
                            .with_color(dim_color.into())
                            .finish(),
                        )
                        .with_margin_top(4.)
                        .finish(),
                    );
                }

                // 展开/收起按钮(只在无搜索 + catalog 比折叠上限多时才展示)。
                if !has_query && total > COLLAPSED_LIMIT {
                    let toggle_label = if expanded {
                        crate::t!("settings-agent-providers-collapse")
                    } else {
                        let count: i64 = (total - COLLAPSED_LIMIT) as i64;
                        crate::t!("settings-agent-providers-expand-remaining", count = count)
                    };
                    let toggle_button = Self::render_card_button(
                        toggle_label,
                        self.expand_chips_button_state.clone(),
                        AISettingsPageAction::ToggleModelsDevChipsExpanded,
                        appearance,
                    );
                    body.add_child(
                        Container::new(
                            Flex::row()
                                .with_main_axis_alignment(MainAxisAlignment::Start)
                                .with_child(toggle_button)
                                .finish(),
                        )
                        .with_margin_top(6.)
                        .finish(),
                    );
                }
            }
        }

        if let Some(status) = catalog_status(download_enabled) {
            body.add_child(
                Container::new(
                    Text::new(
                        status,
                        appearance.ui_font_family(),
                        appearance.ui_font_size(),
                    )
                    .with_color(dim_color.into())
                    .soft_wrap(true)
                    .finish(),
                )
                .with_margin_top(6.)
                .finish(),
            );
        }

        Container::new(body.finish())
            .with_background(appearance.theme().surface_1())
            .with_uniform_padding(10.)
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
            .with_margin_bottom(10.)
            .finish()
    }
}

/// The line under the quick-add chips saying which catalog is shown when it isn't a fresh
/// download: the built-in one, or a saved one while downloading is off or has failed.
fn catalog_status(download_enabled: bool) -> Option<String> {
    use crate::ai::agent_providers::models_dev::{self, CatalogSource};

    let (source, taken_at) = models_dev::loaded_from()?;
    let download_failed = download_enabled && models_dev::last_fetch_failed();
    let date = taken_at
        .map(|t| {
            chrono::DateTime::<chrono::Local>::from(t)
                .format("%Y-%m-%d")
                .to_string()
        })
        .unwrap_or_else(|| "?".to_string());
    let catalog = match source {
        CatalogSource::Downloaded => return None,
        CatalogSource::Cache if download_enabled && !download_failed => return None,
        CatalogSource::Cache => {
            crate::t!(
                "settings-agent-providers-catalog-saved",
                date = date.as_str()
            )
        }
        CatalogSource::Bundled => {
            crate::t!(
                "settings-agent-providers-catalog-builtin",
                date = date.as_str()
            )
        }
    };
    let reason = if !download_enabled {
        Some(crate::t!("settings-agent-providers-catalog-download-off"))
    } else if download_failed {
        Some(crate::t!(
            "settings-agent-providers-catalog-download-failed"
        ))
    } else {
        None
    };
    Some(match reason {
        Some(reason) => format!("{reason} {catalog}"),
        None => catalog,
    })
}

impl SettingsWidget for AgentProvidersWidget {
    type View = AISettingsPageView;

    fn search_terms(&self) -> &str {
        "agent provider providers custom openai compatible deepseek glm moonshot dashscope qwen ollama base url api key models save 提供商 自定义 模型 保存"
    }

    fn render(
        &self,
        _view: &Self::View,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let is_any_ai_enabled = AISettings::as_ref(app).is_any_ai_enabled(app);
        let providers = AISettings::as_ref(app).agent_providers.value().clone();

        let title_node = build_sub_header(
            appearance,
            crate::t!("settings-agent-providers-title"),
            Some(if is_any_ai_enabled {
                appearance.theme().active_ui_text_color()
            } else {
                appearance.theme().disabled_ui_text_color()
            }),
        )
        .finish();

        let header_add_button = Self::render_card_button(
            crate::t!("settings-agent-providers-add-button"),
            self.add_button_state.clone(),
            AISettingsPageAction::AddAgentProvider,
            appearance,
        );

        let header = Container::new(
            Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(Expanded::new(1., title_node).finish())
                .with_child(header_add_button)
                .finish(),
        )
        .with_padding_bottom(HEADER_PADDING)
        .finish();

        let description_text = crate::t!("settings-agent-providers-description");
        let description = Container::new(
            Text::new(
                description_text,
                appearance.ui_font_family(),
                appearance.ui_font_size(),
            )
            .with_color(if is_any_ai_enabled {
                appearance.theme().foreground().into()
            } else {
                appearance.theme().disabled_ui_text_color().into()
            })
            .soft_wrap(true)
            .finish(),
        )
        .with_margin_bottom(12.)
        .finish();

        let mut column = Flex::column().with_child(header).with_child(description);

        // ---- 来自 models.dev 的快速添加 chip 行 ----
        column.add_child(self.render_models_dev_section(appearance, app));

        if providers.is_empty() {
            let empty = Container::new(
                Text::new(
                    crate::t!("settings-agent-providers-empty"),
                    appearance.ui_font_family(),
                    appearance.ui_font_size(),
                )
                .with_color(appearance.theme().disabled_ui_text_color().into())
                .finish(),
            )
            .with_margin_bottom(12.)
            .finish();
            column.add_child(empty);
        } else {
            for provider in &providers {
                column.add_child(self.render_provider_card(provider, appearance, app));
            }
        }

        Container::new(column.finish())
            .with_margin_bottom(HEADER_PADDING)
            .finish()
    }
}

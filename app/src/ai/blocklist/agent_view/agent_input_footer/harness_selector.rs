//! The agent selector in the agent input footer.
//!
//! It sits beside the model selector and has the same shape: an `ActionButton` that opens a
//! `Menu`. The button shows the current agent only; the menu lists the agents the interface can
//! run. Picking one only schedules the switch — the input's next send starts it.

use std::sync::Arc;

use settings::Setting;

use pathfinder_geometry::vector::vec2f;
use warp_cli::agent::Harness;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::theme::Fill;
use warp_core::ui::theme::color::internal_colors;
use warpui::elements::{
    Border, ChildAnchor, ChildView, OffsetPositioning, ParentAnchor, ParentElement as _,
    ParentOffsetBounds, Stack,
};
use warpui::{
    AppContext, Element, Entity, EntityId, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};

use crate::ai::agent_harness::{AgentHarnessChoice, AgentHarnessModel};
use crate::ai::blocklist::BlocklistAIHistoryModel;
use crate::ai::blocklist::agent_view::agent_input_footer::AgentInputButtonTheme;
use crate::ai::harness_display::{display_name, icon_for};
use crate::menu::{Event as MenuEvent, Menu, MenuItem, MenuItemFields};
use crate::settings::AISettings;
use crate::terminal::input::{MenuPositioning, MenuPositioningProvider};
use crate::view_components::action_button::{ActionButton, ButtonSize};

const MENU_WIDTH: f32 = 208.;
const ITEM_VERTICAL_PADDING: f32 = 8.;
const MENU_HORIZONTAL_PADDING: f32 = 16.;
const ITEM_FONT_SIZE: f32 = 14.;
const ITEM_ICON_SIZE: f32 = 16.;

#[derive(Clone, Debug, PartialEq)]
pub enum HarnessSelectorAction {
    ToggleMenu,
    SelectHarness(AgentHarnessChoice),
}

pub enum HarnessSelectorEvent {
    MenuVisibilityChanged { open: bool },
}

pub struct HarnessSelector {
    button: ViewHandle<ActionButton>,
    menu: ViewHandle<Menu<HarnessSelectorAction>>,
    is_menu_open: bool,
    menu_positioning_provider: Arc<dyn MenuPositioningProvider>,
    terminal_view_id: EntityId,
}

impl HarnessSelector {
    pub fn new(
        menu_positioning_provider: Arc<dyn MenuPositioningProvider>,
        terminal_view_id: EntityId,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        let button = ctx.add_typed_action_view(|_ctx| {
            ActionButton::new("", AgentInputButtonTheme)
                .with_size(ButtonSize::AgentInputButton)
                .with_menu(true)
                .with_tooltip(crate::t!("agent-harness-selector-tooltip"))
                .on_click(|ctx| {
                    ctx.dispatch_typed_action(HarnessSelectorAction::ToggleMenu);
                })
        });

        let menu = ctx.add_typed_action_view(|_ctx| {
            Menu::new()
                .with_width(MENU_WIDTH)
                .with_drop_shadow()
                .prevent_interaction_with_other_elements()
        });

        ctx.subscribe_to_view(&menu, |me, _, event, ctx| match event {
            MenuEvent::Close { .. } => me.set_menu_visibility(false, ctx),
            MenuEvent::ItemSelected | MenuEvent::ItemHovered => {}
        });

        ctx.subscribe_to_model(&AgentHarnessModel::handle(ctx), |me, _, _, ctx| {
            me.refresh_button(ctx);
            ctx.notify();
        });
        ctx.subscribe_to_model(&BlocklistAIHistoryModel::handle(ctx), |me, _, _, ctx| {
            me.refresh_button(ctx);
            ctx.notify();
        });
        ctx.subscribe_to_model(&Appearance::handle(ctx), |me, _, _, ctx| {
            me.refresh_menu(ctx);
        });

        let mut me = Self {
            button,
            menu,
            is_menu_open: false,
            menu_positioning_provider,
            terminal_view_id,
        };
        me.refresh_button(ctx);
        me.refresh_menu(ctx);
        me
    }

    pub fn is_menu_open(&self) -> bool {
        self.is_menu_open
    }

    /// Opens the agent menu, used by `/harness` with no argument so the names complete.
    pub fn open(&mut self, ctx: &mut ViewContext<Self>) {
        self.set_menu_visibility(true, ctx);
    }

    fn set_menu_visibility(&mut self, open: bool, ctx: &mut ViewContext<Self>) {
        if self.is_menu_open == open {
            return;
        }
        self.is_menu_open = open;
        if open {
            ctx.focus(&self.menu);
        }
        ctx.emit(HarnessSelectorEvent::MenuVisibilityChanged { open });
        ctx.notify();
    }

    fn refresh_button(&mut self, ctx: &mut ViewContext<Self>) {
        let conversation_id =
            BlocklistAIHistoryModel::as_ref(ctx).active_conversation_id(self.terminal_view_id);
        let (label, icon) = match conversation_id {
            Some(conversation_id) => {
                let harness = AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                    model
                        .state(conversation_id, ctx)
                        .current()
                        .unwrap_or(Harness::Oz)
                });
                (display_name(harness), icon_for(harness))
            }
            None => {
                let setting = *AISettings::as_ref(ctx).agent_harness_default.value();
                let harness = AgentHarnessChoice::from_setting(setting)
                    .map_or(Harness::Oz, AgentHarnessChoice::harness);
                (display_name(harness), icon_for(harness))
            }
        };
        self.button.update(ctx, |button, ctx| {
            button.set_label(label, ctx);
            button.set_icon(Some(icon), ctx);
        });
    }

    fn refresh_menu(&mut self, ctx: &mut ViewContext<Self>) {
        let appearance = Appearance::as_ref(ctx);
        let theme = appearance.theme();
        let hover_background: Fill = internal_colors::neutral_4(theme).into();
        let border = Border::all(1.).with_border_fill(theme.outline());
        let items: Vec<MenuItem<HarnessSelectorAction>> = AgentHarnessChoice::ALL
            .into_iter()
            .map(|choice| {
                MenuItem::Item(
                    MenuItemFields::new(display_name(choice.harness()))
                        .with_icon(icon_for(choice.harness()))
                        .with_icon_size_override(ITEM_ICON_SIZE)
                        .with_font_size_override(ITEM_FONT_SIZE)
                        .with_padding_override(ITEM_VERTICAL_PADDING, MENU_HORIZONTAL_PADDING)
                        .with_override_hover_background_color(hover_background)
                        .with_on_select_action(HarnessSelectorAction::SelectHarness(choice)),
                )
            })
            .collect();
        self.menu.update(ctx, |menu, ctx| {
            menu.set_border(Some(border));
            menu.set_items(items, ctx);
        });
    }

    fn menu_positioning(&self, app: &AppContext) -> OffsetPositioning {
        match self.menu_positioning_provider.menu_position(app) {
            MenuPositioning::BelowInputBox => OffsetPositioning::offset_from_parent(
                vec2f(0., 4.),
                ParentOffsetBounds::WindowByPosition,
                ParentAnchor::BottomLeft,
                ChildAnchor::TopLeft,
            ),
            MenuPositioning::AboveInputBox => OffsetPositioning::offset_from_parent(
                vec2f(0., -4.),
                ParentOffsetBounds::WindowByPosition,
                ParentAnchor::TopLeft,
                ChildAnchor::BottomLeft,
            ),
        }
    }
}

impl Entity for HarnessSelector {
    type Event = HarnessSelectorEvent;
}

impl TypedActionView for HarnessSelector {
    type Action = HarnessSelectorAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            HarnessSelectorAction::ToggleMenu => {
                let new_state = !self.is_menu_open;
                self.set_menu_visibility(new_state, ctx);
            }
            HarnessSelectorAction::SelectHarness(choice) => {
                let conversation_id = BlocklistAIHistoryModel::as_ref(ctx)
                    .active_conversation_id(self.terminal_view_id);
                if let Some(conversation_id) = conversation_id {
                    AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                        model.select(conversation_id, *choice, ctx);
                    });
                }
                self.set_menu_visibility(false, ctx);
                self.refresh_button(ctx);
            }
        }
    }
}

impl View for HarnessSelector {
    fn ui_name() -> &'static str {
        "AgentHarnessSelector"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let mut stack = Stack::new();
        stack.add_child(ChildView::new(&self.button).finish());
        if self.is_menu_open {
            let positioning = self.menu_positioning(app);
            stack.add_positioned_overlay_child(ChildView::new(&self.menu).finish(), positioning);
        }
        stack.finish()
    }
}

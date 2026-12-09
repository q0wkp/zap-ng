//! The agent view's two notices about choosing an agent: the "Ask every time" picker and the
//! warning shown while a switch is pending.
//!
//! The picker is only shown for a new conversation whose setting is "Ask every time". The warning
//! is only shown while a switch is pending and until it is dismissed or the new agent starts.

use warpui::elements::{
    ChildView, Container, CornerRadius, CrossAxisAlignment, Flex, MainAxisSize, ParentElement,
    Radius, Text,
};
use warpui::{
    AppContext, Element, Entity, EntityId, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};

use crate::ai::agent_harness::{AgentHarnessChoice, AgentHarnessModel};
use crate::ai::blocklist::BlocklistAIHistoryModel;
use crate::appearance::Appearance;
use crate::ui_components::blended_colors;
use crate::view_components::action_button::{ActionButton, ButtonSize, SecondaryTheme};

#[derive(Clone, Debug, PartialEq)]
pub enum HarnessPromptAction {
    Choose(AgentHarnessChoice),
    Dismiss,
}

pub struct HarnessPromptView {
    terminal_view_id: EntityId,
    buttons: Vec<ViewHandle<ActionButton>>,
    dismiss: ViewHandle<ActionButton>,
}

impl HarnessPromptView {
    pub fn new(terminal_view_id: EntityId, ctx: &mut ViewContext<Self>) -> Self {
        let buttons = AgentHarnessChoice::ALL
            .into_iter()
            .map(|choice| {
                ctx.add_typed_action_view(move |_ctx| {
                    ActionButton::new(
                        crate::ai::harness_display::display_name(choice.harness()),
                        SecondaryTheme,
                    )
                    .with_size(ButtonSize::AgentInputButton)
                    .with_icon(crate::ai::harness_display::icon_for(choice.harness()))
                    .on_click(move |ctx| {
                        ctx.dispatch_typed_action(HarnessPromptAction::Choose(choice));
                    })
                })
            })
            .collect();
        let dismiss = ctx.add_typed_action_view(|_ctx| {
            ActionButton::new(
                crate::t!("agent-harness-switch-banner-dismiss"),
                SecondaryTheme,
            )
            .with_size(ButtonSize::AgentInputButton)
            .on_click(|ctx| {
                ctx.dispatch_typed_action(HarnessPromptAction::Dismiss);
            })
        });

        ctx.subscribe_to_model(&AgentHarnessModel::handle(ctx), |_, _, _, ctx| {
            ctx.notify();
        });
        ctx.subscribe_to_model(&BlocklistAIHistoryModel::handle(ctx), |me, _, _, ctx| {
            if let Some(conversation_id) = me.active_conversation_id(ctx) {
                AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                    model.state(conversation_id, ctx);
                });
            }
            ctx.notify();
        });

        Self {
            terminal_view_id,
            buttons,
            dismiss,
        }
    }

    fn active_conversation_id(
        &self,
        app: &AppContext,
    ) -> Option<crate::ai::agent::conversation::AIConversationId> {
        BlocklistAIHistoryModel::as_ref(app).active_conversation_id(self.terminal_view_id)
    }
}

impl Entity for HarnessPromptView {
    type Event = ();
}

impl TypedActionView for HarnessPromptView {
    type Action = HarnessPromptAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        let Some(conversation_id) = self.active_conversation_id(ctx) else {
            return;
        };
        match action {
            HarnessPromptAction::Choose(choice) => {
                AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                    model.answer_ask(conversation_id, *choice, ctx);
                });
            }
            HarnessPromptAction::Dismiss => {
                AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                    model.dismiss_banner(conversation_id, ctx);
                });
            }
        }
    }
}

impl View for HarnessPromptView {
    fn ui_name() -> &'static str {
        "HarnessPromptView"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let Some(conversation_id) = self.active_conversation_id(app) else {
            return Container::new(Text::new("", appearance.ui_font_family(), 0.).finish())
                .finish();
        };
        let model = AgentHarnessModel::as_ref(app);
        let (asking, pending) = model
            .state_if_initialized(conversation_id)
            .map_or((false, None), |state| (state.is_asking(), state.pending()));

        if asking {
            let mut row = Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_main_axis_size(MainAxisSize::Min)
                .with_spacing(8.)
                .with_child(
                    Text::new(
                        crate::t!("agent-harness-ask-title"),
                        appearance.ui_font_family(),
                        appearance.ui_font_size(),
                    )
                    .with_color(blended_colors::text_main(
                        appearance.theme(),
                        appearance.theme().background(),
                    ))
                    .finish(),
                );
            for button in &self.buttons {
                row.add_child(ChildView::new(button).finish());
            }
            return Container::new(row.finish())
                .with_background(appearance.theme().surface_2())
                .with_uniform_padding(8.)
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
                .finish();
        }

        let Some(pending) = pending else {
            return Container::new(Text::new("", appearance.ui_font_family(), 0.).finish())
                .finish();
        };
        let message = crate::t!(
            "agent-harness-switch-banner",
            harness = crate::ai::harness_display::display_name(pending)
        );
        let row = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_main_axis_size(MainAxisSize::Max)
            .with_child(
                warpui::elements::Shrinkable::new(
                    1.,
                    Text::new(
                        message,
                        appearance.ui_font_family(),
                        appearance.ui_font_size(),
                    )
                    .with_color(blended_colors::text_main(
                        appearance.theme(),
                        appearance.theme().background(),
                    ))
                    .soft_wrap(true)
                    .finish(),
                )
                .finish(),
            )
            .with_child(ChildView::new(&self.dismiss).finish())
            .finish();
        Container::new(row)
            .with_background(appearance.theme().surface_2())
            .with_uniform_padding(8.)
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
            .finish()
    }
}

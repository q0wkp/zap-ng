// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The block a terminal shows where an `ssh` that only forwards ports was typed: the
//! program runs that forward itself, out of the terminal, so the block says no more than
//! whether it stands, with its title; a click opens what the port forwarding panel shows
//! of it (its buttons, its error, what its ssh prints).

use warpui::elements::{
    ClippedScrollStateHandle, Container, CornerRadius, CrossAxisAlignment, Element, Flex,
    Hoverable, MouseStateHandle, ParentElement, Radius, Shrinkable,
};
use warpui::platform::Cursor;
use warpui::{AppContext, Entity, SingletonEntity, TypedActionView, View, ViewContext};
use zap_ng_ssh_manager::profiles::ForwardStatus;

use super::port_forward_widgets::{self as pw, PortForwardAction as Action};
use super::port_forwards::{PortForwards, PortForwardsEvent};
use super::port_forwards_view::handle_forward_action;
use super::widgets;
use crate::appearance::Appearance;
use crate::ui_components::icons::Icon;

pub struct PortForwardBlock {
    /// The forward the block stands for.
    id: String,
    /// Its title when it was started, shown once it is removed.
    title: String,
    open: bool,
    row: MouseStateHandle,
    buttons: [MouseStateHandle; 4],
    log_scroll: ClippedScrollStateHandle,
}

impl Entity for PortForwardBlock {
    type Event = ();
}

impl PortForwardBlock {
    pub fn new(id: String, ctx: &mut ViewContext<Self>) -> Self {
        let watched = id.clone();
        ctx.subscribe_to_model(&PortForwards::handle(ctx), move |me, _, event, ctx| {
            let PortForwardsEvent::Changed(changed) = event;
            if *changed == watched {
                if me.open {
                    pw::follow_log(&me.log_scroll);
                }
                ctx.notify();
            }
        });
        let title = PortForwards::as_ref(ctx)
            .entry(&id)
            .map(|entry| PortForwards::title(&entry.forward, ctx))
            .unwrap_or_default();
        Self {
            id,
            title,
            open: false,
            row: Default::default(),
            buttons: Default::default(),
            log_scroll: Default::default(),
        }
    }

    fn mouse(&self, key: &str) -> MouseStateHandle {
        let index = match key {
            "stop" | "start" => 0,
            "restart" => 1,
            _ => 2,
        };
        self.buttons[index].clone()
    }
}

/// The mark before the title: a tick while the forward stands, a cross when it failed, the
/// spinner while it connects, a plain dot when it is stopped.
fn mark(status: &ForwardStatus, appearance: &Appearance) -> Box<dyn Element> {
    let color = pw::status_color(status, appearance);
    let icon = match status {
        ForwardStatus::Up => Icon::Check,
        ForwardStatus::Failed { .. } => Icon::X,
        ForwardStatus::Connecting | ForwardStatus::Reconnecting { .. } => Icon::Loading,
        ForwardStatus::Stopped => return pw::dot(color),
    };
    widgets::icon(icon, color.into(), 14.)
}

impl View for PortForwardBlock {
    fn ui_name() -> &'static str {
        "PortForwardBlock"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let entry = PortForwards::as_ref(app).entry(&self.id);
        let (mark, title, status) = match entry {
            Some(entry) => (
                mark(&entry.status, appearance),
                PortForwards::title(&entry.forward, app),
                pw::small(
                    appearance,
                    pw::status_label(&entry.status),
                    pw::status_color(&entry.status, appearance),
                ),
            ),
            None => (
                pw::dot(pw::sub_color(appearance)),
                self.title.clone(),
                pw::small(
                    appearance,
                    crate::t!("port-forwards-status-removed"),
                    pw::sub_color(appearance),
                ),
            ),
        };
        let chevron = widgets::icon(
            if self.open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            },
            pw::sub_color(appearance).into(),
            12.,
        );
        let texts = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(2.)
            .with_child(pw::bold(appearance, title, pw::main_color(appearance)))
            .with_child(status)
            .finish();
        let head = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_child(mark)
            .with_child(Shrinkable::new(1., texts).finish())
            .with_child(chevron)
            .finish();
        let hovered = widgets::row_background(theme, false, true);
        let id = self.id.clone();
        let head = Hoverable::new(self.row.clone(), move |mouse| {
            let mut container = Container::new(head)
                .with_horizontal_padding(10.)
                .with_vertical_padding(6.)
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)));
            if mouse.is_hovered() {
                if let Some(background) = hovered {
                    container = container.with_background(background);
                }
            }
            container.finish()
        })
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(Action::ToggleDetails(id.clone())))
        .finish();

        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(head);
        if let (true, Some(entry)) = (self.open, entry) {
            let mouse = |key: &str| self.mouse(key);
            column.add_child(
                Container::new(
                    Flex::column()
                        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                        .with_spacing(6.)
                        .with_child(pw::controls(appearance, entry, &mouse))
                        .with_child(pw::details(appearance, entry, self.log_scroll.clone()))
                        .finish(),
                )
                .with_padding_left(32.)
                .with_padding_right(10.)
                .with_padding_bottom(8.)
                .finish(),
            );
        }
        Container::new(column.finish())
            .with_horizontal_padding(12.)
            .with_vertical_padding(4.)
            .finish()
    }
}

impl TypedActionView for PortForwardBlock {
    type Action = Action;

    fn handle_action(&mut self, action: &Action, ctx: &mut ViewContext<Self>) {
        match action {
            Action::ToggleDetails(_) => {
                self.open = !self.open;
                pw::follow_log(&self.log_scroll);
            }
            _ => handle_forward_action(action, ctx),
        }
        ctx.notify();
    }
}

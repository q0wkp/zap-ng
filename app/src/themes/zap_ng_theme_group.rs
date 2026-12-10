// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The groups the theme chooser lists its themes in, one at a time: ZapNG's own themes (the
//! built-in ones and the user's custom ones) and Tabby's color schemes. A row of tabs above
//! the list switches between them, and the search filters the group shown.

use warp_core::ui::appearance::Appearance;
use warpui::elements::{Container, Element, MouseStateHandle};

use super::theme::ThemeKind;
use super::zap_ng_tabby;
use crate::ui_components::tab_selector::{SettingsTab, render_tab_selector};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeGroup {
    /// ZapNG's built-in themes and the user's custom themes.
    #[default]
    ZapNg,
    /// Tabby's terminal color schemes.
    Tabby,
}

impl ThemeGroup {
    pub const ALL: [ThemeGroup; 2] = [ThemeGroup::ZapNg, ThemeGroup::Tabby];

    /// The group a theme is listed in.
    pub fn of(kind: &ThemeKind) -> Self {
        match kind {
            ThemeKind::Tabby(_) => ThemeGroup::Tabby,
            _ => ThemeGroup::ZapNg,
        }
    }

    pub fn label(self) -> String {
        match self {
            ThemeGroup::ZapNg => crate::t!("themes-chooser-group-zap-ng"),
            ThemeGroup::Tabby => crate::t!("themes-chooser-group-tabby"),
        }
    }

    fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|group| group.label() == label)
    }
}

/// The order of two themes in the chooser: ZapNG's in their kind's order, Tabby's as
/// `zap_ng_tabby::sort_key` orders them.
pub fn chooser_order(a: &ThemeKind, b: &ThemeKind) -> std::cmp::Ordering {
    match (a, b) {
        (ThemeKind::Tabby(a), ThemeKind::Tabby(b)) => {
            zap_ng_tabby::sort_key(a).cmp(&zap_ng_tabby::sort_key(b))
        }
        _ => a.cmp(b),
    }
}

/// The mouse states of the group tabs, one per group.
#[derive(Default)]
pub struct ThemeGroupMouseStates {
    zap_ng: MouseStateHandle,
    tabby: MouseStateHandle,
}

/// The row of group tabs; `on_select` is called with the group clicked.
pub fn render_group_selector<F>(
    selected: ThemeGroup,
    mouse_states: &ThemeGroupMouseStates,
    margin: f32,
    on_select: F,
    appearance: &Appearance,
) -> Box<dyn Element>
where
    F: Fn(ThemeGroup, &mut warpui::EventContext) + 'static + Clone,
{
    let tabs = vec![
        SettingsTab::new(ThemeGroup::ZapNg.label(), mouse_states.zap_ng.clone()),
        SettingsTab::new(ThemeGroup::Tabby.label(), mouse_states.tabby.clone()),
    ];
    let selector = render_tab_selector(
        tabs,
        &selected.label(),
        move |label, ctx| {
            if let Some(group) = ThemeGroup::from_label(label) {
                on_select(group, ctx);
            }
        },
        appearance,
    );
    Container::new(selector)
        .with_margin_left(margin)
        .with_margin_right(margin)
        .finish()
}

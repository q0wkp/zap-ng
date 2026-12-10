// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The fallback fonts on the Appearance page: for the terminal font and for the UI font, the
//! list of fonts, in order, that draw the characters that font lacks, each with buttons to move
//! it up or down or remove it, a mark on a font that is not installed, and a dropdown of the
//! installed fonts to add one.

use std::collections::HashMap;

use ::settings::Setting;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_errors::report_if_error;
use warpui::elements::{
    ChildView, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Element, Flex,
    MainAxisAlignment, MainAxisSize, MouseStateHandle, ParentElement, Radius, Shrinkable, Text,
};
use warpui::fonts::FamilyId;
use warpui::ui_components::components::UiComponent;
use warpui::{AppContext, SingletonEntity, ViewContext, ViewHandle};

use super::{
    AppearancePageAction, AppearanceSettingsPageView, FONT_FAMILY_DROPDOWN_WIDTH, FontType,
};
use crate::settings::zap_ng_fallback_fonts::{with_font_added, with_font_moved, with_font_removed};
use crate::settings::{FontSettings, MonospaceFallbackFontNames, UiFallbackFontNames};
use crate::settings_view::settings_page::{
    LocalOnlyIconState, ToggleState, render_body_item_label,
};
use crate::ui_components::buttons::{icon_button, icon_button_with_color};
use crate::view_components::{DropdownItem, FilterableDropdown};

const ROW_PADDING: f32 = 6.;
const ROW_SPACING: f32 = 4.;

/// Which font's fallback list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FallbackFontList {
    /// The terminal font's, which the terminal and the editors set in that font take.
    Terminal,
    /// The UI font's, which the interface text takes.
    Ui,
}

impl FallbackFontList {
    fn names(self, app: &AppContext) -> &Vec<String> {
        let settings = FontSettings::as_ref(app);
        match self {
            Self::Terminal => settings.monospace_fallback_font_names.value(),
            Self::Ui => settings.ui_fallback_font_names.value(),
        }
    }

    fn label(self) -> String {
        match self {
            Self::Terminal => crate::t!("settings-appearance-font-terminal-fallback-label"),
            Self::Ui => crate::t!("settings-appearance-font-ui-fallback-label"),
        }
    }

    fn description(self) -> String {
        match self {
            Self::Terminal => crate::t!("settings-appearance-font-fallback-description"),
            Self::Ui => crate::t!("settings-appearance-font-ui-fallback-description"),
        }
    }
}

/// The add dropdown and the row button states of one list.
pub(super) struct FallbackFontControls {
    list: FallbackFontList,
    add_dropdown: ViewHandle<FilterableDropdown<AppearancePageAction>>,
    row_mouse_states: Vec<FallbackFontRowMouseStates>,
}

impl FallbackFontControls {
    pub(super) fn new(
        list: FallbackFontList,
        ctx: &mut ViewContext<AppearanceSettingsPageView>,
    ) -> Self {
        let mut controls = Self {
            list,
            add_dropdown: new_add_dropdown(ctx),
            row_mouse_states: Vec::new(),
        };
        controls.resize_row_mouse_states(ctx);
        controls
    }

    /// Keeps one set of button states for each font in the list.
    pub(super) fn resize_row_mouse_states(&mut self, app: &AppContext) {
        let len = self.list.names(app).len();
        self.row_mouse_states.resize_with(len, Default::default);
    }

    /// Fills the add dropdown with the installed fonts not yet in the list, each drawn in its
    /// own font where the page does so for the terminal font's dropdown.
    pub(super) fn refresh_add_dropdown(
        &self,
        available_families: &HashMap<String, (Option<FamilyId>, FontType)>,
        ctx: &mut ViewContext<AppearanceSettingsPageView>,
    ) {
        let list = self.list;
        let listed = list.names(ctx).clone();
        let items = fonts_to_offer(available_families.keys(), &listed)
            .into_iter()
            .map(|name| {
                let family = available_families
                    .get(&name)
                    .and_then(|(family, _)| *family);
                let mut item = DropdownItem::new(
                    name.clone(),
                    AppearancePageAction::EditFallbackFonts(list, FallbackFontEdit::Add(name)),
                );
                if cfg!(not(any(target_os = "linux", target_os = "freebsd")))
                    && let Some(family) = family
                {
                    item = item.with_font_override(family);
                }
                item
            })
            .collect::<Vec<_>>();
        self.add_dropdown
            .update(ctx, |dropdown, ctx| dropdown.set_items(items, ctx));
    }
}

/// The hover and click states of one row's buttons.
#[derive(Default)]
pub(super) struct FallbackFontRowMouseStates {
    move_up: MouseStateHandle,
    move_down: MouseStateHandle,
    remove: MouseStateHandle,
}

/// An edit of the list, as the row buttons and the add dropdown ask for it.
#[derive(Clone, Debug, PartialEq)]
pub enum FallbackFontEdit {
    Add(String),
    Remove(usize),
    Move { from: usize, to: usize },
}

/// The dropdown that adds a font to the end of the list. Its closed bar always reads "Add
/// fallback font"; its items are set by [`refresh_add_dropdown`].
fn new_add_dropdown(
    ctx: &mut ViewContext<AppearanceSettingsPageView>,
) -> ViewHandle<FilterableDropdown<AppearancePageAction>> {
    ctx.add_typed_action_view(|ctx| {
        let mut dropdown = FilterableDropdown::new(ctx);
        dropdown.set_top_bar_max_width(FONT_FAMILY_DROPDOWN_WIDTH);
        dropdown.set_menu_width(FONT_FAMILY_DROPDOWN_WIDTH, ctx);
        dropdown.set_menu_header_to_static(Box::leak(
            crate::t!("settings-appearance-font-fallback-add").into_boxed_str(),
        ));
        dropdown
    })
}

/// The names of the installed fonts the add dropdown offers: every one not yet in the list,
/// sorted. Fallback fonts need not be monospaced (a CJK font's characters take two cells
/// anyway), so the page's "monospace only" choice does not narrow this list.
pub(super) fn fonts_to_offer<'a>(
    installed: impl IntoIterator<Item = &'a String>,
    listed: &[String],
) -> Vec<String> {
    let mut names = installed
        .into_iter()
        .filter(|name| !listed.contains(name))
        .cloned()
        .collect::<Vec<_>>();
    names.sort();
    names
}

/// Applies an edit to a list in the settings.
pub(super) fn edit_fallback_fonts(
    list: FallbackFontList,
    edit: &FallbackFontEdit,
    ctx: &mut ViewContext<AppearanceSettingsPageView>,
) {
    let names = list.names(ctx);
    let new_names = match edit {
        FallbackFontEdit::Add(name) => with_font_added(names, name),
        FallbackFontEdit::Remove(index) => with_font_removed(names, *index),
        FallbackFontEdit::Move { from, to } => with_font_moved(names, *from, *to),
    };
    if new_names == *names {
        return;
    }
    FontSettings::handle(ctx).update(ctx, |font_settings, ctx| match list {
        FallbackFontList::Terminal => {
            report_if_error!(
                font_settings
                    .monospace_fallback_font_names
                    .set_value(new_names, ctx)
            );
        }
        FallbackFontList::Ui => {
            report_if_error!(
                font_settings
                    .ui_fallback_font_names
                    .set_value(new_names, ctx)
            );
        }
    });
}

/// A list's "Fallback fonts" setting: its label and description, a row for each font in the
/// list and the dropdown that adds one.
pub(super) fn render_fallback_fonts(
    view: &AppearanceSettingsPageView,
    controls: &FallbackFontControls,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let list = controls.list;
    let (storage_key, sync_to_cloud) = match list {
        FallbackFontList::Terminal => (
            MonospaceFallbackFontNames::storage_key(),
            MonospaceFallbackFontNames::sync_to_cloud(),
        ),
        FallbackFontList::Ui => (
            UiFallbackFontNames::storage_key(),
            UiFallbackFontNames::sync_to_cloud(),
        ),
    };
    let mut column = Flex::column();
    column.add_child(render_body_item_label::<AppearancePageAction>(
        list.label(),
        None,
        None,
        LocalOnlyIconState::for_setting(
            storage_key,
            sync_to_cloud,
            &mut view.local_only_icon_tooltip_states.borrow_mut(),
            app,
        ),
        ToggleState::Enabled,
        appearance,
    ));
    column.add_child(
        Container::new(
            Text::new(
                list.description(),
                appearance.ui_font_family(),
                appearance.ui_font_size(),
            )
            .with_color(theme.nonactive_ui_text_color().into())
            .finish(),
        )
        .with_margin_bottom(8.)
        .finish(),
    );

    let names = list.names(app);
    let fallback_mouse_states = FallbackFontRowMouseStates::default();
    for (index, name) in names.iter().enumerate() {
        let mouse_states = controls
            .row_mouse_states
            .get(index)
            .unwrap_or(&fallback_mouse_states);
        column.add_child(
            Container::new(render_row(
                list,
                name,
                index,
                names.len(),
                mouse_states,
                appearance,
                app,
            ))
            .with_margin_bottom(ROW_SPACING)
            .finish(),
        );
    }

    column.add_child(
        Container::new(ChildView::new(&controls.add_dropdown).finish())
            .with_margin_top(ROW_SPACING)
            .with_margin_bottom(16.)
            .finish(),
    );
    column.finish()
}

/// One font of the list: its name, drawn in that font when it is installed or marked as not
/// installed when it is not, and the buttons that move it up or down or remove it.
fn render_row(
    list: FallbackFontList,
    name: &str,
    index: usize,
    len: usize,
    mouse_states: &FallbackFontRowMouseStates,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let family = app.font_cache().family_id_for_name(name);

    let mut label = Flex::column().with_child(
        Text::new(
            name.to_owned(),
            family.unwrap_or_else(|| appearance.ui_font_family()),
            appearance.ui_font_size(),
        )
        .with_color(theme.active_ui_text_color().into())
        .soft_wrap(false)
        .finish(),
    );
    if family.is_none() {
        label.add_child(
            Text::new(
                crate::t!("settings-appearance-font-fallback-missing"),
                appearance.ui_font_family(),
                appearance.ui_font_size() * 0.85,
            )
            .with_color(theme.ui_error_color())
            .finish(),
        );
    }

    let move_up = button(
        list,
        Icon::ArrowUp,
        mouse_states.move_up.clone(),
        (index > 0).then(|| FallbackFontEdit::Move {
            from: index,
            to: index - 1,
        }),
        appearance,
    );
    let move_down = button(
        list,
        Icon::ArrowDown,
        mouse_states.move_down.clone(),
        (index + 1 < len).then(|| FallbackFontEdit::Move {
            from: index,
            to: index + 1,
        }),
        appearance,
    );
    let remove = button(
        list,
        Icon::X,
        mouse_states.remove.clone(),
        Some(FallbackFontEdit::Remove(index)),
        appearance,
    );

    let buttons = Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_child(move_up)
        .with_child(move_down)
        .with_child(remove)
        .finish();
    let row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_child(Shrinkable::new(1., label.finish()).finish())
        .with_child(Container::new(buttons).with_margin_left(4.).finish())
        .finish();

    ConstrainedBox::new(
        Container::new(row)
            .with_uniform_padding(ROW_PADDING)
            .with_padding_left(ROW_PADDING * 2.)
            .with_background(theme.surface_1())
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
            .finish(),
    )
    .with_max_width(FONT_FAMILY_DROPDOWN_WIDTH)
    .finish()
}

/// A row button; without an edit (the first font's "up", the last font's "down") its icon is
/// dimmed and it does nothing, keeping its place so the buttons of all rows line up.
fn button(
    list: FallbackFontList,
    icon: Icon,
    mouse_state: MouseStateHandle,
    edit: Option<FallbackFontEdit>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    match edit {
        Some(edit) => icon_button(appearance, icon, false, mouse_state)
            .build()
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(AppearancePageAction::EditFallbackFonts(
                    list,
                    edit.clone(),
                ));
            })
            .finish(),
        None => icon_button_with_color(
            appearance,
            icon,
            false,
            mouse_state,
            appearance.theme().disabled_ui_text_color(),
        )
        .build()
        .finish(),
    }
}

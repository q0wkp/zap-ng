// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! How the profile editor is drawn.

use pathfinder_geometry::vector::vec2f;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::color::internal_colors;
use warpui::color::ColorU;
use warpui::elements::{
    Align, Border, ChildAnchor, ChildView, ClippedScrollStateHandle, ClippedScrollable,
    ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Dismiss, Element, Empty, Fill,
    Flex, Hoverable, MainAxisAlignment, MainAxisSize, OffsetPositioning, ParentAnchor,
    ParentElement, ParentOffsetBounds, Radius, SavePosition, ScrollbarWidth, Shrinkable, Stack,
    Text, Wrap,
};
use warpui::fonts::{Properties, Weight};
use warpui::platform::Cursor;
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::{AppContext, SingletonEntity, ViewHandle};
use zap_ng_ssh_manager::profiles::{
    AuthMethod, ConnectionMode, CredentialKind, ForwardType, WarnOnClose,
};

use super::super::editor_form::{
    AlgorithmKind, BoolField, CONNECTION_SETTINGS, EditorForm, FormError, FormKind, SettingKey,
    TextField, color_components,
};
use super::super::icons::{group_icon, matching_icons, profile_icon};
use super::super::widgets;
use super::{
    Confirm, CredentialManager, EditorTab, Prompt, SshProfileEditor,
    SshProfileEditorAction as Action,
};
use crate::editor::EditorView;
use crate::ui_components::buttons::icon_button;
use crate::ui_components::tab_selector::{SettingsTab, render_tab_selector};
use crate::view_components::dropdown::Dropdown;

/// The least space left between a panel of the editor and the window's edges.
const WINDOW_MARGIN: f32 = 24.;
/// Where the dialog was drawn, by this name.
pub(super) const DIALOG_POSITION_ID: &str = "ssh_profile_editor_dialog";
const DIALOG_WIDTH: f32 = 940.;
const DIALOG_HEIGHT: f32 = 640.;
const LEFT_COLUMN_WIDTH: f32 = 290.;
const PADDING: f32 = 24.;
const FIELD_GAP: f32 = 12.;
const LABEL_GAP: f32 = 4.;
const PORT_WIDTH: f32 = 96.;
/// The side of the dimming layer under a box laid over the dialog: larger than any window.
const BACKDROP_SIZE: f32 = 20000.;
/// The width of the names in the list of colour schemes, so the previews form a column.
const SCHEME_NAME_WIDTH: f32 = 190.;
/// The colours offered beside the hex field, as Tabby offers them for tabs: each with its
/// name.
fn palette() -> [(String, &'static str); 6] {
    [
        (crate::t!("ssh-profiles-editor-color-blue"), "#0275d8"),
        (crate::t!("ssh-profiles-editor-color-green"), "#5cb85c"),
        (crate::t!("ssh-profiles-editor-color-orange"), "#f0ad4e"),
        (crate::t!("ssh-profiles-editor-color-purple"), "#613d7c"),
        (crate::t!("ssh-profiles-editor-color-red"), "#d9534f"),
        (crate::t!("ssh-profiles-editor-color-yellow"), "#ffd500"),
    ]
}

fn main_color(appearance: &Appearance) -> ColorU {
    let theme = appearance.theme();
    theme.main_text_color(theme.background()).into()
}

fn sub_color(appearance: &Appearance) -> ColorU {
    let theme = appearance.theme();
    theme.sub_text_color(theme.background()).into()
}

/// A line of text that wraps.
fn paragraph(appearance: &Appearance, text: String, color: ColorU) -> Box<dyn Element> {
    Text::new(text, appearance.ui_font_family(), appearance.ui_font_size())
        .with_color(color)
        .finish()
}

/// A muted line of small text under a field.
fn hint(appearance: &Appearance, text: String) -> Box<dyn Element> {
    Text::new(
        text,
        appearance.ui_font_family(),
        appearance.ui_font_footnote(),
    )
    .with_color(sub_color(appearance))
    .finish()
}

fn inline(appearance: &Appearance, text: String, color: ColorU) -> Box<dyn Element> {
    Text::new_inline(text, appearance.ui_font_family(), appearance.ui_font_size())
        .with_color(color)
        .finish()
}

fn heading(appearance: &Appearance, text: String) -> Box<dyn Element> {
    Text::new_inline(
        text,
        appearance.ui_font_family(),
        appearance.ui_font_subheading(),
    )
    .with_color(main_color(appearance))
    .with_style(Properties::default().weight(Weight::Bold))
    .finish()
}

fn icon_element(icon: Icon, color: ColorU, size: f32) -> Box<dyn Element> {
    ConstrainedBox::new(icon.to_warpui_icon(color.into()).finish())
        .with_width(size)
        .with_height(size)
        .finish()
}

/// A column of form blocks with the gap between fields.
fn column(children: Vec<Box<dyn Element>>) -> Box<dyn Element> {
    let mut column = Flex::column()
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(FIELD_GAP);
    for child in children {
        column.add_child(child);
    }
    column.finish()
}

/// A label over what it names.
fn labelled(label: Box<dyn Element>, children: Vec<Box<dyn Element>>) -> Box<dyn Element> {
    let mut column = Flex::column()
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(LABEL_GAP)
        .with_child(label);
    for child in children {
        column.add_child(child);
    }
    column.finish()
}

fn scrollable(
    appearance: &Appearance,
    state: &ClippedScrollStateHandle,
    child: Box<dyn Element>,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    ClippedScrollable::vertical(
        state.clone(),
        child,
        ScrollbarWidth::Auto,
        theme.disabled_text_color(theme.background()).into(),
        theme.main_text_color(theme.background()).into(),
        Fill::None,
    )
    .finish()
}

fn centered() -> OffsetPositioning {
    OffsetPositioning::offset_from_parent(
        vec2f(0., 0.),
        ParentOffsetBounds::WindowByPosition,
        ParentAnchor::Center,
        ChildAnchor::Center,
    )
}

/// A small square of a colour.
fn swatch(color: ColorU, size: f32) -> Box<dyn Element> {
    ConstrainedBox::new(
        Container::new(Empty::new().finish())
            .with_background_color(color)
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(3.)))
            .finish(),
    )
    .with_width(size)
    .with_height(size)
    .finish()
}

fn stored_color(color: &str) -> Option<ColorU> {
    color_components(color).map(|(r, g, b)| ColorU::new(r, g, b, 255))
}

fn mode_label(mode: ConnectionMode) -> String {
    match mode {
        ConnectionMode::Direct => crate::t!("ssh-profiles-editor-mode-direct"),
        ConnectionMode::ProxyCommand => crate::t!("ssh-profiles-editor-mode-proxy-command"),
        ConnectionMode::JumpHost => crate::t!("ssh-profiles-editor-mode-jump-host"),
        ConnectionMode::SocksProxy => crate::t!("ssh-profiles-editor-mode-socks-proxy"),
        ConnectionMode::HttpProxy => crate::t!("ssh-profiles-editor-mode-http-proxy"),
    }
}

fn mode_description(mode: ConnectionMode) -> Option<String> {
    match mode {
        ConnectionMode::Direct => None,
        ConnectionMode::ProxyCommand => Some(crate::t!(
            "ssh-profiles-editor-mode-proxy-command-description"
        )),
        ConnectionMode::JumpHost => {
            Some(crate::t!("ssh-profiles-editor-mode-jump-host-description"))
        }
        ConnectionMode::SocksProxy => Some(crate::t!(
            "ssh-profiles-editor-mode-socks-proxy-description"
        )),
        ConnectionMode::HttpProxy => {
            Some(crate::t!("ssh-profiles-editor-mode-http-proxy-description"))
        }
    }
}

fn error_message(error: FormError) -> String {
    match error {
        FormError::NameMissing => crate::t!("ssh-profiles-editor-error-name"),
        FormError::HostMissing => crate::t!("ssh-profiles-editor-error-host"),
        FormError::InvalidNumber(
            TextField::Port
            | TextField::SocksProxyPort
            | TextField::HttpProxyPort
            | TextField::ForwardPort
            | TextField::ForwardTargetPort,
        ) => crate::t!("ssh-profiles-editor-error-port"),
        FormError::InvalidNumber(_) => crate::t!("ssh-profiles-editor-error-number"),
        FormError::InvalidColor(_) => crate::t!("ssh-profiles-editor-error-color"),
    }
}

impl SshProfileEditor {
    /// The label of a field. A field that holds what it inherits has a muted label; one that
    /// overrides it has a plain label and a button that gives the inherited value back.
    fn label(
        &self,
        appearance: &Appearance,
        form: &EditorForm,
        text: String,
        keys: &[SettingKey],
    ) -> Box<dyn Element> {
        let overridden = !keys.is_empty() && form.overrides_any(keys);
        let color = if overridden {
            main_color(appearance)
        } else {
            sub_color(appearance)
        };
        let mut row = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(6.)
            .with_child(inline(appearance, text, color));
        if overridden {
            let keys = keys.to_vec();
            let tooltip = appearance
                .ui_builder()
                .tool_tip(crate::t!("ssh-profiles-editor-reset-to-default"))
                .build()
                .finish();
            row.add_child(
                ConstrainedBox::new(
                    icon_button(
                        appearance,
                        Icon::ReverseLeft,
                        false,
                        self.mouse(format!("reset-{:?}", keys[0])),
                    )
                    .with_tooltip(move || tooltip)
                    .build()
                    .on_click(move |ctx, _, _| {
                        ctx.dispatch_typed_action(Action::Reset(keys.clone()))
                    })
                    .with_cursor(Cursor::PointingHand)
                    .finish(),
                )
                .with_width(18.)
                .with_height(18.)
                .finish(),
            );
        }
        ConstrainedBox::new(row.finish()).with_height(18.).finish()
    }

    /// The box around a text field.
    fn input(&self, appearance: &Appearance, editor: &ViewHandle<EditorView>) -> Box<dyn Element> {
        let theme = appearance.theme();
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
                border_color: Some(internal_colors::neutral_3(theme).into()),
                border_width: Some(1.0),
                border_radius: Some(CornerRadius::with_all(Radius::Pixels(4.0))),
                ..Default::default()
            })
            .build()
            .finish()
    }

    /// What is wrong with the field, if it is to be shown: a number or a colour that does not
    /// read as one at once, a missing name or host once Save was pressed.
    fn field_error(&self, form: &EditorForm, field: TextField) -> Option<String> {
        let error = form.error_for(field).or_else(|| {
            form.forward_errors()
                .into_iter()
                .find(|error| error.field() == field)
                .filter(|_| !form.text(field).trim().is_empty())
        })?;
        let shown = match error {
            FormError::NameMissing | FormError::HostMissing => self.show_errors,
            FormError::InvalidNumber(_) | FormError::InvalidColor(_) => true,
        };
        shown.then(|| error_message(error))
    }

    /// The line under a field: its error if it has one, else its hint.
    fn field_note(
        &self,
        appearance: &Appearance,
        form: &EditorForm,
        field: TextField,
        note: Option<String>,
    ) -> Option<Box<dyn Element>> {
        match self.field_error(form, field) {
            Some(error) => Some(
                Text::new(
                    error,
                    appearance.ui_font_family(),
                    appearance.ui_font_footnote(),
                )
                .with_color(appearance.theme().ui_error_color())
                .finish(),
            ),
            None => note.map(|note| hint(appearance, note)),
        }
    }

    /// A text field with its label and the line under it.
    fn field(
        &self,
        appearance: &Appearance,
        form: &EditorForm,
        field: TextField,
        label: String,
        note: Option<String>,
    ) -> Box<dyn Element> {
        let keys: Vec<SettingKey> = field.setting().into_iter().collect();
        let mut children = vec![self.input(appearance, &self.editors[&field])];
        children.extend(self.field_note(appearance, form, field, note));
        labelled(self.label(appearance, form, label, &keys), children)
    }

    /// A list with its label and the line under it.
    fn dropdown_field(
        &self,
        appearance: &Appearance,
        form: &EditorForm,
        label: String,
        keys: &[SettingKey],
        dropdown: &ViewHandle<Dropdown<Action>>,
        note: Option<String>,
    ) -> Box<dyn Element> {
        let mut children = vec![ChildView::new(dropdown).finish()];
        children.extend(note.map(|note| hint(appearance, note)));
        labelled(self.label(appearance, form, label, keys), children)
    }

    /// A setting that is on or off: its label and description, and the switch at the right.
    fn switch_row(
        &self,
        appearance: &Appearance,
        form: &EditorForm,
        field: BoolField,
        label: String,
        description: Option<String>,
    ) -> Box<dyn Element> {
        let mut texts = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(2.)
            .with_child(self.label(appearance, form, label, &[field.setting()]));
        if let Some(description) = description {
            texts.add_child(hint(appearance, description));
        }
        let switch = appearance
            .ui_builder()
            .switch(self.switch(field))
            .check(form.flag(field))
            .build()
            .on_click(move |ctx, _, _| ctx.dispatch_typed_action(Action::Toggle(field)))
            .finish();
        Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(12.)
            .with_child(Shrinkable::new(1., texts.finish()).finish())
            .with_child(switch)
            .finish()
    }

    /// One choice of a segmented group.
    fn pill(
        &self,
        appearance: &Appearance,
        key: String,
        label: String,
        active: bool,
        action: Action,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let (color, background) = if active {
            (theme.main_text_color(theme.accent()), theme.accent())
        } else {
            (theme.sub_text_color(theme.background()), theme.surface_2())
        };
        let hovered = internal_colors::fg_overlay_3(theme);
        let label = inline(appearance, label, color.into());
        Hoverable::new(self.mouse(key), move |mouse| {
            let background = if !active && mouse.is_hovered() {
                hovered
            } else {
                background
            };
            Container::new(label)
                .with_horizontal_padding(12.)
                .with_vertical_padding(6.)
                .with_background(background)
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
                .finish()
        })
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
        .finish()
    }

    /// A segmented group of choices, wrapping where the row is too narrow.
    fn pills(
        &self,
        appearance: &Appearance,
        name: &str,
        choices: Vec<(String, bool, Action)>,
    ) -> Box<dyn Element> {
        let mut row = Wrap::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_run_spacing(8.)
            .with_main_axis_size(MainAxisSize::Min);
        for (index, (label, active, action)) in choices.into_iter().enumerate() {
            row.add_child(self.pill(appearance, format!("{name}-{index}"), label, active, action));
        }
        row.finish()
    }

    fn button(
        &self,
        appearance: &Appearance,
        key: &str,
        variant: ButtonVariant,
        label: String,
        action: Action,
    ) -> Box<dyn Element> {
        appearance
            .ui_builder()
            .button(variant, self.mouse(key))
            .with_centered_text_label(label)
            .with_style(UiComponentStyles {
                padding: Some(Coords {
                    left: 12.,
                    right: 12.,
                    top: 6.,
                    bottom: 6.,
                }),
                ..Default::default()
            })
            .build()
            .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
            .with_cursor(Cursor::PointingHand)
            .finish()
    }

    /// A small button that shows only an icon, with what it does as its tooltip.
    fn icon_action(
        &self,
        appearance: &Appearance,
        key: String,
        icon: Icon,
        tooltip: String,
        action: Action,
    ) -> Box<dyn Element> {
        let tooltip = appearance.ui_builder().tool_tip(tooltip).build().finish();
        ConstrainedBox::new(
            icon_button(appearance, icon, false, self.mouse(key))
                .with_tooltip(move || tooltip)
                .build()
                .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
                .with_cursor(Cursor::PointingHand)
                .finish(),
        )
        .with_width(24.)
        .with_height(24.)
        .finish()
    }

    fn checkbox(
        &self,
        appearance: &Appearance,
        key: String,
        label: String,
        checked: bool,
        action: Action,
    ) -> Box<dyn Element> {
        let click = action.clone();
        let box_element = appearance
            .ui_builder()
            .checkbox(self.mouse(format!("{key}-box")), Some(12.))
            .check(checked)
            .build()
            .on_click(move |ctx, _, _| ctx.dispatch_typed_action(click.clone()))
            .with_cursor(Cursor::PointingHand)
            .finish();
        let label = inline(appearance, label, main_color(appearance));
        let label = Hoverable::new(self.mouse(format!("{key}-label")), move |_| label)
            .with_cursor(Cursor::PointingHand)
            .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
            .finish();
        Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(4.)
            .with_child(box_element)
            .with_child(label)
            .finish()
    }

    /// A line that says whether a secret is saved, with the button that sets or forgets it.
    #[allow(clippy::too_many_arguments)]
    fn secret_row(
        &self,
        appearance: &Appearance,
        key: &str,
        saved: bool,
        saved_text: String,
        unsaved_text: String,
        set_label: String,
        set: Action,
        forget: Action,
    ) -> Box<dyn Element> {
        let (text, button) = if saved {
            (
                saved_text,
                self.button(
                    appearance,
                    &format!("{key}-forget"),
                    ButtonVariant::Error,
                    crate::t!("ssh-profiles-editor-forget"),
                    forget,
                ),
            )
        } else {
            (
                unsaved_text,
                self.button(
                    appearance,
                    &format!("{key}-set"),
                    ButtonVariant::Secondary,
                    set_label,
                    set,
                ),
            )
        };
        Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(12.)
            .with_child(
                Shrinkable::new(1., paragraph(appearance, text, sub_color(appearance))).finish(),
            )
            .with_child(button)
            .finish()
    }

    /// The swatches and the hex field of a colour.
    fn color_field(
        &self,
        appearance: &Appearance,
        form: &EditorForm,
        field: TextField,
        label: String,
        set: fn(String) -> Action,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let current = form.text(field).trim().to_ascii_lowercase();
        let mut swatches = Wrap::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(6.)
            .with_run_spacing(6.)
            .with_main_axis_size(MainAxisSize::Min);
        // "No color" first, then the palette.
        let mut choices: Vec<(String, String, Box<dyn Element>)> = vec![(
            crate::t!("ssh-profiles-editor-color-none"),
            String::new(),
            icon_element(Icon::Slash, sub_color(appearance), 14.),
        )];
        for (name, hex) in palette() {
            let color = stored_color(hex).unwrap_or(ColorU::black());
            choices.push((name, hex.to_string(), swatch(color, 14.)));
        }
        for (name, hex, content) in choices {
            let border = if current == hex {
                theme.accent()
            } else {
                theme.outline()
            };
            let tooltip = appearance.ui_builder().tool_tip(name).build().finish();
            let value = hex.clone();
            swatches.add_child(
                Hoverable::new(self.mouse(format!("{field:?}-color-{hex}")), move |mouse| {
                    let mut stack = Stack::new().with_child(
                        Container::new(content)
                            .with_uniform_padding(3.)
                            .with_border(Border::all(1.).with_border_fill(border))
                            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
                            .finish(),
                    );
                    if mouse.is_hovered() {
                        stack.add_positioned_overlay_child(
                            tooltip,
                            OffsetPositioning::offset_from_parent(
                                vec2f(0., -4.),
                                ParentOffsetBounds::WindowByPosition,
                                ParentAnchor::TopMiddle,
                                ChildAnchor::BottomMiddle,
                            ),
                        );
                    }
                    stack.finish()
                })
                .with_cursor(Cursor::PointingHand)
                .on_click(move |ctx, _, _| ctx.dispatch_typed_action(set(value.clone())))
                .finish(),
            );
        }
        let mut hex_row = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.);
        if let Some(color) = stored_color(form.text(field)) {
            hex_row.add_child(swatch(color, 20.));
        }
        hex_row
            .add_child(Shrinkable::new(1., self.input(appearance, &self.editors[&field])).finish());
        let keys: Vec<SettingKey> = field.setting().into_iter().collect();
        let mut children = vec![swatches.finish(), hex_row.finish()];
        children.extend(self.field_note(appearance, form, field, None));
        labelled(self.label(appearance, form, label, &keys), children)
    }

    /// The icon with the button that opens the icons to choose from, and those icons.
    fn icon_field(
        &self,
        appearance: &Appearance,
        form: &EditorForm,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let is_group = form.kind() == FormKind::Group;
        let current = if is_group {
            group_icon(form.icon())
        } else {
            profile_icon(form.icon())
        };
        let tint = stored_color(form.text(if is_group {
            TextField::GroupColor
        } else {
            TextField::Color
        }))
        .unwrap_or(main_color(appearance));
        let row = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(10.)
            .with_child(icon_element(current, tint, 20.))
            .with_child(self.button(
                appearance,
                "browse-icons",
                ButtonVariant::Secondary,
                crate::t!("ssh-profiles-editor-browse-icons"),
                Action::ToggleIconBrowser,
            ))
            .finish();
        let mut children = vec![row];
        if self.show_icons {
            children.push(self.input(appearance, &self.icon_search));
            let query = self.icon_search.as_ref(app).buffer_text(app);
            let mut grid = Wrap::row()
                .with_spacing(4.)
                .with_run_spacing(4.)
                .with_main_axis_size(MainAxisSize::Min);
            let hovered = internal_colors::fg_overlay_3(theme);
            let selected_background = theme.surface_3();
            let icon_color = main_color(appearance);
            // The default icon first: it is stored as no icon at all.
            let mut icons = vec![(
                "",
                if is_group {
                    Icon::Folder
                } else {
                    Icon::Server01
                },
            )];
            icons.extend(
                matching_icons(&query)
                    .into_iter()
                    .filter(|(_, icon)| *icon != icons_default(is_group)),
            );
            for (name, icon) in icons {
                let selected = form.icon() == name;
                let element = icon_element(icon, icon_color, 16.);
                grid.add_child(
                    Hoverable::new(self.mouse(format!("icon-{name}")), move |mouse| {
                        let mut container = Container::new(element)
                            .with_uniform_padding(6.)
                            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)));
                        if selected {
                            container = container.with_background(selected_background);
                        } else if mouse.is_hovered() {
                            container = container.with_background(hovered);
                        }
                        container.finish()
                    })
                    .with_cursor(Cursor::PointingHand)
                    .on_click(move |ctx, _, _| {
                        ctx.dispatch_typed_action(Action::SetIcon(name.to_string()))
                    })
                    .finish(),
                );
            }
            children.push(grid.finish());
        }
        labelled(
            self.label(appearance, form, crate::t!("ssh-profiles-editor-icon"), &[]),
            children,
        )
    }

    fn render_left_column(
        &self,
        appearance: &Appearance,
        form: &EditorForm,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let mut children = Vec::new();
        match form.kind() {
            FormKind::Profile => {
                // A profile may go without a name; say what it is listed as then.
                let name_note = form
                    .text(TextField::Name)
                    .trim()
                    .is_empty()
                    .then(|| crate::t!("ssh-profiles-editor-name-empty-hint"));
                children.push(self.field(
                    appearance,
                    form,
                    TextField::Name,
                    crate::t!("common-name"),
                    name_note,
                ));
                children.push(self.dropdown_field(
                    appearance,
                    form,
                    crate::t!("ssh-profiles-editor-group"),
                    &[],
                    &self.group_dropdown,
                    None,
                ));
                children.push(self.icon_field(appearance, form, app));
            }
            FormKind::Group => {
                children.push(self.field(
                    appearance,
                    form,
                    TextField::Name,
                    crate::t!("common-name"),
                    None,
                ));
                children.push(self.dropdown_field(
                    appearance,
                    form,
                    crate::t!("ssh-profiles-editor-parent-group"),
                    &[],
                    &self.group_dropdown,
                    None,
                ));
                children.push(self.icon_field(appearance, form, app));
                children.push(self.color_field(
                    appearance,
                    form,
                    TextField::GroupColor,
                    crate::t!("ssh-profiles-editor-group-color"),
                    Action::SetGroupColor,
                ));
            }
            FormKind::GlobalDefaults => {}
        }
        if form.is_defaults() {
            let (title, description) = if form.kind() == FormKind::Group {
                (
                    crate::t!("ssh-profiles-editor-group-defaults-title"),
                    crate::t!("ssh-profiles-editor-group-defaults-description"),
                )
            } else {
                (
                    crate::t!("ssh-profiles-editor-defaults-title"),
                    crate::t!("ssh-profiles-editor-defaults-description"),
                )
            };
            let mut section = Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Start)
                .with_spacing(LABEL_GAP)
                .with_child(heading(appearance, title))
                .with_child(hint(appearance, description));
            if !form.layer().is_empty() {
                section.add_child(
                    Container::new(self.button(
                        appearance,
                        "restore-defaults",
                        ButtonVariant::Secondary,
                        crate::t!("ssh-profiles-editor-restore"),
                        Action::RestoreDefaults,
                    ))
                    .with_margin_top(4.)
                    .finish(),
                );
            }
            children.push(section.finish());
        }
        // A group has a colour of its own above; this one is what its profiles get.
        let color_label = if form.kind() == FormKind::Group {
            crate::t!("ssh-profiles-editor-profile-color")
        } else {
            crate::t!("ssh-profiles-editor-color")
        };
        children.push(self.color_field(
            appearance,
            form,
            TextField::Color,
            color_label,
            Action::SetColor,
        ));
        children.push(self.switch_row(
            appearance,
            form,
            BoolField::DisableDynamicTitle,
            crate::t!("ssh-profiles-editor-disable-dynamic-title"),
            Some(crate::t!(
                "ssh-profiles-editor-disable-dynamic-title-description"
            )),
        ));
        let session_end_note = (form.values().behavior_on_session_end
            == zap_ng_ssh_manager::profiles::SessionEndBehavior::Auto)
            .then(|| crate::t!("ssh-profiles-editor-session-end-auto-description"));
        children.push(self.dropdown_field(
            appearance,
            form,
            crate::t!("ssh-profiles-editor-session-end"),
            &[SettingKey::BehaviorOnSessionEnd],
            &self.session_end_dropdown,
            session_end_note,
        ));
        children.push(self.switch_row(
            appearance,
            form,
            BoolField::ClearServiceMessagesOnConnect,
            crate::t!("ssh-profiles-editor-clear-on-connect"),
            None,
        ));
        scrollable(
            appearance,
            &self.left_scroll,
            Container::new(column(children))
                .with_padding_left(PADDING)
                .with_padding_right(16.)
                .with_padding_bottom(PADDING)
                .finish(),
        )
    }

    /// A text field with a narrow one for its port beside it.
    #[allow(clippy::too_many_arguments)]
    fn host_and_port(
        &self,
        appearance: &Appearance,
        form: &EditorForm,
        host: TextField,
        host_label: String,
        port: TextField,
        port_label: String,
    ) -> Box<dyn Element> {
        Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Start)
            .with_spacing(12.)
            .with_child(
                Shrinkable::new(1., self.field(appearance, form, host, host_label, None)).finish(),
            )
            .with_child(
                ConstrainedBox::new(self.field(appearance, form, port, port_label, None))
                    .with_width(PORT_WIDTH)
                    .finish(),
            )
            .finish()
    }

    fn render_general(&self, appearance: &Appearance, form: &EditorForm) -> Vec<Box<dyn Element>> {
        let mut children = Vec::new();
        let values = form.values();
        let is_profile = form.kind() == FormKind::Profile;

        let modes = [
            ConnectionMode::Direct,
            ConnectionMode::ProxyCommand,
            ConnectionMode::JumpHost,
            ConnectionMode::SocksProxy,
            ConnectionMode::HttpProxy,
        ]
        .into_iter()
        .map(|mode| (mode_label(mode), form.mode() == mode, Action::SetMode(mode)))
        .collect();
        let mut connection = vec![self.pills(appearance, "mode", modes)];
        connection.extend(mode_description(form.mode()).map(|text| hint(appearance, text)));
        children.push(labelled(
            self.label(
                appearance,
                form,
                crate::t!("ssh-profiles-editor-connection"),
                CONNECTION_SETTINGS,
            ),
            connection,
        ));

        if form.mode() == ConnectionMode::ProxyCommand {
            children.push(self.field(
                appearance,
                form,
                TextField::ProxyCommand,
                crate::t!("ssh-profiles-editor-mode-proxy-command"),
                None,
            ));
        } else {
            children.push(self.host_and_port(
                appearance,
                form,
                TextField::Host,
                crate::t!("ssh-profiles-editor-host"),
                TextField::Port,
                crate::t!("ssh-profiles-editor-port"),
            ));
        }
        match form.mode() {
            ConnectionMode::JumpHost => children.push(self.dropdown_field(
                appearance,
                form,
                crate::t!("ssh-profiles-editor-mode-jump-host"),
                &[SettingKey::JumpHost],
                &self.jump_host_dropdown,
                None,
            )),
            ConnectionMode::SocksProxy => children.push(self.host_and_port(
                appearance,
                form,
                TextField::SocksProxyHost,
                crate::t!("ssh-profiles-editor-socks-proxy-host"),
                TextField::SocksProxyPort,
                crate::t!("ssh-profiles-editor-socks-proxy-port"),
            )),
            ConnectionMode::HttpProxy => children.push(self.host_and_port(
                appearance,
                form,
                TextField::HttpProxyHost,
                crate::t!("ssh-profiles-editor-http-proxy-host"),
                TextField::HttpProxyPort,
                crate::t!("ssh-profiles-editor-http-proxy-port"),
            )),
            ConnectionMode::Direct | ConnectionMode::ProxyCommand => {}
        }

        let has_credential = !values.credential.is_empty();
        children.push(self.field(
            appearance,
            form,
            TextField::User,
            crate::t!("ssh-profiles-editor-username"),
            Some(if has_credential {
                crate::t!("ssh-profiles-editor-username-credential-hint")
            } else {
                crate::t!("ssh-profiles-editor-username-hint")
            }),
        ));

        let methods = [
            (AuthMethod::Auto, crate::t!("ssh-profiles-editor-auth-auto")),
            (
                AuthMethod::Password,
                crate::t!("ssh-profiles-editor-auth-password"),
            ),
            (
                AuthMethod::PublicKey,
                crate::t!("ssh-profiles-editor-auth-key"),
            ),
            (
                AuthMethod::Agent,
                crate::t!("ssh-profiles-editor-auth-agent"),
            ),
            (
                AuthMethod::KeyboardInteractive,
                crate::t!("ssh-profiles-editor-auth-interactive"),
            ),
        ]
        .into_iter()
        .map(|(method, label)| (label, values.auth == method, Action::SetAuth(method)))
        .collect();
        children.push(labelled(
            self.label(
                appearance,
                form,
                crate::t!("ssh-profiles-editor-auth-method"),
                &[SettingKey::Auth],
            ),
            vec![self.pills(appearance, "auth", methods)],
        ));

        children.push(self.dropdown_field(
            appearance,
            form,
            crate::t!("ssh-profiles-editor-credential"),
            &[SettingKey::Credential],
            &self.credential_dropdown,
            Some(crate::t!("ssh-profiles-editor-credential-hint")),
        ));

        // As in Tabby, a password can be saved once there is a user to save it for.
        if is_profile
            && !has_credential
            && !values.user.is_empty()
            && matches!(values.auth, AuthMethod::Auto | AuthMethod::Password)
        {
            children.push(labelled(
                self.label(
                    appearance,
                    form,
                    crate::t!("ssh-profiles-editor-auth-password"),
                    &[],
                ),
                vec![self.secret_row(
                    appearance,
                    "password",
                    self.has_password,
                    crate::t!("ssh-profiles-editor-password-saved"),
                    crate::t!("ssh-profiles-editor-password-unsaved"),
                    crate::t!("ssh-profiles-editor-set-password"),
                    Action::SetPassword,
                    Action::ForgetPassword,
                )],
            ));
        }

        if matches!(values.auth, AuthMethod::Auto | AuthMethod::PublicKey) {
            let mut keys = Vec::new();
            for (index, key) in values.private_keys.iter().enumerate() {
                // The path at the left, what is done with the key at the row's right end,
                // as in the rows of forwarded ports.
                let path = Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(8.)
                    .with_child(icon_element(Icon::Key, sub_color(appearance), 14.))
                    .with_child(
                        Shrinkable::new(
                            1.,
                            inline(appearance, key.clone(), main_color(appearance)),
                        )
                        .finish(),
                    )
                    .finish();
                let mut row = Flex::row()
                    .with_main_axis_size(MainAxisSize::Max)
                    .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(8.)
                    .with_child(Shrinkable::new(1., path).finish());
                if self.key_passphrases.get(index).copied().unwrap_or(false) {
                    row.add_child(self.button(
                        appearance,
                        &format!("key-forget-{index}"),
                        ButtonVariant::Text,
                        crate::t!("ssh-profiles-editor-forget-passphrase"),
                        Action::ForgetPassphrase(index),
                    ));
                }
                row.add_child(self.icon_action(
                    appearance,
                    format!("key-remove-{index}"),
                    Icon::Trash,
                    crate::t!("common-delete"),
                    Action::RemovePrivateKey(index),
                ));
                keys.push(row.finish());
            }
            keys.push(natural_width(self.button(
                appearance,
                "add-key",
                ButtonVariant::Secondary,
                crate::t!("ssh-profiles-editor-add-private-key"),
                Action::AddPrivateKey,
            )));
            children.push(labelled(
                self.label(
                    appearance,
                    form,
                    crate::t!("ssh-profiles-editor-private-keys"),
                    &[SettingKey::PrivateKeys],
                ),
                keys,
            ));
        }

        if is_profile {
            children.push(labelled(
                self.label(
                    appearance,
                    form,
                    crate::t!("ssh-profiles-editor-root-password"),
                    &[],
                ),
                vec![self.secret_row(
                    appearance,
                    "root-password",
                    self.has_root_password,
                    crate::t!("ssh-profiles-editor-root-password-saved"),
                    crate::t!("ssh-profiles-editor-root-password-unsaved"),
                    crate::t!("ssh-profiles-editor-set-password"),
                    Action::SetRootPassword,
                    Action::ForgetRootPassword,
                )],
            ));
        }

        children.push(self.field(
            appearance,
            form,
            TextField::ZmxSession,
            crate::t!("ssh-profiles-editor-zmx-session"),
            Some(crate::t!("ssh-profiles-editor-zmx-session-hint")),
        ));
        children.push(self.field(
            appearance,
            form,
            TextField::Notes,
            crate::t!("ssh-profiles-editor-notes"),
            None,
        ));
        children
    }

    fn render_ports(&self, appearance: &Appearance, form: &EditorForm) -> Vec<Box<dyn Element>> {
        let mut children = Vec::new();
        let forwards = &form.values().forwarded_ports;
        if !forwards.is_empty() || form.overrides(SettingKey::ForwardedPorts) {
            let mut rows = Vec::new();
            for (index, forward) in forwards.iter().enumerate() {
                // Which side each address is on is a badge of its own before it.
                let address = |side: String, address: String| -> [Box<dyn Element>; 2] {
                    [
                        widgets::badge(side, appearance),
                        inline(appearance, address, main_color(appearance)),
                    ]
                };
                let local = crate::t!("ssh-profiles-editor-forward-side-local");
                let remote = crate::t!("ssh-profiles-editor-forward-side-remote");
                let listen = format!("{}:{}", forward.host, forward.port);
                let target = format!("{}:{}", forward.target_address, forward.target_port);
                let mut line = Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(6.);
                let arrow = || inline(appearance, "\u{2192}".to_string(), sub_color(appearance));
                match forward.kind {
                    ForwardType::Local => {
                        line.extend(address(local, listen));
                        line.add_child(arrow());
                        line.extend(address(remote, target));
                    }
                    ForwardType::Remote => {
                        line.extend(address(remote, listen));
                        line.add_child(arrow());
                        line.extend(address(local, target));
                    }
                    ForwardType::Dynamic => {
                        line.extend(address(
                            crate::t!("ssh-profiles-editor-forward-side-dynamic"),
                            listen,
                        ));
                    }
                }
                let mut texts = Flex::column()
                    .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                    .with_spacing(2.)
                    .with_child(line.finish());
                if !forward.description.is_empty() {
                    texts.add_child(hint(appearance, forward.description.clone()));
                }
                rows.push(
                    Flex::row()
                        .with_cross_axis_alignment(CrossAxisAlignment::Center)
                        .with_spacing(8.)
                        .with_child(Shrinkable::new(1., texts.finish()).finish())
                        .with_child(self.icon_action(
                            appearance,
                            format!("forward-remove-{index}"),
                            Icon::Trash,
                            crate::t!("common-delete"),
                            Action::RemoveForward(index),
                        ))
                        .finish(),
                );
            }
            children.push(labelled(
                self.label(
                    appearance,
                    form,
                    crate::t!("ssh-profiles-editor-forwarded-ports"),
                    &[SettingKey::ForwardedPorts],
                ),
                rows,
            ));
        }

        children.push(heading(
            appearance,
            crate::t!("ssh-profiles-editor-add-port-forward"),
        ));
        let dynamic = form.forward().kind == ForwardType::Dynamic;
        let separator = |text: &str| {
            Container::new(inline(appearance, text.to_string(), sub_color(appearance)))
                .with_margin_top(7.)
                .finish()
        };
        let boxed = |field: TextField, width: Option<f32>| -> Box<dyn Element> {
            let mut parts = vec![self.input(appearance, &self.editors[&field])];
            parts.extend(self.field_note(appearance, form, field, None));
            let element = Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_spacing(LABEL_GAP)
                .with_children(parts)
                .finish();
            match width {
                Some(width) => ConstrainedBox::new(element).with_width(width).finish(),
                None => Shrinkable::new(1., element).finish(),
            }
        };
        let mut addresses = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Start)
            .with_spacing(6.)
            .with_child(boxed(TextField::ForwardHost, None))
            .with_child(separator(":"))
            .with_child(boxed(TextField::ForwardPort, Some(PORT_WIDTH)))
            .with_child(separator("\u{2192}"));
        if dynamic {
            addresses.add_child(
                Shrinkable::new(
                    1.,
                    Container::new(inline(
                        appearance,
                        crate::t!("ssh-profiles-editor-forward-socks-proxy"),
                        main_color(appearance),
                    ))
                    .with_margin_top(7.)
                    .finish(),
                )
                .finish(),
            );
        } else {
            addresses.add_child(boxed(TextField::ForwardTargetAddress, None));
            addresses.add_child(separator(":"));
            addresses.add_child(boxed(TextField::ForwardTargetPort, Some(PORT_WIDTH)));
        }
        children.push(addresses.finish());
        children.push(labelled(
            self.label(
                appearance,
                form,
                crate::t!("ssh-profiles-editor-forward-description"),
                &[],
            ),
            vec![self.input(appearance, &self.editors[&TextField::ForwardDescription])],
        ));
        let kinds = [
            (
                ForwardType::Local,
                crate::t!("ssh-profiles-editor-forward-local"),
            ),
            (
                ForwardType::Remote,
                crate::t!("ssh-profiles-editor-forward-remote"),
            ),
            (
                ForwardType::Dynamic,
                crate::t!("ssh-profiles-editor-forward-dynamic"),
            ),
        ]
        .into_iter()
        .map(|(kind, label)| {
            (
                label,
                form.forward().kind == kind,
                Action::SetForwardKind(kind),
            )
        })
        .collect();
        children.push(
            Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
                .with_main_axis_size(MainAxisSize::Max)
                .with_child(self.pills(appearance, "forward-kind", kinds))
                .with_child(self.button(
                    appearance,
                    "forward-add",
                    ButtonVariant::Accent,
                    crate::t!("ssh-profiles-editor-forward-port"),
                    Action::AddForward,
                ))
                .finish(),
        );
        children
    }

    fn render_advanced(&self, appearance: &Appearance, form: &EditorForm) -> Vec<Box<dyn Element>> {
        let switches = [
            (
                BoolField::X11,
                crate::t!("ssh-profiles-editor-x11-forwarding"),
                None,
            ),
            (
                BoolField::AgentForward,
                crate::t!("ssh-profiles-editor-agent-forwarding"),
                None,
            ),
            (
                BoolField::SkipBanner,
                crate::t!("ssh-profiles-editor-skip-banner"),
                Some(crate::t!("ssh-profiles-editor-skip-banner-description")),
            ),
            (
                BoolField::ReuseSession,
                crate::t!("ssh-profiles-editor-reuse-session"),
                Some(crate::t!("ssh-profiles-editor-reuse-session-description")),
            ),
            (
                BoolField::RememberCwd,
                crate::t!("ssh-profiles-editor-remember-cwd"),
                Some(crate::t!("ssh-profiles-editor-remember-cwd-description")),
            ),
        ];
        let mut children: Vec<Box<dyn Element>> = switches
            .into_iter()
            .map(|(field, label, description)| {
                self.switch_row(appearance, form, field, label, description)
            })
            .collect();
        children.push(self.field(
            appearance,
            form,
            TextField::Cwd,
            crate::t!("ssh-profiles-editor-cwd"),
            Some(crate::t!("ssh-profiles-editor-cwd-description")),
        ));
        children.push(self.field(
            appearance,
            form,
            TextField::Term,
            crate::t!("ssh-profiles-editor-term"),
            Some(crate::t!("ssh-profiles-editor-term-description")),
        ));
        children.push(self.field(
            appearance,
            form,
            TextField::KeepaliveInterval,
            crate::t!("ssh-profiles-editor-keepalive-interval"),
            Some(crate::t!(
                "ssh-profiles-editor-keepalive-interval-description"
            )),
        ));
        children.push(self.field(
            appearance,
            form,
            TextField::KeepaliveCountMax,
            crate::t!("ssh-profiles-editor-keepalive-count"),
            None,
        ));
        children.push(self.field(
            appearance,
            form,
            TextField::ReadyTimeout,
            crate::t!("ssh-profiles-editor-ready-timeout"),
            Some(crate::t!("ssh-profiles-editor-ready-timeout-description")),
        ));
        let warn = [
            (
                WarnOnClose::Inherit,
                crate::t!("ssh-profiles-editor-warn-on-close-inherit"),
            ),
            (WarnOnClose::Yes, crate::t!("common-yes")),
            (WarnOnClose::No, crate::t!("common-no")),
        ]
        .into_iter()
        .map(|(warn, label)| {
            (
                label,
                form.values().warn_on_close == warn,
                Action::SetWarnOnClose(warn),
            )
        })
        .collect();
        children.push(labelled(
            self.label(
                appearance,
                form,
                crate::t!("ssh-profiles-editor-warn-on-close"),
                &[SettingKey::WarnOnClose],
            ),
            vec![self.pills(appearance, "warn-on-close", warn)],
        ));
        children
    }

    fn render_ciphers(&self, appearance: &Appearance, form: &EditorForm) -> Vec<Box<dyn Element>> {
        let mut children = vec![paragraph(
            appearance,
            crate::t!("ssh-profiles-editor-ciphers-empty-means-default"),
            sub_color(appearance),
        )];
        let Some(local) = &self.algorithms else {
            children.push(paragraph(
                appearance,
                crate::t!("ssh-profiles-editor-ciphers-loading"),
                sub_color(appearance),
            ));
            return children;
        };
        for kind in AlgorithmKind::ALL {
            let (label, offered) = match kind {
                AlgorithmKind::Cipher => (crate::t!("ssh-profiles-editor-ciphers"), &local.cipher),
                AlgorithmKind::Kex => (crate::t!("ssh-profiles-editor-kex"), &local.kex),
                AlgorithmKind::Hmac => (crate::t!("ssh-profiles-editor-hmac"), &local.hmac),
                AlgorithmKind::HostKey => {
                    (crate::t!("ssh-profiles-editor-host-key"), &local.host_key)
                }
                AlgorithmKind::Compression => (
                    crate::t!("ssh-profiles-editor-compression"),
                    &local.compression,
                ),
            };
            let enabled = form.algorithms(kind);
            // What is ticked stays listed, so that it can be unticked, also when this ssh
            // does not have it.
            let mut names: Vec<&String> = offered.iter().collect();
            names.extend(enabled.iter().filter(|name| !offered.contains(name)));
            let mut list = Wrap::row()
                .with_spacing(8.)
                .with_run_spacing(6.)
                .with_main_axis_size(MainAxisSize::Min);
            for name in names {
                list.add_child(
                    ConstrainedBox::new(self.checkbox(
                        appearance,
                        format!("algorithm-{kind:?}-{name}"),
                        name.clone(),
                        enabled.contains(name),
                        Action::ToggleAlgorithm(kind, name.clone()),
                    ))
                    .with_width(280.)
                    .finish(),
                );
            }
            children.push(labelled(
                self.label(appearance, form, label, &[kind.setting()]),
                vec![list.finish()],
            ));
        }
        children
    }

    fn render_colors(
        &self,
        appearance: &Appearance,
        form: &EditorForm,
        app: &AppContext,
    ) -> Vec<Box<dyn Element>> {
        let theme = appearance.theme();
        let current = form.values().terminal_color_scheme.clone();
        let mut chosen = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(12.);
        if current.is_empty() {
            chosen.add_child(inline(
                appearance,
                crate::t!("ssh-profiles-editor-color-scheme-app"),
                sub_color(appearance),
            ));
        } else {
            chosen.add_child(inline(appearance, current.clone(), main_color(appearance)));
            chosen.add_child(self.button(
                appearance,
                "scheme-clear",
                ButtonVariant::Link,
                crate::t!("ssh-profiles-editor-color-scheme-clear"),
                Action::SetColorScheme(String::new()),
            ));
        }
        let mut children = vec![
            labelled(
                self.label(
                    appearance,
                    form,
                    crate::t!("ssh-profiles-editor-color-scheme"),
                    &[SettingKey::TerminalColorScheme],
                ),
                vec![chosen.finish()],
            ),
            self.input(appearance, &self.scheme_search),
        ];
        let query = self
            .scheme_search
            .as_ref(app)
            .buffer_text(app)
            .trim()
            .to_lowercase();
        let hovered = internal_colors::fg_overlay_1(theme);
        let chosen_background = internal_colors::fg_overlay_3(theme);
        let mut list = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
        for scheme in self
            .schemes
            .iter()
            .filter(|scheme| scheme.name.to_lowercase().contains(&query))
        {
            let selected = scheme.name == current;
            let check: Box<dyn Element> = if selected {
                icon_element(Icon::Check, main_color(appearance), 14.)
            } else {
                ConstrainedBox::new(Empty::new().finish())
                    .with_width(14.)
                    .with_height(14.)
                    .finish()
            };
            let mut preview = Flex::row().with_spacing(2.);
            for color in &scheme.colors {
                preview.add_child(swatch(*color, 12.));
            }
            let row = Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(8.)
                .with_child(check)
                .with_child(
                    ConstrainedBox::new(
                        widgets::description_text(
                            scheme.name.clone(),
                            main_color(appearance),
                            appearance,
                        )
                        .finish(),
                    )
                    .with_width(SCHEME_NAME_WIDTH)
                    .finish(),
                )
                .with_child(preview.finish())
                .finish();
            let name = scheme.name.clone();
            list.add_child(
                Hoverable::new(self.mouse(format!("scheme-{name}")), move |mouse| {
                    let mut container = Container::new(row)
                        .with_horizontal_padding(8.)
                        .with_vertical_padding(5.)
                        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)));
                    if selected {
                        container = container.with_background(chosen_background);
                    } else if mouse.is_hovered() {
                        container = container.with_background(hovered);
                    }
                    container.finish()
                })
                .with_cursor(Cursor::PointingHand)
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(Action::SetColorScheme(name.clone()))
                })
                .finish(),
            );
        }
        children.push(list.finish());
        children
    }

    fn render_scripts(&self, appearance: &Appearance, form: &EditorForm) -> Vec<Box<dyn Element>> {
        let mut children = Vec::new();
        let scripts = form.scripts();
        if !scripts.is_empty() || form.overrides(SettingKey::Scripts) {
            children.push(self.label(
                appearance,
                form,
                crate::t!("ssh-profiles-editor-tab-login-scripts"),
                &[SettingKey::Scripts],
            ));
        }
        for (index, (script, row)) in scripts.iter().zip(&self.script_rows).enumerate() {
            let fields = Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(8.)
                .with_child(
                    Shrinkable::new(
                        1.,
                        labelled(
                            hint(appearance, crate::t!("ssh-profiles-editor-script-expect")),
                            vec![self.input(appearance, &row.expect)],
                        ),
                    )
                    .finish(),
                )
                .with_child(
                    Shrinkable::new(
                        1.,
                        labelled(
                            hint(appearance, crate::t!("ssh-profiles-editor-script-send")),
                            vec![self.input(appearance, &row.send)],
                        ),
                    )
                    .finish(),
                )
                .finish();
            let options = Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(12.)
                .with_child(self.checkbox(
                    appearance,
                    format!("script-regex-{index}"),
                    crate::t!("ssh-profiles-editor-script-regex"),
                    script.is_regex,
                    Action::ToggleScriptRegex(index),
                ))
                .with_child(self.checkbox(
                    appearance,
                    format!("script-optional-{index}"),
                    crate::t!("ssh-profiles-editor-script-optional"),
                    script.optional,
                    Action::ToggleScriptOptional(index),
                ))
                .with_child(Shrinkable::new(1., Empty::new().finish()).finish())
                .with_child(self.icon_action(
                    appearance,
                    format!("script-up-{index}"),
                    Icon::ArrowUp,
                    crate::t!("ssh-profiles-editor-script-move-up"),
                    Action::MoveScript(index, -1),
                ))
                .with_child(self.icon_action(
                    appearance,
                    format!("script-down-{index}"),
                    Icon::ArrowDown,
                    crate::t!("ssh-profiles-editor-script-move-down"),
                    Action::MoveScript(index, 1),
                ))
                .with_child(self.icon_action(
                    appearance,
                    format!("script-remove-{index}"),
                    Icon::Trash,
                    crate::t!("common-delete"),
                    Action::RemoveScript(index),
                ))
                .finish();
            children.push(
                Container::new(
                    Flex::column()
                        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                        .with_spacing(6.)
                        .with_child(fields)
                        .with_child(options)
                        .finish(),
                )
                .with_uniform_padding(10.)
                .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
                .finish(),
            );
        }
        children.push(
            Align::new(self.button(
                appearance,
                "script-add",
                ButtonVariant::Secondary,
                crate::t!("ssh-profiles-editor-script-new"),
                Action::AddScript,
            ))
            .left()
            .finish(),
        );
        children
    }

    fn render_input(&self, appearance: &Appearance, form: &EditorForm) -> Vec<Box<dyn Element>> {
        vec![self.dropdown_field(
            appearance,
            form,
            crate::t!("ssh-profiles-editor-backspace-mode"),
            &[SettingKey::Backspace],
            &self.backspace_dropdown,
            None,
        )]
    }

    fn render_right_column(
        &self,
        appearance: &Appearance,
        form: &EditorForm,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let tabs = EditorTab::ALL
            .iter()
            .map(|tab| SettingsTab::new(tab.label(), self.mouse(format!("tab-{tab:?}"))))
            .collect();
        let tab_bar = render_tab_selector(
            tabs,
            &self.tab.label(),
            |label, ctx| {
                if let Some(tab) = EditorTab::ALL.iter().find(|tab| tab.label() == label) {
                    ctx.dispatch_typed_action(Action::SelectTab(*tab));
                }
            },
            appearance,
        );
        let content = match self.tab {
            EditorTab::General => self.render_general(appearance, form),
            EditorTab::Ports => self.render_ports(appearance, form),
            EditorTab::Advanced => self.render_advanced(appearance, form),
            EditorTab::Ciphers => self.render_ciphers(appearance, form),
            EditorTab::Colors => self.render_colors(appearance, form, app),
            EditorTab::LoginScripts => self.render_scripts(appearance, form),
            EditorTab::Input => self.render_input(appearance, form),
        };
        // The column takes the dialog's whole height, so the rule at its left runs from the
        // header to the footer however little the tab holds.
        Flex::column()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(
                Container::new(tab_bar)
                    .with_padding_left(16.)
                    .with_padding_right(PADDING)
                    .with_padding_bottom(12.)
                    .finish(),
            )
            .with_child(
                Shrinkable::new(
                    1.,
                    scrollable(
                        appearance,
                        &self.right_scroll,
                        Container::new(column(content))
                            .with_padding_left(16.)
                            .with_padding_right(PADDING)
                            .with_padding_bottom(PADDING)
                            .finish(),
                    ),
                )
                .finish(),
            )
            .finish()
    }

    fn title(&self, form: &EditorForm) -> String {
        let name = form.text(TextField::Name).trim();
        match form.kind() {
            FormKind::GlobalDefaults => crate::t!("ssh-profiles-editor-title-defaults"),
            FormKind::Profile if name.is_empty() => {
                crate::t!("ssh-profiles-editor-title-new-profile")
            }
            FormKind::Group if name.is_empty() => {
                crate::t!("ssh-profiles-editor-title-new-group")
            }
            FormKind::Profile | FormKind::Group => name.to_string(),
        }
    }

    fn render_dialog(
        &self,
        appearance: &Appearance,
        form: &EditorForm,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let title = Text::new_inline(
            self.title(form),
            appearance.ui_font_family(),
            appearance.ui_font_heading_3(),
        )
        .with_color(theme.active_ui_text_color().into())
        .with_style(Properties::default().weight(Weight::Bold))
        .finish();
        let close = appearance
            .ui_builder()
            .close_button(24., self.mouse("close"))
            .build()
            .on_click(|ctx, _, _| ctx.dispatch_typed_action(Action::Cancel))
            .finish();
        let header = Container::new(
            Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(Shrinkable::new(1., title).finish())
                .with_child(close)
                .finish(),
        )
        .with_padding_left(PADDING)
        .with_padding_right(PADDING)
        .with_padding_top(20.)
        .with_padding_bottom(16.)
        .finish();

        let body = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(
                ConstrainedBox::new(self.render_left_column(appearance, form, app))
                    .with_width(LEFT_COLUMN_WIDTH)
                    .finish(),
            )
            .with_child(
                Shrinkable::new(
                    1.,
                    Container::new(self.render_right_column(appearance, form, app))
                        .with_border(Border::left(1.).with_border_fill(theme.outline()))
                        .finish(),
                )
                .finish(),
            )
            .finish();

        let footer = Container::new(
            Container::new(
                Flex::row()
                    .with_main_axis_size(MainAxisSize::Max)
                    .with_main_axis_alignment(MainAxisAlignment::End)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(8.)
                    .with_child(self.button(
                        appearance,
                        "cancel",
                        ButtonVariant::Secondary,
                        crate::t!("common-cancel"),
                        Action::Cancel,
                    ))
                    .with_child(self.button(
                        appearance,
                        "save",
                        ButtonVariant::Accent,
                        crate::t!("common-save"),
                        Action::Save,
                    ))
                    .finish(),
            )
            .with_vertical_padding(12.)
            .with_horizontal_padding(PADDING)
            .finish(),
        )
        .with_border(Border::top(1.).with_border_fill(theme.outline()))
        .finish();

        let panel = ConstrainedBox::new(
            Container::new(
                Flex::column()
                    .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                    .with_child(header)
                    .with_child(Shrinkable::new(1., body).finish())
                    .with_child(footer)
                    .finish(),
            )
            .with_background(theme.background())
            .with_border(Border::all(1.).with_border_fill(theme.outline()))
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
            .finish(),
        )
        .with_width(DIALOG_WIDTH)
        .with_height(DIALOG_HEIGHT)
        .finish();
        // Clicks on the dialog's own background end here.
        let panel = Hoverable::new(self.mouse("dialog"), move |_| panel)
            .on_mouse_down(|_, _, _| {})
            .finish();
        within_window(SavePosition::new(panel, DIALOG_POSITION_ID).finish())
    }

    /// A small panel over the dialog. The one on top takes every click: one outside it
    /// dismisses it.
    fn overlay(
        &self,
        appearance: &Appearance,
        key: &str,
        width: f32,
        content: Box<dyn Element>,
        on_top: bool,
        dismiss: Action,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let panel = ConstrainedBox::new(
            Container::new(content)
                .with_uniform_padding(20.)
                .with_background(theme.surface_1())
                .with_border(Border::all(1.).with_border_fill(theme.outline()))
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
                .finish(),
        )
        .with_width(width)
        .finish();
        let panel = Hoverable::new(self.mouse(key), move |_| panel)
            .on_mouse_down(|_, _, _| {})
            .finish();
        let panel = if on_top {
            Dismiss::new(panel)
                .prevent_interaction_with_other_elements()
                .on_dismiss(move |ctx, _| ctx.dispatch_typed_action(dismiss.clone()))
                .finish()
        } else {
            panel
        };
        within_window(panel)
    }

    fn buttons_row(buttons: Vec<Box<dyn Element>>) -> Box<dyn Element> {
        Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::End)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_children(buttons)
            .finish()
    }

    fn render_prompt(
        &self,
        appearance: &Appearance,
        prompt: &Prompt,
        on_top: bool,
    ) -> Box<dyn Element> {
        let editor = if prompt.kind.is_secret() {
            &self.secret_editor
        } else {
            &self.prompt_editor
        };
        let content = column(vec![
            heading(appearance, prompt.title.clone()),
            self.input(appearance, editor),
            Self::buttons_row(vec![
                self.button(
                    appearance,
                    "prompt-cancel",
                    ButtonVariant::Secondary,
                    crate::t!("common-cancel"),
                    Action::PromptCancel,
                ),
                self.button(
                    appearance,
                    "prompt-ok",
                    ButtonVariant::Accent,
                    crate::t!("common-ok"),
                    Action::PromptSubmit,
                ),
            ]),
        ]);
        self.overlay(
            appearance,
            "prompt",
            400.,
            content,
            on_top,
            Action::PromptCancel,
        )
    }

    fn render_confirm(&self, appearance: &Appearance, confirm: &Confirm) -> Box<dyn Element> {
        let mut parts = vec![heading(appearance, confirm.title.clone())];
        if let Some(detail) = &confirm.detail {
            parts.push(paragraph(appearance, detail.clone(), sub_color(appearance)));
        }
        parts.push(Self::buttons_row(vec![
            self.button(
                appearance,
                "confirm-cancel",
                ButtonVariant::Secondary,
                confirm.cancel.clone(),
                Action::ConfirmCancel,
            ),
            self.button(
                appearance,
                "confirm-accept",
                if confirm.dangerous {
                    ButtonVariant::Error
                } else {
                    ButtonVariant::Accent
                },
                confirm.accept.clone(),
                Action::ConfirmAccept,
            ),
        ]));
        self.overlay(
            appearance,
            "confirm",
            400.,
            column(parts),
            true,
            Action::ConfirmCancel,
        )
    }

    fn render_credentials(
        &self,
        appearance: &Appearance,
        manager: &CredentialManager,
        on_top: bool,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let hovered = internal_colors::fg_overlay_3(theme);
        let selected_background = theme.surface_3();
        let mut list = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(2.);
        for (index, credential) in manager.items.iter().enumerate() {
            let selected = manager.selected == Some(index);
            let name = if credential.label.is_empty() {
                crate::t!("ssh-profiles-editor-credential-unnamed")
            } else {
                credential.label.clone()
            };
            let mut texts = Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_child(inline(appearance, name, main_color(appearance)));
            if !credential.username.is_empty() {
                texts.add_child(hint(appearance, credential.username.clone()));
            }
            let row = Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(8.)
                .with_child(icon_element(
                    if credential.kind == CredentialKind::Key {
                        Icon::Key
                    } else {
                        Icon::Lock
                    },
                    sub_color(appearance),
                    14.,
                ))
                .with_child(Shrinkable::new(1., texts.finish()).finish())
                .finish();
            list.add_child(
                Hoverable::new(
                    self.mouse(format!("credential-{}", credential.id)),
                    move |mouse| {
                        let mut container = Container::new(row)
                            .with_horizontal_padding(8.)
                            .with_vertical_padding(6.)
                            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)));
                        if selected {
                            container = container.with_background(selected_background);
                        } else if mouse.is_hovered() {
                            container = container.with_background(hovered);
                        }
                        container.finish()
                    },
                )
                .with_cursor(Cursor::PointingHand)
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(Action::CredentialSelect(index))
                })
                .finish(),
            );
        }
        let left = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(8.)
            .with_child(self.button(
                appearance,
                "credential-add",
                ButtonVariant::Secondary,
                crate::t!("ssh-profiles-editor-credential-add"),
                Action::CredentialAdd,
            ))
            .with_child(
                Shrinkable::new(
                    1.,
                    scrollable(appearance, &self.credentials_scroll, list.finish()),
                )
                .finish(),
            )
            .finish();

        let plain_label = |text: String| inline(appearance, text, sub_color(appearance));
        let right: Box<dyn Element> =
            match manager.selected.and_then(|index| manager.items.get(index)) {
                None => paragraph(
                    appearance,
                    crate::t!("ssh-profiles-editor-credential-empty"),
                    sub_color(appearance),
                ),
                Some(credential) => {
                    let is_key = credential.kind == CredentialKind::Key;
                    let mut fields = vec![
                        labelled(
                            plain_label(crate::t!("ssh-profiles-editor-credential-label")),
                            vec![self.input(appearance, &self.credential_editors[0])],
                        ),
                        labelled(
                            plain_label(crate::t!("ssh-profiles-editor-username")),
                            vec![self.input(appearance, &self.credential_editors[1])],
                        ),
                        labelled(
                            plain_label(crate::t!("ssh-profiles-editor-credential-kind")),
                            vec![self.pills(
                                appearance,
                                "credential-kind",
                                vec![
                                    (
                                        crate::t!("ssh-profiles-editor-auth-password"),
                                        !is_key,
                                        Action::CredentialSetKind(CredentialKind::Password),
                                    ),
                                    (
                                        crate::t!("ssh-profiles-editor-credential-key-file"),
                                        is_key,
                                        Action::CredentialSetKind(CredentialKind::Key),
                                    ),
                                ],
                            )],
                        ),
                    ];
                    if is_key {
                        fields.push(labelled(
                            plain_label(crate::t!("ssh-profiles-editor-credential-key-file")),
                            vec![
                                Flex::row()
                                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                                    .with_spacing(6.)
                                    .with_child(
                                        Shrinkable::new(
                                            1.,
                                            self.input(appearance, &self.credential_editors[2]),
                                        )
                                        .finish(),
                                    )
                                    .with_child(self.icon_action(
                                        appearance,
                                        "credential-pick-key".to_string(),
                                        Icon::Folder,
                                        crate::t!("ssh-profiles-editor-add-private-key"),
                                        Action::CredentialPickKey,
                                    ))
                                    .finish(),
                            ],
                        ));
                    }
                    let (saved, unsaved, set) = if is_key {
                        (
                            crate::t!("ssh-profiles-editor-passphrase-saved"),
                            crate::t!("ssh-profiles-editor-passphrase-unsaved"),
                            crate::t!("ssh-profiles-editor-set-passphrase"),
                        )
                    } else {
                        (
                            crate::t!("ssh-profiles-editor-credential-password-saved"),
                            crate::t!("ssh-profiles-editor-password-unsaved"),
                            crate::t!("ssh-profiles-editor-set-password"),
                        )
                    };
                    // A passphrase is kept under its key, so it waits for the key's path.
                    if !is_key || !credential.key_path.trim().is_empty() {
                        fields.push(self.secret_row(
                            appearance,
                            "credential-secret",
                            manager.has_secret,
                            saved,
                            unsaved,
                            set,
                            Action::CredentialSetSecret,
                            Action::CredentialForgetSecret,
                        ));
                    }
                    fields.push(natural_width(self.button(
                        appearance,
                        "credential-delete",
                        ButtonVariant::Error,
                        crate::t!("common-delete"),
                        Action::CredentialDelete,
                    )));
                    column(fields)
                }
            };

        let body = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(16.)
            .with_child(ConstrainedBox::new(left).with_width(200.).finish())
            .with_child(Shrinkable::new(1., right).finish())
            .finish();
        let content = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(16.)
            .with_child(heading(
                appearance,
                crate::t!("ssh-profiles-editor-credentials-title"),
            ))
            // The list gives way first when the window is lower than the panel.
            .with_child(
                Shrinkable::new(1., ConstrainedBox::new(body).with_height(340.).finish()).finish(),
            )
            .with_child(Self::buttons_row(vec![
                self.button(
                    appearance,
                    "credentials-cancel",
                    ButtonVariant::Secondary,
                    crate::t!("common-cancel"),
                    Action::CredentialsCancel,
                ),
                self.button(
                    appearance,
                    "credentials-done",
                    ButtonVariant::Accent,
                    crate::t!("ssh-profiles-editor-credentials-done"),
                    Action::CredentialsDone,
                ),
            ]))
            .finish();
        self.overlay(
            appearance,
            "credentials",
            640.,
            content,
            on_top,
            Action::CredentialsCancel,
        )
    }

    pub(super) fn render_editor(&self, app: &AppContext) -> Box<dyn Element> {
        let Some(form) = &self.form else {
            return Empty::new().finish();
        };
        let appearance = Appearance::as_ref(app);
        let mut stack = Stack::new();
        stack.add_positioned_child(self.render_dialog(appearance, form, app), centered());
        if let Some(manager) = &self.credentials {
            let on_top = self.prompt.is_none() && self.confirm.is_none();
            stack.add_positioned_overlay_child(backdrop(), backdrop_position());
            stack.add_positioned_overlay_child(
                self.render_credentials(appearance, manager, on_top),
                centered(),
            );
        }
        if let Some(prompt) = &self.prompt {
            stack.add_positioned_overlay_child(backdrop(), backdrop_position());
            stack.add_positioned_overlay_child(
                self.render_prompt(appearance, prompt, self.confirm.is_none()),
                centered(),
            );
        }
        if let Some(confirm) = &self.confirm {
            stack.add_positioned_overlay_child(backdrop(), backdrop_position());
            stack
                .add_positioned_overlay_child(self.render_confirm(appearance, confirm), centered());
        }
        let background = Container::new(Align::new(stack.finish()).finish())
            .with_background_color(ColorU::new(0, 0, 0, 153))
            .finish();
        // Nothing under the dialog is to be reached while it is open.
        Hoverable::new(self.mouse("background"), move |_| background)
            .on_mouse_down(|_, _, _| {})
            .finish()
    }
}

/// `panel` kept off the window's edges. A panel is laid out within the window less this
/// margin, so one larger than a small window shrinks to it and scrolls inside, where it
/// would otherwise be cut off.
fn within_window(panel: Box<dyn Element>) -> Box<dyn Element> {
    Container::new(panel)
        .with_uniform_margin(WINDOW_MARGIN)
        .finish()
}

/// `element` at its own width at the left of a column that stretches its children.
fn natural_width(element: Box<dyn Element>) -> Box<dyn Element> {
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_child(element)
        .finish()
}

/// A layer that dims everything under the box laid over the dialog next.
fn backdrop() -> Box<dyn Element> {
    ConstrainedBox::new(
        Container::new(Empty::new().finish())
            .with_background_color(ColorU::new(0, 0, 0, 115))
            .finish(),
    )
    .with_width(BACKDROP_SIZE)
    .with_height(BACKDROP_SIZE)
    .finish()
}

fn backdrop_position() -> OffsetPositioning {
    OffsetPositioning::offset_from_parent(
        vec2f(0., 0.),
        ParentOffsetBounds::Unbounded,
        ParentAnchor::Center,
        ChildAnchor::Center,
    )
}

/// The icon a profile or a group has when it stores none.
fn icons_default(is_group: bool) -> Icon {
    if is_group {
        Icon::Folder
    } else {
        Icon::Server01
    }
}

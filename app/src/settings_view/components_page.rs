// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The settings page of the add-on components: for each component a row per platform with what
//! this computer has of it, and buttons to download it, to stop that and to remove it.

use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::color::internal_colors;
use warpui::clipboard::ClipboardContent;
use warpui::elements::{
    ConstrainedBox, Container, CrossAxisAlignment, Element, Empty, Flex, MainAxisAlignment,
    MainAxisSize, MouseStateHandle, ParentElement, SavePosition, Shrinkable, Text,
};
use warpui::platform::Cursor;
use warpui::ui_components::button::{ButtonTooltipPosition, ButtonVariant};
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::{AppContext, Entity, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle};
use zap_ng_components::{Component, Package, Refusal, Unknown, Verification};

use super::SettingsSection;
use super::motion::{Collapse, EasedHandle, ProgressBar, SlideIn, SlideInHandle};
use super::settings_page::{
    MatchData, PageType, SettingsPageMeta, SettingsPageViewHandle, SettingsWidget,
    TOGGLE_BUTTON_RIGHT_PADDING, render_page_title, render_sub_header_with_description,
};
use crate::add_on_components::{AddOnComponents, Check, Entry, Failure, FileOnDisk, State};
use crate::view_components::DismissibleToast;
use crate::workspace::ToastStack;

/// The space between a platform and the next one.
const ROW_BOTTOM_MARGIN: f32 = 12.;
/// The columns, which hold the same place in every row.
const VERSION_WIDTH: f32 = 140.;
const SIZE_WIDTH: f32 = 60.;
const BUTTONS_WIDTH: f32 = 170.;
/// A row without a button is as high as one with.
const LINE_HEIGHT: f32 = 32.;

#[derive(Clone, Debug, PartialEq)]
pub enum ComponentsPageAction {
    Download(Package),
    Cancel(Package),
    Remove(Package),
    /// Copies a file's SHA-256.
    CopyHash(String),
}

/// A button of a row, by its place.
#[derive(Clone, Copy, Debug)]
pub enum RowButton {
    /// Downloads, or stops that.
    First,
    Remove,
    /// The stored file's SHA-256, which a click copies.
    Hash,
}

/// The saved position of a row's button.
pub fn button_position_id(package: &Package, button: RowButton) -> String {
    format!("components_page:{package:?}:{button:?}")
}

/// What a row shows below its first line.
#[derive(Clone, Debug, PartialEq)]
enum Detail {
    /// How much of the download has come, 0 to 1.
    Progress(f32),
    Failure(String),
}

/// A row, with what it keeps between frames.
struct Row {
    package: Package,
    state: State,
    /// Stays when the store no longer has it, to be seen while its line closes.
    file: Option<FileOnDisk>,
    is_stored: bool,
    /// Stays when the state no longer has it, to be seen while it closes.
    detail: Option<Detail>,
    detail_is_open: bool,
    first_button: MouseStateHandle,
    second_button: MouseStateHandle,
    hash_button: MouseStateHandle,
    file_height: EasedHandle,
    check_slide: SlideInHandle,
    state_slide: SlideInHandle,
    detail_height: EasedHandle,
    progress: EasedHandle,
}

impl Row {
    fn new(entry: &Entry) -> Self {
        let mut row = Self::of(entry.package.clone());
        row.update(&entry.state, entry.file.as_ref());
        row
    }

    fn of(package: Package) -> Self {
        Self {
            package,
            state: State::Unknown,
            file: None,
            is_stored: false,
            detail: None,
            detail_is_open: false,
            first_button: MouseStateHandle::default(),
            second_button: MouseStateHandle::default(),
            hash_button: MouseStateHandle::default(),
            file_height: EasedHandle::default(),
            check_slide: SlideInHandle::default(),
            state_slide: SlideInHandle::default(),
            detail_height: EasedHandle::default(),
            progress: EasedHandle::default(),
        }
    }

    fn update(&mut self, state: &State, file: Option<&FileOnDisk>) {
        self.is_stored = file.is_some();
        if let Some(file) = file {
            self.file = Some(file.clone());
        }
        if self.state == *state {
            return;
        }
        let was_downloading = matches!(self.state, State::Downloading { .. });
        self.state = state.clone();
        self.detail_is_open = match state {
            State::Downloading { received, total } => {
                if !was_downloading {
                    // The bar of the download before is not where this one starts from.
                    self.progress = EasedHandle::default();
                }
                self.detail = Some(Detail::Progress(share_of(*received, *total)));
                true
            }
            State::Failed(failure) => {
                self.detail = Some(Detail::Failure(failure_text(failure)));
                true
            }
            State::Refused(refusal) => {
                self.detail = Some(Detail::Failure(refusal_text(*refusal)));
                true
            }
            State::Downloaded if was_downloading => {
                self.detail = Some(Detail::Progress(1.));
                false
            }
            State::Unknown | State::NotDownloaded | State::Downloaded | State::Outdated => false,
        };
    }
}

pub struct ComponentsPageView {
    page: PageType<Self>,
    rows: Vec<Row>,
}

impl ComponentsPageView {
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        let components = AddOnComponents::handle(ctx);
        ctx.observe(&components, |view, components, ctx| {
            let entries = components.as_ref(ctx).entries();
            for (row, entry) in view.rows.iter_mut().zip(entries) {
                row.update(&entry.state, entry.file.as_ref());
            }
            ctx.notify();
        });
        let mut widgets: Vec<Box<dyn SettingsWidget<View = Self>>> = vec![Box::new(TitleWidget)];
        for component in Component::ALL {
            widgets.push(Box::new(ComponentWidget { component }));
        }
        Self {
            page: PageType::new_uncategorized(widgets, None),
            rows: components
                .as_ref(ctx)
                .entries()
                .iter()
                .map(Row::new)
                .collect(),
        }
    }
}

impl Entity for ComponentsPageView {
    type Event = ();
}

impl TypedActionView for ComponentsPageView {
    type Action = ComponentsPageAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        if let ComponentsPageAction::CopyHash(hash) = action {
            ctx.clipboard()
                .write(ClipboardContent::plain_text(hash.clone()));
            let window_id = ctx.window_id();
            ToastStack::handle(ctx).update(ctx, |toasts, ctx| {
                let toast = DismissibleToast::default(crate::t!("common-copied-to-clipboard"));
                toasts.add_ephemeral_toast(toast, window_id, ctx);
            });
            return;
        }
        AddOnComponents::handle(ctx).update(ctx, |components, ctx| match action {
            ComponentsPageAction::Download(package) => components.download(package, ctx),
            ComponentsPageAction::Cancel(package) => components.cancel(package, ctx),
            ComponentsPageAction::Remove(package) => components.remove(package, ctx),
            ComponentsPageAction::CopyHash(_) => {}
        });
    }
}

impl View for ComponentsPageView {
    fn ui_name() -> &'static str {
        "ComponentsSettingsPage"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        self.page.render(self, app)
    }
}

impl SettingsPageMeta for ComponentsPageView {
    fn section() -> SettingsSection {
        SettingsSection::Components
    }

    fn on_page_selected(&mut self, _allow_steal_focus: bool, ctx: &mut ViewContext<Self>) {
        AddOnComponents::handle(ctx).update(ctx, |components, ctx| components.refresh(ctx));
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

impl From<ViewHandle<ComponentsPageView>> for SettingsPageViewHandle {
    fn from(view_handle: ViewHandle<ComponentsPageView>) -> Self {
        SettingsPageViewHandle::Components(view_handle)
    }
}

/// How much of a download has come, 0 to 1; 0 while its size is not known.
fn share_of(received: u64, total: Option<u64>) -> f32 {
    match total {
        Some(total) if total > 0 => (received as f64 / total as f64) as f32,
        _ => 0.,
    }
}

fn megabytes(bytes: u64) -> u64 {
    const MEGABYTE: u64 = 1024 * 1024;
    (bytes + MEGABYTE / 2) / MEGABYTE
}

/// What the row says of a download under way.
fn progress_text(received: u64, total: Option<u64>) -> String {
    match total {
        Some(total) => format!("{} / {} MB", megabytes(received), megabytes(total)),
        None => format!("{} MB", megabytes(received)),
    }
}

fn failure_text(failure: &Failure) -> String {
    match failure {
        Failure::NotPublished => crate::t!("settings-components-failed-not-published"),
        Failure::TimedOut => crate::t!("settings-components-failed-timed-out"),
        Failure::Network => crate::t!("settings-components-failed-network"),
        Failure::Disk(reason) => {
            crate::t!("settings-components-failed-disk", reason = reason.as_str())
        }
        Failure::Unverified => crate::t!("settings-components-failed-unverified"),
    }
}

fn refusal_text(refusal: Refusal) -> String {
    match refusal {
        Refusal::Damaged | Refusal::NotAsPublished => {
            crate::t!("settings-components-refused-not-as-published")
        }
        Refusal::PublishedUnsigned => crate::t!("settings-components-refused-unsigned"),
    }
}

fn component_title(component: Component) -> String {
    match component {
        // The same in every language.
        Component::SshExtension => "ZapNG SSH Extension".to_owned(),
    }
}

fn component_description(component: Component) -> String {
    match component {
        Component::SshExtension => crate::t!("settings-components-ssh-extension-description"),
    }
}

fn platform_name(package: &Package) -> String {
    use remote_server::setup::{RemoteArch, RemoteOs};
    match (&package.platform.os, &package.platform.arch) {
        (RemoteOs::Linux, RemoteArch::X86_64) => "Linux x86_64".to_owned(),
        (RemoteOs::Linux, RemoteArch::Aarch64) => "Linux aarch64".to_owned(),
        (RemoteOs::MacOs, RemoteArch::Aarch64) => {
            crate::t!("settings-components-platform-macos-apple")
        }
        (RemoteOs::MacOs, RemoteArch::X86_64) => {
            crate::t!("settings-components-platform-macos-intel")
        }
    }
}

struct TitleWidget;

impl SettingsWidget for TitleWidget {
    type View = ComponentsPageView;

    fn search_terms(&self) -> &str {
        "add-on components downloads"
    }

    fn render(
        &self,
        _view: &Self::View,
        appearance: &Appearance,
        _app: &AppContext,
    ) -> Box<dyn Element> {
        render_page_title(&crate::t!("settings-section-components"), appearance)
    }
}

/// A component: what it is for, and its platforms.
struct ComponentWidget {
    component: Component,
}

impl SettingsWidget for ComponentWidget {
    type View = ComponentsPageView;

    fn search_terms(&self) -> &str {
        match self.component {
            Component::SshExtension => {
                "zapng ssh extension remote host server offline download remove linux macos \
                 x86_64 aarch64 apple silicon intel"
            }
        }
    }

    fn render(
        &self,
        view: &Self::View,
        appearance: &Appearance,
        _app: &AppContext,
    ) -> Box<dyn Element> {
        let mut column = Flex::column().with_child(render_sub_header_with_description(
            appearance,
            component_title(self.component),
            component_description(self.component),
        ));
        for row in &view.rows {
            if row.package.component == self.component {
                column.add_child(render_row(row, appearance));
            }
        }
        column.finish()
    }
}

fn dim_color(appearance: &Appearance) -> pathfinder_color::ColorU {
    internal_colors::text_sub(appearance.theme(), appearance.theme().surface_1())
}

fn render_paragraph(
    text: String,
    color: pathfinder_color::ColorU,
    appearance: &Appearance,
) -> Box<dyn Element> {
    appearance
        .ui_builder()
        .paragraph(text)
        .with_style(UiComponentStyles {
            font_color: Some(color),
            font_size: Some(12.),
            ..Default::default()
        })
        .build()
        .finish()
}

/// A text in the columns beside a platform.
fn render_cell(text: String, width: f32, appearance: &Appearance) -> Box<dyn Element> {
    ConstrainedBox::new(
        Text::new_inline(text, appearance.ui_font_family(), 12.)
            .with_color(dim_color(appearance))
            .finish(),
    )
    .with_width(width)
    .finish()
}

fn render_row(row: &Row, appearance: &Appearance) -> Box<dyn Element> {
    let name = Text::new_inline(
        platform_name(&row.package),
        appearance.ui_font_family(),
        appearance.ui_font_body(),
    )
    .with_color(appearance.theme().active_ui_text_color().into())
    .finish();
    let line = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_child(Shrinkable::new(1., name).finish())
        .with_child(
            SlideIn::new(
                render_state(row, appearance),
                kind_of(&row.state),
                row.state_slide.clone(),
            )
            .finish(),
        );
    let file = match &row.file {
        Some(file) => render_file(row, file, appearance),
        None => Empty::new().finish(),
    };
    let detail = match &row.detail {
        Some(Detail::Progress(share)) => ProgressBar::new(
            *share,
            appearance.theme().accent(),
            appearance.theme().surface_3(),
            row.progress.clone(),
        )
        .finish(),
        Some(Detail::Failure(text)) => render_paragraph(
            text.clone(),
            appearance.theme().ui_error_color(),
            appearance,
        ),
        None => Empty::new().finish(),
    };
    Container::new(
        Flex::column()
            .with_child(line.finish())
            .with_child(Collapse::new(file, row.is_stored, row.file_height.clone()).finish())
            .with_child(
                Collapse::new(
                    Container::new(detail).with_margin_top(6.).finish(),
                    row.detail_is_open,
                    row.detail_height.clone(),
                )
                .finish(),
            )
            .finish(),
    )
    .with_margin_bottom(ROW_BOTTOM_MARGIN)
    // The buttons end where the other pages' controls do.
    .with_margin_right(TOGGLE_BUTTON_RIGHT_PADDING)
    .finish()
}

/// The stored file's SHA-256 and whether the release vouches for it.
fn render_file(row: &Row, file: &FileOnDisk, appearance: &Appearance) -> Box<dyn Element> {
    let mut line = Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(12.);
    if let Some(sha256) = &file.sha256 {
        line.add_child(
            SavePosition::new(
                render_hash(sha256, &row.hash_button, appearance),
                &button_position_id(&row.package, RowButton::Hash),
            )
            .finish(),
        );
    }
    if let Some(check) = render_check(file.check, appearance) {
        line.add_child(
            SlideIn::new(check, kind_of_check(file.check), row.check_slide.clone()).finish(),
        );
    }
    line.finish()
}

/// The start of a SHA-256. All of it is in the tooltip, and copied with a click.
fn render_hash(
    sha256: &str,
    mouse_state: &MouseStateHandle,
    appearance: &Appearance,
) -> Box<dyn Element> {
    const SHOWN: usize = 12;
    let shown = sha256.get(..SHOWN).unwrap_or(sha256).to_owned();
    let tooltip = appearance
        .ui_builder()
        .tool_tip(sha256.to_owned())
        .build()
        .finish();
    let action = ComponentsPageAction::CopyHash(sha256.to_owned());
    let hovered = UiComponentStyles {
        font_color: Some(appearance.theme().active_ui_text_color().into()),
        ..Default::default()
    };
    appearance
        .ui_builder()
        .button(ButtonVariant::Text, mouse_state.clone())
        .with_text_label(shown)
        .with_style(UiComponentStyles {
            font_family_id: Some(appearance.monospace_font_family()),
            font_color: Some(dim_color(appearance)),
            font_size: Some(12.),
            padding: Some(Coords::uniform(0.)),
            ..Default::default()
        })
        .with_hovered_styles(hovered)
        .with_tooltip(move || tooltip)
        .with_tooltip_position(ButtonTooltipPosition::BelowLeft)
        .build()
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
        .finish()
}

/// Whether the release vouches for a file: an icon and a word.
fn render_check(check: Check, appearance: &Appearance) -> Option<Box<dyn Element>> {
    const ICON_SIZE: f32 = 14.;
    let theme = appearance.theme();
    let dim = dim_color(appearance);
    let (icon, color, text) = match check {
        Check::NotBegun => return None,
        Check::Running => (
            Icon::Loading,
            dim,
            crate::t!("settings-components-verifying"),
        ),
        Check::Done(Verification::Verified) => (
            Icon::Check,
            theme.ui_green_color(),
            crate::t!("settings-components-verified"),
        ),
        Check::Done(Verification::Unknown(Unknown::NoAnswer)) => (
            Icon::AlertCircle,
            theme.ui_warning_color(),
            crate::t!("settings-components-unknown-no-answer"),
        ),
        Check::Done(Verification::Unknown(Unknown::NoLongerPublished)) => (
            Icon::AlertCircle,
            theme.ui_warning_color(),
            crate::t!("settings-components-unknown-no-longer-published"),
        ),
        Check::Done(Verification::Refused(_)) => (
            Icon::AlertTriangle,
            theme.ui_error_color(),
            crate::t!("settings-components-verification-failed"),
        ),
    };
    let icon = ConstrainedBox::new(icon.to_warpui_icon(color.into()).finish())
        .with_width(ICON_SIZE)
        .with_height(ICON_SIZE)
        .finish();
    let text = Text::new_inline(text, appearance.ui_font_family(), 12.)
        .with_color(if matches!(check, Check::Done(Verification::Refused(_))) {
            color
        } else {
            dim
        })
        .finish();
    Some(
        Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(4.)
            .with_child(icon)
            .with_child(text)
            .finish(),
    )
}

/// Tells the checks apart whose words differ.
fn kind_of_check(check: Check) -> u8 {
    match check {
        Check::NotBegun => 0,
        Check::Running => 1,
        Check::Done(Verification::Verified) => 2,
        Check::Done(Verification::Unknown(Unknown::NoAnswer)) => 3,
        Check::Done(Verification::Unknown(Unknown::NoLongerPublished)) => 4,
        Check::Done(Verification::Refused(_)) => 5,
    }
}

/// Tells the states apart whose texts and buttons differ.
fn kind_of(state: &State) -> u8 {
    match state {
        State::Unknown => 0,
        State::NotDownloaded => 1,
        State::Downloading { .. } => 2,
        State::Downloaded => 3,
        State::Outdated => 4,
        State::Failed(_) => 5,
        State::Refused(_) => 6,
    }
}

/// The state in words, and what can be done about it.
fn render_state(row: &Row, appearance: &Appearance) -> Box<dyn Element> {
    const WHOLE_WIDTH: f32 = VERSION_WIDTH + SIZE_WIDTH;
    let whole = |text: String| render_cell(text, WHOLE_WIDTH, appearance);
    let mut line = Flex::row().with_cross_axis_alignment(CrossAxisAlignment::Center);
    let mut buttons = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_spacing(8.)
        .with_main_axis_alignment(MainAxisAlignment::End)
        .with_cross_axis_alignment(CrossAxisAlignment::Center);
    let package = &row.package;
    let first_button = |label: String, action: ComponentsPageAction| {
        let button = render_button(label, &row.first_button, action, appearance);
        SavePosition::new(button, &button_position_id(package, RowButton::First)).finish()
    };
    let download =
        |label: String| first_button(label, ComponentsPageAction::Download(package.clone()));
    let remove = || {
        let button = render_button(
            crate::t!("settings-components-remove"),
            &row.second_button,
            ComponentsPageAction::Remove(package.clone()),
            appearance,
        );
        SavePosition::new(button, &button_position_id(package, RowButton::Remove)).finish()
    };
    // The version and the size of the stored file, if it is of the app's version.
    let wanted_file = row
        .file
        .as_ref()
        .filter(|file| row.is_stored && file.is_wanted);
    let version_and_size = |line: &mut Flex, file: &FileOnDisk| {
        let size = format!("{} MB", megabytes(file.size));
        line.add_child(render_cell(
            file.version().to_owned(),
            VERSION_WIDTH,
            appearance,
        ));
        line.add_child(render_cell(size, SIZE_WIDTH, appearance));
    };
    match &row.state {
        State::Unknown => line.add_child(whole(String::new())),
        State::NotDownloaded => {
            line.add_child(whole(crate::t!("settings-components-not-downloaded")));
            buttons.add_child(download(crate::t!("settings-components-download")));
        }
        State::Downloading { received, total } => {
            line.add_child(whole(progress_text(*received, *total)));
            buttons.add_child(first_button(
                crate::t!("settings-components-cancel"),
                ComponentsPageAction::Cancel(package.clone()),
            ));
        }
        State::Downloaded | State::Refused(_) => {
            if let Some(file) = wanted_file {
                version_and_size(&mut line, file);
            }
            if matches!(row.state, State::Refused(_)) {
                buttons.add_child(download(crate::t!("settings-components-download-again")));
            }
            buttons.add_child(remove());
        }
        State::Outdated => {
            line.add_child(whole(crate::t!("settings-components-outdated")));
            buttons.add_child(download(crate::t!("settings-components-update")));
            buttons.add_child(remove());
        }
        State::Failed(_) => {
            match wanted_file {
                Some(file) => version_and_size(&mut line, file),
                None if row.is_stored => {
                    line.add_child(whole(crate::t!("settings-components-outdated")));
                }
                None => line.add_child(whole(crate::t!("settings-components-not-downloaded"))),
            }
            buttons.add_child(download(crate::t!("settings-components-retry")));
            if row.is_stored {
                buttons.add_child(remove());
            }
        }
    }
    line.add_child(
        ConstrainedBox::new(buttons.finish())
            .with_width(BUTTONS_WIDTH)
            .with_min_height(LINE_HEIGHT)
            .finish(),
    );
    line.finish()
}

fn render_button(
    label: String,
    mouse_state: &MouseStateHandle,
    action: ComponentsPageAction,
    appearance: &Appearance,
) -> Box<dyn Element> {
    appearance
        .ui_builder()
        .button(ButtonVariant::Secondary, mouse_state.clone())
        .with_text_label(label)
        .with_style(UiComponentStyles::default().set_padding(Coords::uniform(6.)))
        .build()
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
        .finish()
}

#[cfg(test)]
#[path = "components_page_tests.rs"]
mod tests;

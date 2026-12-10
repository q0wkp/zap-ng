// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Steps that walk through Tabby's color schemes in the theme chooser: open it, switch to the
//! Tabby group, choose a dark and a light scheme, and see the window take their colors.

use std::time::Duration;

use settings::Setting as _;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::theme::ColorScheme;
use warpui::integration::TestStep;
use warpui::{SingletonEntity as _, async_assert};

use crate::integration_testing::view_getters::{theme_chooser_view, workspace_view};
use crate::settings::ThemeSettings;
use crate::themes::theme::ThemeKind;
use crate::themes::theme_chooser::ThemeChooserAction;
use crate::themes::zap_ng_tabby;
use crate::themes::zap_ng_theme_group::ThemeGroup;
use crate::workspace::WorkspaceAction;

const SETTLE: Duration = Duration::from_secs(1);

/// Opens the theme chooser for the active theme, as Settings > Appearance does.
pub fn open_theme_chooser() -> TestStep {
    TestStep::new("Open the theme chooser")
        .with_action(|app, window_id, _| {
            let workspace = workspace_view(app, window_id);
            app.dispatch_typed_action(
                window_id,
                &[workspace.id()],
                &WorkspaceAction::ShowThemeChooserForActiveTheme,
            );
        })
        .add_named_assertion("the theme chooser is open", |app, window_id| {
            let workspace = workspace_view(app, window_id);
            workspace.read(app, |workspace, _| {
                async_assert!(
                    workspace.is_theme_chooser_open(),
                    "Theme chooser should be open"
                )
            })
        })
        .set_post_step_pause(SETTLE)
}

fn dispatch_to_chooser(name: &str, action: ThemeChooserAction) -> TestStep {
    TestStep::new(name)
        .with_action(move |app, window_id, _| {
            let chooser = theme_chooser_view(app, window_id);
            app.dispatch_typed_action(window_id, &[chooser.id()], &action);
        })
        .set_post_step_pause(SETTLE)
}

/// Switches the chooser to `group` and checks that it shows that group, with `count` themes
/// where a count is given.
pub fn show_group(group: ThemeGroup, count: Option<usize>) -> TestStep {
    dispatch_to_chooser(
        &format!("Show the {group:?} group"),
        ThemeChooserAction::SetGroup(group),
    )
    .add_named_assertion(
        format!("the chooser shows the {group:?} group"),
        move |app, window_id| {
            let chooser = theme_chooser_view(app, window_id);
            let (shown, listed) = chooser.read(app, |chooser, _| {
                (chooser.group(), chooser.themes().count())
            });
            async_assert!(
                shown == group && count.is_none_or(|count| listed == count),
                "Expected {count:?} themes of {group:?}, the chooser shows {listed} of {shown:?}"
            )
        },
    )
}

/// Clicks the Tabby scheme `name` in the chooser, and checks that it is the stored theme and
/// that the window draws with its colors, light or dark as the scheme is.
pub fn choose_tabby_scheme(name: &'static str, light: bool) -> TestStep {
    let kind = ThemeKind::Tabby(name.to_owned());
    dispatch_to_chooser(
        &format!("Choose the Tabby scheme {name}"),
        ThemeChooserAction::Click(kind.clone()),
    )
    .add_named_assertion(
        format!("{name} is the theme, stored and drawn"),
        move |app, _| {
            let scheme = zap_ng_tabby::schemes()
                .iter()
                .find(|scheme| scheme.name == name)
                .expect("the scheme is built in");
            let (stored, background, color_scheme) = app.read(|ctx| {
                let theme = Appearance::as_ref(ctx).theme();
                (
                    ThemeSettings::as_ref(ctx).theme_kind.value().clone(),
                    theme.background().into_solid(),
                    theme.inferred_color_scheme(),
                )
            });
            let expected_scheme = if light {
                ColorScheme::DarkOnLight
            } else {
                ColorScheme::LightOnDark
            };
            async_assert!(
                stored == kind
                    && background == scheme.background
                    && color_scheme == expected_scheme,
                "Expected {kind:?} on {:?} ({expected_scheme:?}); stored {stored:?}, \
                 drawn on {background:?} ({color_scheme:?})",
                scheme.background
            )
        },
    )
}

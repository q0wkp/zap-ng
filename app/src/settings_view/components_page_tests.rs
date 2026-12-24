// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use warpui::App;

use super::*;
use crate::workspace::view::tests::{initialize_app, mock_workspace};

#[test]
fn every_platform_has_a_row_and_every_state_can_be_drawn() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let workspace = mock_workspace(&mut app);
        let page = workspace.update(&mut app, |_, ctx| {
            ctx.add_typed_action_view(ComponentsPageView::new)
        });
        page.update(&mut app, |page, ctx| {
            assert_eq!(page.rows.len(), 4);
            for state in [
                State::NotDownloaded,
                State::Downloading {
                    received: 12,
                    total: Some(48),
                },
                State::Downloaded {
                    version: "1.0.0".to_owned(),
                    size: 48,
                },
                State::Outdated,
                State::Failed(Failure::Unverified),
            ] {
                page.rows[0].update(&state, true);
                page.render(ctx);
            }
        });
    });
}

#[test]
fn the_bar_and_the_error_stay_while_they_close() {
    let mut row = Row::of(Component::SshExtension.packages().next().unwrap());
    row.update(
        &State::Downloading {
            received: 12,
            total: Some(48),
        },
        false,
    );
    assert_eq!(row.detail, Some(Detail::Progress(0.25)));
    assert!(row.detail_is_open);

    row.update(
        &State::Downloaded {
            version: "1.0.0".to_owned(),
            size: 48,
        },
        true,
    );
    assert_eq!(row.detail, Some(Detail::Progress(1.)));
    assert!(!row.detail_is_open);
}

#[test]
fn sizes_are_whole_megabytes() {
    const MEGABYTE: u64 = 1024 * 1024;
    assert_eq!(
        progress_text(12 * MEGABYTE, Some(48 * MEGABYTE + 100)),
        "12 / 48 MB"
    );
    assert_eq!(progress_text(MEGABYTE * 3 / 2, None), "2 MB");
    assert_eq!(share_of(5, None), 0.);
}

#[test]
fn the_name_of_the_section_is_read_back() {
    let section = SettingsSection::Components;
    assert_eq!(format!("{section:?}").parse(), Ok(section));
}

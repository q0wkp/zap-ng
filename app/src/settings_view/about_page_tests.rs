// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::path::PathBuf;

use channel_versions::VersionInfo;
use warpui::App;

use super::*;
use crate::workspace::view::tests::{initialize_app, mock_workspace};

#[test]
fn enter_cancels_installing_a_package_that_could_not_be_checked() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let workspace = mock_workspace(&mut app);
        let page = workspace.update(&mut app, |_, ctx| {
            ctx.add_typed_action_view(AboutPageView::new)
        });
        page.update(&mut app, |page, ctx| {
            page.warn_unverified(
                autoupdate::local::Prepared {
                    package: PathBuf::from("/tmp/zap-ng-1.AppImage"),
                    name: "zap-ng-1.AppImage".to_owned(),
                    version: VersionInfo::new("1".to_owned()),
                    unverified: Some("no signature".to_owned()),
                    update_id: "1".to_owned(),
                },
                "no signature".to_owned(),
                ctx,
            );
        });
        workspace.read(&app, |workspace, ctx| {
            assert!(workspace.shows_dangerous_dialog(ctx));
        });
    });
}

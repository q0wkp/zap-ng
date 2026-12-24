// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use warpui::App;

use super::*;
use crate::test_util::settings::initialize_settings_for_tests;

#[test]
fn the_banner_follows_its_setting_off_and_on_again() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        let state = app.add_singleton_model(ByoLlmAuthBannerSessionState::new);
        for dismissed in [true, false] {
            AISettings::handle(&app).update(&mut app, |settings, ctx| {
                settings
                    .aws_bedrock_login_banner_dismissed
                    .set_value(dismissed, ctx)
                    .unwrap();
            });
            state.read(&app, |state, _| assert_eq!(state.is_dismissed(), dismissed));
        }
    });
}

// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The add-on components in the integration tests: the releases they are downloaded from
//! ([`release_server`]), and the walk through their settings page, in which every button is
//! clicked where it is drawn and each state is seen in the store as well as on the page.

pub mod release_server;

use std::path::{Path, PathBuf};
use std::time::Duration;

use pathfinder_geometry::vector::vec2f;
use remote_server::setup::RemotePlatform;
use settings::Setting as _;
use warpui::event::Event;
use warpui::integration::TestStep;
use warpui::{App, SingletonEntity as _, async_assert};
use zap_ng_components::{Component, Package, Refusal, Unknown, Verification};

use self::release_server::{
    Answer, Client, PREVIOUS_TAG, TAG, answer_app, answer_app_about, forget_requests,
    publish_badly_signed, published_files, requests,
};
use crate::add_on_components::{
    AddOnComponents, Check, Failure, FileOnDisk, State, store_directory,
};
use crate::integration_testing::clipboard::assert_clipboard_contains_string;
use crate::integration_testing::settings::{
    assert_settings_section, click_settings_nav_page, open_settings_page,
};
use crate::integration_testing::ssh_profiles::resize_window;
use crate::settings::ThemeSettings;
use crate::settings_view::SettingsSection;
use crate::settings_view::components_page::{RowButton, button_position_id};
use crate::themes::theme::ThemeKind;

/// How long a change is given to have come to rest before its picture is taken.
const SETTLE: Duration = Duration::from_millis(600);
/// A file is hashed whenever it is looked at, which takes a debug build a while.
const STATE_WITHIN: Duration = Duration::from_secs(60);
/// Where the downloads that are looked at half way stand, in percent.
const HELD_AT: usize = 40;
/// About the smallest window a user works in, and the window a test starts with.
const SMALL_WINDOW: (f32, f32) = (900., 600.);
const LARGE_WINDOW: (f32, f32) = (1280., 800.);

/// The package for `os` and `arch`, named as a release's files name them.
pub fn package(os: &str, arch: &str) -> Package {
    Component::SshExtension
        .packages()
        .find(|package| {
            let RemotePlatform { os: its, arch: of } = &package.platform;
            its.as_str() == os && of.as_str() == arch
        })
        .expect("the SSH extension is published for it")
}

fn state_of(app: &App, package: &Package) -> State {
    app.read(|ctx| {
        AddOnComponents::as_ref(ctx)
            .entries()
            .iter()
            .find(|entry| entry.package == *package)
            .map_or(State::Unknown, |entry| entry.state.clone())
    })
}

fn file_of(app: &App, package: &Package) -> Option<FileOnDisk> {
    app.read(|ctx| {
        AddOnComponents::as_ref(ctx)
            .entries()
            .iter()
            .find(|entry| entry.package == *package)
            .and_then(|entry| entry.file.clone())
    })
}

/// Waits until the comparison of the stored `package` with its release stands at `expected`.
fn wait_for_check(package: &Package, expected: Check) -> TestStep {
    let package = package.clone();
    TestStep::new(&format!("Wait until the check is at {expected:?}"))
        .set_timeout(STATE_WITHIN)
        .add_named_assertion("the check of the stored file", move |app, _| {
            let file = file_of(app, &package);
            async_assert!(
                file.as_ref().is_some_and(|file| file.check == expected),
                "The stored file is {file:?}"
            )
        })
        .set_post_step_pause(SETTLE)
}

fn wait_for(
    name: &str,
    package: &Package,
    is_there: impl Fn(&State) -> bool + 'static,
) -> TestStep {
    let package = package.clone();
    TestStep::new(&format!("Wait until {name}"))
        .set_timeout(STATE_WITHIN)
        .add_named_assertion(name.to_owned(), move |app, _| {
            let state = state_of(app, &package);
            async_assert!(is_there(&state), "The state is {state:?}")
        })
        .set_post_step_pause(SETTLE)
}

/// Waits until `package` is stored in the version of the app under test, and nothing else is.
pub fn wait_until_downloaded(package: &Package) -> TestStep {
    let looked_at = package.clone();
    let stored = package.clone();
    wait_for("the package is stored", package, |state| {
        *state == State::Downloaded
    })
    .add_named_assertion("it is of the app's version", move |app, _| {
        let file = file_of(app, &stored);
        async_assert!(
            file.as_ref().is_some_and(|file| file.tag == TAG),
            "The stored file is {file:?}"
        )
    })
    .add_named_assertion("the store holds that version alone", move |_, _| {
        let stored = names_in(&directory_of(&looked_at));
        async_assert!(stored == [TAG], "The store holds {stored:?}")
    })
}

fn wait_until_held(package: &Package) -> TestStep {
    wait_for("the download stands half way", package, |state| {
        matches!(state, State::Downloading { received, total: Some(total) }
            if *received * 100 > total * (HELD_AT as u64 - 5))
    })
}

fn wait_until_not_downloaded(package: &Package) -> TestStep {
    let looked_at = package.clone();
    wait_for("nothing of the package is there", package, |state| {
        *state == State::NotDownloaded
    })
    .add_named_assertion("the store holds none of it", move |_, _| {
        let left = names_in(&directory_of(&looked_at));
        let partial = names_in(&store_directory().join(".partial"));
        async_assert!(
            left.is_empty() && partial.is_empty(),
            "The store holds {left:?} and the unfinished {partial:?}"
        )
    })
}

/// Where the store keeps `package`. Asked for while the test runs: before, the home is still
/// the user's.
fn directory_of(package: &Package) -> PathBuf {
    let platform = &package.platform;
    let name = format!("{}-{}", platform.os.as_str(), platform.arch.as_str());
    store_directory().join("ssh-extension").join(name)
}

fn names_in(directory: &Path) -> Vec<String> {
    std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

fn click(what: &str, package: &Package, button: RowButton) -> TestStep {
    TestStep::new(what)
        .with_click_on_saved_position(button_position_id(package, button))
        .set_post_step_pause(SETTLE)
}

/// Has the releases answer the app this way from now on.
pub fn answer_app_with(answer: Answer) -> TestStep {
    TestStep::new(&format!("The releases answer the app with {answer:?}"))
        .with_action(move |_, _, _| answer_app(answer))
}

/// Puts `package` of the release before into the store, as an app of that version left it.
fn store_previous_version(package: &Package) -> TestStep {
    let package = package.clone();
    TestStep::new("An earlier version of the app stored its own").with_action(move |_, _, _| {
        let directory = directory_of(&package).join(PREVIOUS_TAG);
        std::fs::create_dir_all(&directory).expect("the store can be written");
        for (url, contents) in published_files(&package, PREVIOUS_TAG) {
            let name = url.rsplit('/').next().unwrap_or(&url);
            std::fs::write(directory.join(name), &*contents).expect("the store can be written");
        }
    })
}

/// Changes one byte of the stored file of `package`.
pub fn tamper_with(package: &Package) -> TestStep {
    let package = package.clone();
    TestStep::new("Somebody changes a byte of the stored file").with_action(move |_, _, _| {
        let url = package.download_url(TAG);
        let name = url.rsplit('/').next().unwrap_or(&url);
        let path = directory_of(&package).join(TAG).join(name);
        let mut contents = std::fs::read(&path).expect("the file is stored");
        contents[7] ^= 1;
        std::fs::write(&path, contents).expect("the store can be written");
    })
}

fn set_theme(theme: ThemeKind) -> TestStep {
    TestStep::new(&format!("Set the theme {theme:?}"))
        .with_action(move |app, _, _| {
            let theme = theme.clone();
            app.update(|ctx| {
                ThemeSettings::handle(ctx).update(ctx, |settings, ctx| {
                    settings
                        .theme_kind
                        .set_value(theme, ctx)
                        .expect("the theme can be set");
                });
            });
        })
        .set_post_step_pause(SETTLE)
}

/// Moves the pointer off every button, which it would show as hovered.
fn move_pointer_away() -> TestStep {
    TestStep::new("Move the pointer away")
        .with_event(Event::MouseMoved {
            position: vec2f(700., 12.),
            cmd: false,
            shift: false,
            is_synthetic: false,
        })
        .set_post_step_pause(SETTLE)
}

/// The pictures of the page as it stands: `<tag>-<name>-dark.png` and `-light.png`.
fn shots(tag: &str, name: &str) -> Vec<TestStep> {
    let picture = |theme: &str| {
        let file = format!("{tag}-{name}-{theme}.png");
        TestStep::new(&format!("Take {file}")).with_take_screenshot(file)
    };
    vec![
        move_pointer_away(),
        picture("dark"),
        set_theme(ThemeKind::Light),
        picture("light"),
        set_theme(ThemeKind::Adeberry),
    ]
}

fn show_page(section: SettingsSection) -> Vec<TestStep> {
    vec![
        click_settings_nav_page(section).set_post_step_pause(SETTLE),
        assert_settings_section(section),
    ]
}

/// The walk: nothing stored, a download cancelled, one that ends, failures and Retry, an update
/// that is cancelled, waits and is made, one that fails, and Remove. The pictures are named
/// after `tag`, the language.
pub fn components_page_steps(tag: &'static str) -> Vec<TestStep> {
    let linux = package("linux", "x86_64");
    let linux_arm = package("linux", "aarch64");
    let mac = package("macos", "aarch64");
    let mac_intel = package("macos", "x86_64");
    let shots = |name: &str| shots(tag, name);

    let mut steps = vec![open_settings_page(SettingsSection::About)];
    steps.extend(show_page(SettingsSection::Plugins));
    steps.extend(shots("00-plugins-page-to-compare"));

    steps.extend(show_page(SettingsSection::Components));
    steps.push(wait_until_not_downloaded(&linux));
    steps.push(
        TestStep::new("Nothing was downloaded unasked").add_named_assertion(
            "the releases were not asked",
            |_, _| {
                let requests = requests();
                async_assert!(requests.is_empty(), "The app asked for {requests:?}")
            },
        ),
    );
    steps.extend(shots("01-nothing-stored"));

    // A download that is cancelled leaves nothing, and one that goes on ends stored.
    steps.push(answer_app_with(Answer::HeldAt(HELD_AT)));
    steps.push(click("Click Download", &linux, RowButton::First));
    steps.push(wait_until_held(&linux));
    steps.extend(shots("02-downloading"));
    steps.push(click("Click Cancel", &linux, RowButton::First));
    steps.push(wait_until_not_downloaded(&linux));
    steps.push(click("Click Download again", &linux, RowButton::First));
    steps.push(wait_until_held(&linux));
    steps.push(answer_app_with(Answer::Files));
    steps.push(wait_until_downloaded(&linux));
    steps.extend(shots("03-downloaded"));

    // A release without the file, and a connection that breaks.
    steps.push(answer_app_with(Answer::NotFound));
    steps.push(click("Click Download", &linux_arm, RowButton::First));
    steps.push(wait_for("the file is missing", &linux_arm, |state| {
        *state == State::Failed(Failure::NotPublished)
    }));
    steps.push(answer_app_with(Answer::HangUp));
    steps.push(click("Click Download", &mac, RowButton::First));
    steps.push(wait_for("the network fails", &mac, |state| {
        matches!(state, State::Failed(Failure::Network))
    }));
    steps.extend(shots("04-failed"));
    steps.push(answer_app_with(Answer::Files));
    steps.push(click("Click Retry", &linux_arm, RowButton::First));
    steps.push(wait_until_downloaded(&linux_arm));

    // The app was updated. It downloads the new version by itself; the user cancels that.
    steps.push(store_previous_version(&mac_intel));
    steps.push(answer_app_with(Answer::HeldAt(HELD_AT)));
    steps.extend(show_page(SettingsSection::Plugins));
    steps.extend(show_page(SettingsSection::Components));
    steps.push(wait_until_held(&mac_intel));
    steps.push(click("Click Cancel", &mac_intel, RowButton::First));
    steps.push(wait_for("the update waits", &mac_intel, |state| {
        *state == State::Outdated
    }));
    steps.extend(shots("05-update-waiting"));

    // Every state at once.
    steps.push(click("Click Retry", &mac, RowButton::First));
    steps.push(wait_until_held(&mac));
    steps.extend(shots("06-update-waiting-beside-a-download"));
    steps.push(resize_window(SMALL_WINDOW.0, SMALL_WINDOW.1));
    steps.extend(shots("06-the-same-in-a-small-window"));
    steps.push(resize_window(LARGE_WINDOW.0, LARGE_WINDOW.1));
    steps.push(answer_app_with(Answer::Files));
    steps.push(wait_until_downloaded(&mac));

    // The update fails, keeps what is stored, and is made with Retry.
    steps.push(answer_app_with(Answer::HangUp));
    steps.push(click("Click Update", &mac_intel, RowButton::First));
    steps.push(
        wait_for("the update fails", &mac_intel, |state| {
            matches!(state, State::Failed(_))
        })
        .add_named_assertion("the version before is still there", {
            let looked_at = mac_intel.clone();
            move |_, _| {
                let stored = names_in(&directory_of(&looked_at));
                async_assert!(stored == [PREVIOUS_TAG], "The store holds {stored:?}")
            }
        }),
    );
    steps.extend(shots("07-update-failed"));
    steps.push(answer_app_with(Answer::Files));
    steps.push(click("Click Retry", &mac_intel, RowButton::First));
    steps.push(wait_until_downloaded(&mac_intel));
    for package in [&linux, &linux_arm, &mac, &mac_intel] {
        steps.push(wait_for_check(package, Check::Done(Verification::Verified)));
    }
    steps.extend(shots("08-all-downloaded"));
    steps.extend(verification_steps(tag));

    for package in [&linux, &linux_arm, &mac, &mac_intel] {
        steps.push(click("Click Remove", package, RowButton::Remove));
        steps.push(wait_until_not_downloaded(package));
    }
    steps.push(
        TestStep::new("The store is gone with its last package")
            .add_named_assertion("nothing is left of the store", |_, _| {
                let left = store_directory();
                async_assert!(!left.exists(), "{} is still there", left.display())
            })
            .add_named_assertion("no host was involved", |_, _| {
                let requests = requests();
                async_assert!(
                    requests.iter().all(|(client, _)| *client == Client::App),
                    "The releases were asked for {requests:?}"
                )
            }),
    );
    steps
}

/// What becomes of stored files whose releases vouch for them, say something else, or nothing,
/// from four that are verified to four that are stored.
fn verification_steps(tag: &'static str) -> Vec<TestStep> {
    let linux = package("linux", "x86_64");
    let linux_arm = package("linux", "aarch64");
    let mac = package("macos", "aarch64");
    let mac_intel = package("macos", "x86_64");
    let verified = Check::Done(Verification::Verified);
    let open_again = || {
        let mut steps = show_page(SettingsSection::Plugins);
        steps.extend(show_page(SettingsSection::Components));
        steps
    };

    let mut steps = vec![answer_app_with(Answer::Silence)];
    steps.extend(open_again());
    steps.push(wait_for_check(&linux, Check::Running));
    steps.push(wait_for_check(&mac_intel, Check::Running));
    steps.extend(shots(tag, "09-verifying"));

    // One of each kind.
    steps.push(tamper_with(&linux_arm));
    steps.push(answer_app_with(Answer::Files));
    steps.push(
        TestStep::new("The releases know nothing of the macOS files").with_action({
            let (mac, mac_intel) = (mac.clone(), mac_intel.clone());
            move |_, _, _| {
                answer_app_about(&mac, TAG, Answer::HangUp);
                answer_app_about(&mac_intel, TAG, Answer::NotFound);
                forget_requests();
            }
        }),
    );
    steps.extend(open_again());
    steps.push(wait_for_check(&linux, verified));
    steps.push(wait_for(
        "the changed file is refused",
        &linux_arm,
        |state| *state == State::Refused(Refusal::Damaged),
    ));
    for (package, unknown) in [
        (&mac, Unknown::NoAnswer),
        (&mac_intel, Unknown::NoLongerPublished),
    ] {
        let unknown = Check::Done(Verification::Unknown(unknown));
        steps.push(wait_for_check(package, unknown));
    }
    steps.push(
        TestStep::new("Nothing was downloaded in its place").add_named_assertion(
            "no package was asked for",
            |_, _| {
                let requests = requests();
                async_assert!(
                    requests.iter().all(|(_, file)| !file.ends_with(".tar.gz")),
                    "The app asked for {requests:?}"
                )
            },
        ),
    );
    steps.extend(shots(tag, "10-verified-failed-and-unknown"));
    steps.push(resize_window(SMALL_WINDOW.0, SMALL_WINDOW.1));
    steps.extend(shots(tag, "10-the-same-in-a-small-window"));
    steps.push(resize_window(LARGE_WINDOW.0, LARGE_WINDOW.1));

    // The whole hash, seen and copied.
    let hash = button_position_id(&linux, RowButton::Hash);
    steps.push(
        TestStep::new("Point at the hash")
            .with_hover_over_saved_position(hash.clone())
            .set_post_step_pause(SETTLE),
    );
    let picture = format!("{tag}-11-the-whole-hash-dark.png");
    steps.push(TestStep::new("Take the tooltip").with_take_screenshot(picture));
    steps.push(
        TestStep::new("Click the hash")
            .with_click_on_saved_position(hash)
            .add_named_assertion("the clipboard has all of it", move |app, window_id| {
                let sha256 = file_of(app, &linux).and_then(|file| file.sha256);
                assert_clipboard_contains_string(sha256.unwrap_or_default())(app, window_id)
            })
            .set_post_step_pause(SETTLE),
    );
    let picture = format!("{tag}-12-hash-copied-dark.png");
    steps.push(TestStep::new("Take the toast").with_take_screenshot(picture));

    // A new copy that can't be had leaves the refused one refused, and one that can is used.
    steps.push(answer_app_with(Answer::HangUp));
    steps.push(click("Click Download again", &linux_arm, RowButton::First));
    steps.push(wait_for("the download fails", &linux_arm, |state| {
        *state == State::Failed(Failure::Network)
    }));
    steps.push(wait_for_check(
        &linux_arm,
        Check::Done(Verification::Refused(Refusal::Damaged)),
    ));
    steps.extend(shots(tag, "13-download-again-failed"));
    steps.push(answer_app_with(Answer::Files));
    steps.push(click("Click Retry", &linux_arm, RowButton::First));
    steps.push(wait_until_downloaded(&linux_arm));
    steps.push(wait_for_check(&linux_arm, verified));

    // A release whose signature is not the releases' vouches for nothing.
    steps.push(
        TestStep::new("Somebody else signs the release").with_action({
            let mac = mac.clone();
            move |_, _, _| publish_badly_signed(&mac, TAG)
        }),
    );
    steps.extend(open_again());
    steps.push(wait_for("the signature is refused", &mac, |state| {
        *state == State::Refused(Refusal::PublishedUnsigned)
    }));
    steps.extend(shots(tag, "14-release-badly-signed"));
    steps
}

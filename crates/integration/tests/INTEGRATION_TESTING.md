# Integration tests
An integration test starts the whole app in a process of its own, with a temporary home directory, and drives it through steps: set up some state, simulate a user action (type, click), check the app's state.

Write one for a case seen from the user's side, or one that needs a shell; a single function without a pty is a unit test.

## Run the tests
One test, from the repository root:
```sh
cargo run -p integration --bin integration -- <TEST_NAME>
```

All of them, or the ones whose name contains `<FILTER>`, through the test harness, which runs each test with a clean environment:
```sh
cargo nextest run -p integration
cargo nextest run -p integration <FILTER>
```

On Linux the tests need an X or Wayland server (`DISPLAY` or `WAYLAND_DISPLAY`).

Most tests wait on the app, so run a new one in a loop before merging it:
```sh
for i in {1..100}; do
    RUST_BACKTRACE=full cargo run -p integration --bin integration -- <TEST_NAME> || break
done
```

A test removes what it put on the computer when it ends, also when its time limit ends it: its directories, its sshd, its zmx sessions. What a test that crashed or was killed left behind goes when the next one starts, or with:
```sh
cargo run -p integration --bin integration -- --remove-leftovers
```

## Environment variables

| Variable | Effect |
| --- | --- |
| `WARP_SHELL_PATH=<SHELL>` | the shell the test's sessions start, instead of the user's default shell |
| `WARPUI_USE_REAL_DISPLAY_IN_INTEGRATION_TESTS=1` | marks every test as needing a real display, as `Builder::with_real_display` does for one |
| `WARPUI_PAUSE_INTEGRATION_TEST_AT_EVERY_STEP=1` | pause 3 seconds after each step |
| `WARPUI_PAUSE_INTEGRATION_TEST_ON_FAILURE=1` | keep the app open for 1000 seconds after a failed step |
| `WARP_INTEGRATION_TEST_ARTIFACTS_DIR=<DIRECTORY>` | where screenshots (`TestStep::with_take_screenshot`) go, under `<TEST_NAME>/<TIMESTAMP>/`; the default is `warp_integration_test_artifacts` in the temporary directory |
| `WARP_INTEGRATION_TEST_VIDEO=1` | record a video of every test; a comma-separated list of test names records only those |
| `WARP_INTEGRATION_TEST_VIDEO_DIR=<DIRECTORY>` | where the videos go; the default is `warp_integration_video_captures` in the temporary directory |

The test harness passes on only `PATH`, the display variables and the variables that start with `RUST_`, `WARP_`, `WARPUI_` or `WGPU_`.

## Add a test
A test touches three files:

1. Write a function that takes no arguments and returns a `Builder`, in [src/test.rs](../src/test.rs) or in a module under `src/test/`. Its name starts with `test_`; it gets no `#[test]` attribute.
1. Register it in `register_tests()` in [src/bin/integration.rs](../src/bin/integration.rs) with `register_test!(<TEST_NAME>);`.
1. List it in the `integration_tests!` macro of [tests/integration/ui_tests.rs](integration/ui_tests.rs), or of [tests/integration/shell_integration_tests.rs](integration/shell_integration_tests.rs) when it must run against every shell or a particular one. Without this the test harness never runs it.

```rs
pub fn test_open_settings() -> Builder {
    new_builder()
        // Wait until the shell of the first tab is ready.
        .with_step(wait_until_bootstrapped_single_pane_for_tab(0))
        .with_step(
            // Every step has a name.
            new_step_with_default_assertions("Open settings tab")
                // What the user does:
                .with_keystrokes(&["cmdorctrl-,"])
                // How long the assertions may take to pass (the default is 10 seconds):
                .set_timeout(Duration::from_secs(5))
                // What must be true afterwards:
                .add_assertion(assert_tab_count(2))
                .add_assertion(move |app, window_id| {
                    let settings_views: Vec<ViewHandle<SettingsView>> = app
                        .views_of_type(window_id)
                        .expect("Settings view must exist");
                    async_assert_eq!(settings_views.len(), 1)
                }),
        )
}
```

`TestStep` is defined in [crates/warpui_core/src/integration/step.rs](../../warpui_core/src/integration/step.rs) (`with_keystrokes`, `with_input_string`, `with_click_on_saved_position`, `with_action`, ...). A test that needs a directory of its own outside its home makes it with `leftovers::make_directory`, so that it is removed with the run. The ready-made steps and assertions are in `app/src/integration_testing/`. A whole test fails after 2 minutes.

## `assert!` or `async_assert!`
An assertion is called again and again until it returns `AssertionOutcome::Success` or the step's timeout runs out.

- `assert!` and `assert_eq!` panic, so the test fails the first time they are false. The closure then ends with `AssertionOutcome::Success`:
  ```rs
  assert_eq!(view.buffer_text(ctx), "", "Input should be empty");
  AssertionOutcome::Success
  ```
- `async_assert!` and `async_assert_eq!` evaluate to an outcome, so the closure must return it. The test fails only when the condition has not become true by the timeout:
  ```rs
  async_assert_eq!(expect_bootstrapped, bootstrapped, "terminal should be bootstrapped")
  ```
- `integration_assert!` fails the step without waiting for the timeout and without a panic, so the app can still run the test's `with_on_finish` callback.

## Start from a saved database
1. Copy a `warp.sqlite` (Linux: `~/.local/state/zap-ng/`, macOS: `~/Library/Application Support/dev.q0wkp.zapng/`) to `tests/data/<NAME>.sqlite`. Remove what is personal first, such as working directories.
1. Load it in the test's setup:
   ```rs
   new_builder().with_setup(|_utils| {
       integration_testing::create_file_from_assets(
           TEST_ONLY_ASSETS,
           "<NAME>.sqlite",
           &integration_testing::persistence::database_file_path(),
       );
   })
   ```

## Key bindings in tests
A simulated key press does not reach the macOS menu items. A binding that exists only as a menu item needs a fixed binding for the tests, registered where the original one is. From `app/src/editor/view/mod.rs`:

```rust
if ChannelState::channel() == Channel::Integration {
    ctx.register_fixed_bindings([FixedBinding::new(
        "cmdorctrl-z",
        EditorAction::Undo,
        id!("EditorView") & !id!("IMEOpen"),
    )]);
}
```

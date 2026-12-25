// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::cell::RefCell;
use std::rc::Rc;

use warpui::App;

use super::*;
use crate::workspace::ToastStackEvent;

/// Lets the application run until `condition` holds, for ten seconds at most.
async fn wait_until(app: &mut App, condition: impl Fn(&PluginRuns) -> bool) {
    for _ in 0..1000 {
        if app.read(|ctx| condition(PluginRuns::as_ref(ctx))) {
            return;
        }
        Timer::after(Duration::from_millis(10)).await;
    }
    panic!("it never came to that");
}

/// The texts of the toasts shown from now on, with `None` for one that was taken away.
fn watch_toasts(app: &mut App) -> Rc<RefCell<Vec<Option<String>>>> {
    crate::i18n::init(Some("en"));
    app.add_singleton_model(|_| ToastStack);
    app.add_singleton_model(|_| PluginRuns::default());
    let toasts = Rc::new(RefCell::new(Vec::new()));
    let seen = toasts.clone();
    app.update(|ctx| {
        ctx.subscribe_to_model(&ToastStack::handle(ctx), move |_, event, _| {
            seen.borrow_mut().push(match event {
                ToastStackEvent::AddPersistentToast { toast, .. } => {
                    Some(toast.test_main_text().to_owned())
                }
                ToastStackEvent::RemoveToast { .. } => None,
                _ => panic!("no other toast is shown"),
            })
        });
    });
    toasts
}

fn does_not_respond(runs: &PluginRuns) -> bool {
    runs.of_plugin("nowhere")
        .any(|run| run.state == RunState::NotResponding)
}

#[test]
fn a_run_is_listed_until_it_ends_and_the_user_is_asked_once_it_does_not_respond() {
    App::test((), |mut app| async move {
        let toasts = watch_toasts(&mut app);

        let run = Run::with_patience(Duration::from_millis(100));
        app.update(|ctx| {
            PluginRuns::handle(ctx).update(ctx, |runs, ctx| {
                runs.add("nowhere", "hook", WindowId::new(), run.clone(), ctx);
                assert!(runs.is_running("nowhere", "hook"));
                assert!(!runs.is_running("nowhere", "other"));
            });
        });
        wait_until(&mut app, does_not_respond).await;
        assert_eq!(
            *toasts.borrow(),
            [Some(
                "nowhere is not responding\nNo activity for now. It may still be working in the \
                 background."
                    .to_owned()
            )]
        );

        app.read(|ctx| PluginRuns::as_ref(ctx).stop(1));
        assert!(run.is_stop_requested());
        run.end();
        wait_until(&mut app, |runs| !runs.is_running("nowhere", "hook")).await;
        assert_eq!(toasts.borrow().last(), Some(&None));

        // Looking goes on when another call starts after the last one ended.
        Timer::after(INTERVAL * 2).await;
        let run = app.update(|ctx| {
            PluginRuns::handle(ctx).update(ctx, |runs, ctx| {
                runs.start("nowhere", "hook", WindowId::new(), ctx)
            })
        });
        run.end();
        wait_until(&mut app, |runs| !runs.is_running("nowhere", "hook")).await;
    })
}

#[test]
fn an_ignored_run_asks_no_more_and_the_next_one_does() {
    App::test((), |mut app| async move {
        let toasts = watch_toasts(&mut app);
        let start = |app: &mut App| {
            let run = Run::with_patience(Duration::from_millis(100));
            app.update(|ctx| {
                PluginRuns::handle(ctx).update(ctx, |runs, ctx| {
                    runs.add("nowhere", "hook", WindowId::new(), run.clone(), ctx);
                });
            });
            run
        };

        let run = start(&mut app);
        wait_until(&mut app, does_not_respond).await;
        assert!(matches!(toasts.borrow_mut().pop(), Some(Some(_))));
        app.update(|ctx| {
            PluginRuns::handle(ctx).update(ctx, |runs, ctx| {
                runs.ignore(1, ctx);
                // The plugin settings still warn.
                assert!(does_not_respond(runs));
            });
        });
        assert_eq!(toasts.borrow_mut().pop(), Some(None));

        // It gave a sign of life, and is silent again.
        app.update(|ctx| {
            PluginRuns::handle(ctx).update(ctx, |runs, _| runs.runs[0].state = RunState::Running);
        });
        wait_until(&mut app, does_not_respond).await;
        assert!(!run.is_stop_requested());
        run.end();
        wait_until(&mut app, |runs| !runs.is_running("nowhere", "hook")).await;
        assert!(toasts.borrow().iter().all(Option::is_none));
        toasts.borrow_mut().clear();

        let run = start(&mut app);
        wait_until(&mut app, does_not_respond).await;
        assert!(matches!(toasts.borrow_mut().pop(), Some(Some(_))));
        run.end();
        wait_until(&mut app, |runs| !runs.is_running("nowhere", "hook")).await;
    })
}

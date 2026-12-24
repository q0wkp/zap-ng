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

#[test]
fn a_run_is_listed_until_it_ends_and_the_user_is_asked_once_it_does_not_respond() {
    App::test((), |mut app| async move {
        crate::i18n::init(Some("en"));
        app.add_singleton_model(|_| ToastStack);
        app.add_singleton_model(|_| PluginRuns::default());
        // `None` for a toast that was taken away.
        let toasts = Rc::new(RefCell::new(Vec::<Option<String>>::new()));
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

        let run = Run::with_patience(Duration::from_millis(100));
        app.update(|ctx| {
            PluginRuns::handle(ctx).update(ctx, |runs, ctx| {
                runs.add("nowhere", "hook", WindowId::new(), run.clone(), ctx);
                assert!(runs.is_running("nowhere", "hook"));
                assert!(!runs.is_running("nowhere", "other"));
            });
        });
        wait_until(&mut app, |runs| {
            runs.of_plugin("nowhere")
                .any(|run| run.state == RunState::NotResponding)
        })
        .await;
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

fn main() {
    // This test must run on the process main thread to service the macOS run loop.
    #[cfg(target_os = "macos")]
    if let Err(error) = macos::services_main_dispatch_queue() {
        eprintln!("services_main_dispatch_queue failed: {error:#}");
        std::process::exit(1);
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;

    use dispatch2::run_on_main;
    use instant::Instant;
    use warpui::r#async::Timer;
    use warpui::platform::app::{AppBuilder, AppCallbacks};

    pub(super) fn services_main_dispatch_queue() -> anyhow::Result<()> {
        objc2::MainThreadMarker::new()
            .expect("the custom test harness must run on the process main thread");
        let process_main_thread = thread::current().id();
        let dispatched_on_main = Arc::new(AtomicBool::new(false));
        let worker_returned = Arc::new(AtomicBool::new(false));

        AppBuilder::new_windowless(AppCallbacks::default(), Box::new(()), None).run({
            let dispatched_on_main = dispatched_on_main.clone();
            let worker_returned = worker_returned.clone();
            move |ctx| {
                thread::spawn({
                    let dispatched_on_main = dispatched_on_main.clone();
                    let worker_returned = worker_returned.clone();
                    move || {
                        run_on_main(|_| {
                            dispatched_on_main.store(
                                thread::current().id() == process_main_thread,
                                Ordering::SeqCst,
                            );
                        });
                        worker_returned.store(true, Ordering::SeqCst);
                    }
                });

                ctx.foreground_executor()
                    .spawn(async move {
                        let deadline = Instant::now() + Duration::from_secs(5);
                        while Instant::now() < deadline
                            && !(dispatched_on_main.load(Ordering::SeqCst)
                                && worker_returned.load(Ordering::SeqCst))
                        {
                            Timer::after(Duration::from_millis(10)).await;
                        }

                        if dispatched_on_main.load(Ordering::SeqCst)
                            && worker_returned.load(Ordering::SeqCst)
                        {
                            std::process::exit(0);
                        }
                        eprintln!(
                            "headless Warp did not service the GCD main queue before timeout"
                        );
                        std::process::exit(1);
                    })
                    .detach();
            }
        })
    }
}

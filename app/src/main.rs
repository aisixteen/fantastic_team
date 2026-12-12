use std::path::PathBuf;
use std::time::Duration;

use fantastic_team_app::{launch, start_args, take_dir, target_from_args, Launched, Target};

/// How long the headless binary gets to answer 200 before we give up.
const READY_TIMEOUT: Duration = Duration::from_secs(30);

fn fail(msg: &str) -> ! {
    eprintln!("fantastic-team-app: {msg}");
    std::process::exit(1);
}

/// The command line: `--dir` plus the target flags; a bad one exits with 2.
fn parse_args() -> (Option<PathBuf>, Target) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (dir, args) = match take_dir(&args) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("fantastic-team-app: {e}");
            std::process::exit(2);
        }
    };
    let target = match target_from_args(&args) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("fantastic-team-app: {e}");
            std::process::exit(2);
        }
    };
    if let Target::Start { binary, port } = &target {
        println!(
            "fantastic-team-app: start {binary} {}",
            start_args(*port).join(" ")
        );
    }
    (dir, target)
}

/// Bring the target up: the headless binary, a tunnel, or an attach.
async fn bring_up(dir: Option<PathBuf>, target: &Target) -> Result<Launched, String> {
    launch(target, dir.as_deref(), READY_TIMEOUT).await
}

/// The headless child ended: that is a failure.
fn ended(status: std::io::Result<std::process::ExitStatus>) -> ! {
    fail(&format!("headless exited: {status:?}"));
}

#[cfg(not(feature = "tauri"))]
#[tokio::main]
async fn main() {
    let (dir, target) = parse_args();
    serve_and_wait(dir, target).await;
}

/// Without the window: print the URL and wait for Ctrl-C.
#[cfg(not(feature = "tauri"))]
async fn serve_and_wait(dir: Option<PathBuf>, target: Target) {
    let mut launched = match bring_up(dir, &target).await {
        Ok(l) => l,
        Err(e) => fail(&e),
    };
    println!("fantastic-team-app: web UI at {}", launched.url);
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        status = launched.exited() => {
            let _ = launched.stop().await;
            ended(status);
        }
    }
    if let Err(e) = launched.stop().await {
        fail(&e);
    }
}

/// With the window: the runtime is shared with Tauri, the window runs on the
/// main thread, and closing it stops the child. A child that exits first ends
/// the app with code 1.
#[cfg(feature = "tauri")]
fn main() {
    use fantastic_team_app::window::{display_error, run_window, termination, window_spec};

    let (dir, target) = parse_args();
    let var = |k| std::env::var(k).ok();
    if let Some(e) = display_error(var("DISPLAY").as_deref(), var("WAYLAND_DISPLAY").as_deref()) {
        fail(&e);
    }
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => fail(&format!("the runtime: {e}")),
    };
    tauri::async_runtime::set(rt.handle().clone());
    // Installed before the URL line, so a signal after that line is handled; the window's
    // startup can take seconds, so a signal stops the child and exits without waiting for it.
    let terminated = match rt.block_on(async { termination() }) {
        Ok(t) => t,
        Err(e) => fail(&e),
    };
    let mut launched = match rt.block_on(bring_up(dir, &target)) {
        Ok(l) => l,
        Err(e) => fail(&e),
    };
    println!("fantastic-team-app: web UI at {}", launched.url);
    let spec = match window_spec(&launched.url) {
        Ok(s) => s,
        Err(e) => {
            let _ = rt.block_on(launched.stop());
            fail(&e);
        }
    };
    let stop = std::sync::Arc::new(tokio::sync::Notify::new());
    let signalled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watcher = rt.spawn({
        let (stop, signalled) = (stop.clone(), signalled.clone());
        async move {
            tokio::select! {
                _ = stop.notified() => {
                    let stopped = launched.stop().await;
                    if signalled.load(std::sync::atomic::Ordering::SeqCst) {
                        match stopped {
                            Ok(()) => std::process::exit(0),
                            Err(e) => fail(&e),
                        }
                    }
                    stopped
                }
                status = launched.exited() => {
                    let _ = launched.stop().await;
                    ended(status);
                }
            }
        }
    });
    rt.spawn({
        let stop = stop.clone();
        async move {
            terminated.await;
            signalled.store(true, std::sync::atomic::Ordering::SeqCst);
            stop.notify_one();
        }
    });
    let handle = rt.handle().clone();
    let run = run_window(spec, move || {
        stop.notify_one();
        match handle.block_on(watcher) {
            Ok(Ok(())) => {}
            Ok(Err(e)) => fail(&e),
            Err(e) => fail(&format!("stop: {e}")),
        }
    });
    if let Err(e) = run {
        fail(&e);
    }
}

use std::path::PathBuf;

use fantastic_team_app::{parse, serve, stop, Served};

fn fail(msg: &str) -> ! {
    eprintln!("fantastic-team-app: {msg}");
    std::process::exit(1);
}

/// The command line: `--port` and `--dir`; a bad one exits with 2. A folder whose team already
/// runs ends it here with 0: that team's page is the answer, and nothing starts (#548).
fn parse_args() -> (PathBuf, Option<u16>) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = match parse(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("fantastic-team-app: {e}");
            std::process::exit(2);
        }
    };
    let dir = match opts.dir.map(Ok).unwrap_or_else(std::env::current_dir) {
        Ok(d) => d,
        Err(e) => fail(&format!("the current directory: {e}")),
    };
    if let Some(said) = fantastic_team::webui::running(&dir.join(".fantastic")) {
        println!("{said}");
        std::process::exit(0);
    }
    (dir, opts.port)
}

/// Stop the kernel: a stop that overruns is a failure.
async fn stop_or_fail(served: Served) {
    if let Err(e) = stop(served).await {
        fail(&e);
    }
}

#[cfg(not(feature = "tauri"))]
#[tokio::main]
async fn main() {
    let (dir, port) = parse_args();
    let served = match serve(&dir, port).await {
        Ok(s) => s,
        Err(e) => fail(&e),
    };
    println!("fantastic-team-app: web UI at {}", served.url);
    let _ = tokio::signal::ctrl_c().await;
    stop_or_fail(served).await;
}

/// With the window: the runtime is shared with Tauri, the window runs on the main thread, and
/// closing it (or a signal) stops the kernel in this process.
#[cfg(feature = "tauri")]
fn main() {
    use fantastic_team_app::window::{display_error, run_window, termination, window_spec};

    let (dir, port) = parse_args();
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
    // Installed before the URL line, so a signal after that line is handled.
    let terminated = match rt.block_on(async { termination() }) {
        Ok(t) => t,
        Err(e) => fail(&e),
    };
    let served = match rt.block_on(serve(&dir, port)) {
        Ok(s) => s,
        Err(e) => fail(&e),
    };
    println!("fantastic-team-app: web UI at {}", served.url);
    let spec = match window_spec(&served.url) {
        Ok(s) => s,
        Err(e) => {
            let _ = rt.block_on(stop(served));
            fail(&e);
        }
    };
    // The kernel is stopped once: by a signal (then the process exits 0), or when the window's
    // run ends.
    let held = std::sync::Arc::new(std::sync::Mutex::new(Some(served)));
    rt.spawn({
        let held = held.clone();
        async move {
            terminated.await;
            let served = held.lock().ok().and_then(|mut h| h.take());
            if let Some(s) = served {
                stop_or_fail(s).await;
            }
            std::process::exit(0);
        }
    });
    let handle = rt.handle().clone();
    let run = run_window(spec, move || {
        let served = held.lock().ok().and_then(|mut h| h.take());
        if let Some(s) = served {
            if let Err(e) = handle.block_on(stop(s)) {
                fail(&e);
            }
        }
    });
    if let Err(e) = run {
        fail(&e);
    }
}

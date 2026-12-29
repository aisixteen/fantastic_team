//! App shell for the team (#37, #377): the team's kernel runs IN THIS PROCESS, linked from the
//! fantastic crates (`fantastic_tui`'s embedder API), and the window shows its page. There is no
//! headless subprocess, no attach and no tunnel. Kernels are flat peers: one per process. The
//! same seed, boot and stop as base's desktop app (`src/app/src/kernel.rs`), with the team's
//! blueprint and bundles.
//!
//! ```text
//!   serve(dir, port) --seed_at . boot_kernel(register_team)--> the page URL
//!   stop(served)     --stop_kernel (bounded)
//! ```

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fantastic_tui::fantastic_kernel::Kernel;

pub mod command;
pub mod window;

/// The loopback port the packaged window names (`app/tauri.conf.json`), served on when it is
/// free; the window is sent to the port served.
pub const DEFAULT_PORT: u16 = 8765;

/// The address the kernel's web host binds: this machine's loopback only.
pub const LOOPBACK: &str = "127.0.0.1";

/// The longest the kernel's orderly stop may take at a quit; past it, the process exit
/// releases the lock.
pub const STOP_GRACE: Duration = fantastic_tui::fantastic_kernel::kernel::STOP_BUDGET;

/// How long a quit waits for running calls before the stop hurries: a person is waiting.
pub const QUIT_QUIET: Duration = fantastic_tui::fantastic_kernel::kernel::INTERACTIVE_QUIET;

/// What the command line asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opts {
    /// `--dir <path>`: the team folder; none is the current directory.
    pub dir: Option<PathBuf>,
    /// `--port <n>`; none is [`DEFAULT_PORT`], or a free one when that is taken.
    pub port: Option<u16>,
}

/// Parse `--port <n>` and `--dir <path>`. Anything else is refused.
pub fn parse(args: &[String]) -> Result<Opts, String> {
    let mut dir = None;
    let mut port = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{arg} needs a value"))
        };
        match arg.as_str() {
            "--port" => {
                let v = value()?;
                port = Some(fantastic_tui::port_of(&v, "--port")?);
            }
            "--dir" => dir = Some(PathBuf::from(value()?)),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(Opts { dir, port })
}

/// The page of canvas `canvas` on the canvas page `page`, on `port`: plain http on loopback.
pub fn page_url(port: u16, page: &str, canvas: &str) -> String {
    fantastic_team::webui::page_url(LOOPBACK, port, page, canvas)
}

/// The main canvas's page on `port` (base#920, as base's desktop app finds it): the canvas found
/// by its bundle (a `main` one first) on the canvas page a web host holds, found by its bundle
/// too. No root field and no id names either.
fn main_page(kernel: &Kernel, port: u16) -> Result<String, String> {
    use fantastic_tui::find;
    let canvas = find::canvas(kernel)?;
    let page = find::by_bundle(kernel, find::WEB)
        .iter()
        .find_map(|w| find::under(kernel, w, find::PAGE).into_iter().next())
        .ok_or_else(|| format!("no web host holds a canvas page (`{}`)", find::PAGE))?;
    Ok(page_url(port, &page, &canvas))
}

/// Plain http on loopback, with no user info or fragment: the one URL shape the window may open
/// (the query names the page's canvas). An error never repeats the URL.
pub fn validate_loopback(url: &str) -> Result<(), String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| "window URL must start with http://".to_string())?;
    let auth = rest.split('/').next().unwrap_or("");
    if url.contains('#') {
        return Err("window URL must have no fragment".into());
    }
    if auth.contains('@') {
        return Err("window URL must have no user info".into());
    }
    let host = if let Some(r) = auth.strip_prefix('[') {
        r.split(']').next().unwrap_or("")
    } else {
        auth.split(':').next().unwrap_or("")
    };
    if matches!(host, "127.0.0.1" | "localhost" | "::1") {
        Ok(())
    } else {
        Err(format!(
            "window URL host must be 127.0.0.1 or localhost, got {host}"
        ))
    }
}

/// The team folder's kernel, running in this process.
pub struct Served {
    /// The page the window opens.
    pub url: String,
    kernel: Arc<Kernel>,
}

/// The port to serve on when none is asked for: [`DEFAULT_PORT`] when a listener binds it, else
/// one the OS gives (as base's desktop app picks, `src/app/src/ports.rs`). The probe's listener
/// closes on return, so the web host binds the port next.
fn pick() -> Result<u16, String> {
    TcpListener::bind((LOOPBACK, DEFAULT_PORT))
        .or_else(|_| TcpListener::bind((LOOPBACK, 0)))
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| format!("no free port on {LOOPBACK}: {e}"))
}

/// Seed `dir` when it is fresh (the team's blueprint), boot its kernel in this process with
/// the team's bundles, and serve its web host on `port` (none: the one [`pick`] gives). A folder another kernel holds is
/// refused with the lock error, and a port another program holds with the web host's own words
/// (base#1443: what answers there is that program); every refusal names the folder.
pub async fn serve(dir: &Path, port: Option<u16>) -> Result<Served, String> {
    let named = |e: String| format!("{}: {e}", dir.display());
    let state = dir.join(".fantastic");
    fantastic_team::hydrate::seed_at(&state, dir).map_err(named)?;
    let port = port.map_or_else(pick, Ok).map_err(named)?;
    // THE KERNEL UP, THEN THE WEB SERVED: the boot waits for neither; each is a message, and
    // the window has nothing to show before both (as base's app)
    let (up_tx, up_rx) = tokio::sync::oneshot::channel();
    let started = fantastic_tui::done(move |r: Result<Arc<Kernel>, String>| async move {
        let _ = up_tx.send(r);
    });
    let (tx, rx) = tokio::sync::oneshot::channel();
    let served = fantastic_tui::done(move |r: Result<(), String>| async move {
        let _ = tx.send(r);
    });
    let extras: &[fantastic_tui::Extra] = &[fantastic_team::register_team];
    fantastic_tui::boot_kernel(
        &state,
        dir,
        extras,
        Some(port),
        Some(LOOPBACK.into()),
        started,
        served,
    )
    .await;
    let kernel = up_rx
        .await
        .map_err(|_| "the boot never said it started".to_string())
        .and_then(|r| r)
        .map_err(named)?;
    let url = match rx
        .await
        .map_err(|_| "the web never said it served".to_string())
        .and_then(|r| r)
        .and_then(|()| main_page(&kernel, port))
    {
        Ok(url) => url,
        Err(e) => {
            fantastic_tui::stop_kernel(&kernel, QUIT_QUIET).await;
            return Err(named(e));
        }
    };
    Ok(Served { url, kernel })
}

/// Stop `served`'s kernel in the kernel's order, bounded by [`STOP_GRACE`], running calls
/// given [`QUIT_QUIET`].
pub async fn stop(served: Served) -> Result<(), String> {
    tokio::time::timeout(
        STOP_GRACE,
        fantastic_tui::stop_kernel(&served.kernel, QUIT_QUIET),
    )
    .await
    .map_err(|_| format!("the kernel did not stop within {} s", STOP_GRACE.as_secs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn no_flags_names_no_port_in_the_current_dir() {
        assert_eq!(
            parse(&[]).unwrap(),
            Opts {
                dir: None,
                port: None
            }
        );
    }

    #[test]
    fn port_and_dir_come_in_any_order() {
        let want = Opts {
            dir: Some("/t".into()),
            port: Some(9123),
        };
        assert_eq!(
            parse(&args(&["--port", "9123", "--dir", "/t"])).unwrap(),
            want
        );
        assert_eq!(
            parse(&args(&["--dir", "/t", "--port", "9123"])).unwrap(),
            want
        );
    }

    #[test]
    fn a_bad_flag_or_value_is_refused() {
        for (line, want) in [
            (&["--port"][..], "--port needs a value"),
            (&["--dir"][..], "--dir needs a value"),
            (&["--port", "0"][..], "--port must be 1..65535"),
            (&["--port", "70000"][..], "--port must be 1..65535"),
            (&["--port", "x"][..], "--port must be 1..65535"),
            (&["--bogus"][..], "unknown argument: --bogus"),
        ] {
            let e = parse(&args(line)).unwrap_err();
            assert!(e.contains(want), "{line:?}: {e}");
        }
    }

    #[test]
    fn the_page_is_the_teams_page_on_loopback() {
        assert_eq!(
            page_url(9123, "pg", "c"),
            "http://127.0.0.1:9123/pg/file/index.html?canvas=c"
        );
        assert!(validate_loopback(&page_url(DEFAULT_PORT, "pg", "c")).is_ok());
    }

    #[test]
    fn the_window_opens_loopback_http_only() {
        for ok in [
            "http://127.0.0.1:1/x",
            "http://localhost:9/",
            "http://[::1]:8080/p",
            "http://127.0.0.1:1/p?canvas=c",
        ] {
            assert!(validate_loopback(ok).is_ok(), "{ok}");
        }
        for bad in [
            "https://127.0.0.1/",
            "http://example.com/",
            "http://u:p@127.0.0.1:1/",
            "http://127.0.0.1:1/#f",
        ] {
            let e = validate_loopback(bad).unwrap_err();
            assert!(!e.contains("u:p"), "never repeats user info: {e}");
        }
    }

    #[test]
    fn an_address_that_only_looks_like_loopback_is_refused() {
        for bad in [
            "http://127.0.0.1.example.com/",
            "http://localhost.example.com/",
            "http://127.0.0.1@example.com/",
            "http://[::2]:8080/p",
            "http:///p",
            "127.0.0.1:1/p",
            "",
        ] {
            assert!(validate_loopback(bad).is_err(), "{bad}");
        }
    }
}

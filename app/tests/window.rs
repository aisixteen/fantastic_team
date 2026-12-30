//! THE WINDOW, opened for real (#37): the app's own `serve` and `run_window_with` on a fresh
//! folder, in this process, on this machine's display. The window shows the team page (read from
//! the page itself), a click on the lead's row shows its chat, closing the window stops the
//! kernel, and the stop frees the folder's lock and the port. Run by hand where there is a
//! display: `cargo test -p fantastic-team-app --features tauri --test window`. Without a display
//! on Linux it says so and passes.

use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fantastic_team_app::window::{display_error, run_window_with, window_spec};
use fantastic_team_app::{serve, stop, Served};
use tauri::Manager;

/// The whole run's guard.
const LIMIT: Duration = Duration::from_secs(120);

/// What the page says of itself, written where the window's URL shows it (the fragment): the
/// agents the list draws, how many chat fields the canvas holds, and the page's title. While no
/// chat field is drawn it clicks the lead's row, as a person does (a click on an agent shows it
/// on the right; which cell a fresh page opens on is the page's own choice).
const READ: &str = r##"(() => {
  const deep = (sel, root, out) => {
    const r = root.shadowRoot || root;
    r.querySelectorAll(sel).forEach((e) => out.push(e));
    r.querySelectorAll("*").forEach((e) => { if (e.shadowRoot) deep(sel, e, out); });
    return out;
  };
  const rows = deep('[data-part^="agent-row"]', document, []);
  const fields = deep('[data-part="text"]', document, []).length;
  const lead = rows.find((e) => e.dataset.agent === "lead");
  if (fields === 0 && lead && lead.getAttribute("aria-selected") !== "true") {
    lead.querySelector('[data-part="row-main"]').click();
  }
  const state = "rows=" + rows.map((e) => e.dataset.agent).join(",") + ";fields=" + fields + ";title=" + document.title;
  history.replaceState(null, "", "#" + encodeURIComponent(state));
})()"##;

fn fail(why: &str) -> ! {
    eprintln!("window: FAILED: {why}");
    std::process::exit(1);
}

fn ok(what: &str) {
    println!("window: ok: {what}");
}

/// The page's own words (see [`READ`]), read until the agents list has drawn the lead and the
/// canvas its chat field, or `end`: whether both showed, and the last words read.
fn page_state(w: &tauri::WebviewWindow, end: Instant) -> (bool, String) {
    let mut last = String::new();
    while Instant::now() < end {
        let _ = w.eval(READ);
        std::thread::sleep(Duration::from_millis(300));
        let state = w.url().ok().and_then(|u| u.fragment().map(str::to_string));
        // the three marks the state's own text is written with, read back
        if let Some(s) = state {
            last = s
                .replace("%3D", "=")
                .replace("%2C", ",")
                .replace("%3B", ";");
        }
        if last.starts_with("rows=lead,") && last.contains(";fields=1;") {
            return (true, last);
        }
    }
    (false, last)
}

/// With several screens connected the window goes to the smallest one: a person works on the other.
fn on_the_smallest_screen(app: &tauri::AppHandle) {
    let Some(w) = app.get_webview_window("main") else {
        return;
    };
    let screens = w.available_monitors().unwrap_or_default();
    let area = |m: &tauri::Monitor| u64::from(m.size().width) * u64::from(m.size().height);
    if let Some(m) = screens.iter().min_by_key(|m| area(m)) {
        if screens.len() > 1 && w.set_position(*m.position()).is_ok() {
            ok(&format!(
                "the window is on the smallest screen, of {}",
                screens.len()
            ));
        }
    }
}

/// Read the page in the window, then close the window as its close button does.
fn drive(app: &tauri::AppHandle, page: &str) {
    let end = Instant::now() + LIMIT / 2;
    let Some(w) = app.get_webview_window("main") else {
        fail("no `main` window");
    };
    let (shown, state) = page_state(&w, end);
    let at = w.url().map(|u| u.to_string()).unwrap_or_default();
    if !shown {
        fail(&format!(
            "the window never showed the team page with the lead's chat (on {at}): {state}"
        ));
    }
    if !at.starts_with(page) {
        fail(&format!("the window is on {at}, not on {page}"));
    }
    ok(&format!(
        "the window shows the team page and the lead's chat: {state}"
    ));
    if let Err(e) = w.close() {
        fail(&format!("close: {e}"));
    }
}

fn main() {
    let var = |k| std::env::var(k).ok();
    if let Some(e) = display_error(var("DISPLAY").as_deref(), var("WAYLAND_DISPLAY").as_deref()) {
        println!("window: skipped: {e}");
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(LIMIT);
        fail("not done in time");
    });
    let dir = tempfile::tempdir().expect("a folder");
    let folder = dir.path().to_path_buf();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    tauri::async_runtime::set(rt.handle().clone());
    let served: Served = rt
        .block_on(serve(&folder, None))
        .unwrap_or_else(|e| fail(&e));
    let page = served.url.clone();
    let port: u16 = page
        .trim_start_matches("http://127.0.0.1:")
        .split('/')
        .next()
        .and_then(|p| p.parse().ok())
        .unwrap_or_else(|| fail(&format!("no port in {page}")));
    let lock = folder.join(".fantastic").join("lock.yaml");
    if !lock.exists() || TcpStream::connect(("127.0.0.1", port)).is_err() {
        fail("the served folder holds no lock, or its port does not answer");
    }
    let spec = window_spec(&page).unwrap_or_else(|e| fail(&e));
    let held = Arc::new(Mutex::new(Some(served)));
    let handle = rt.handle().clone();
    let run = run_window_with(
        spec,
        {
            let page = page.clone();
            move |app| {
                on_the_smallest_screen(&app);
                std::thread::spawn(move || drive(&app, &page));
            }
        },
        move || {
            // the window is closed: the stop the app's `main` runs
            let served = held.lock().ok().and_then(|mut h| h.take());
            let Some(served) = served else {
                fail("the kernel was stopped twice")
            };
            if let Err(e) = handle.block_on(stop(served)) {
                fail(&e);
            }
            ok("closing the window ended the window's run, and the kernel stopped");
            if lock.exists() {
                fail("the folder's lock is still held");
            }
            ok("the folder's lock is released");
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                fail("the port still answers");
            }
            ok("the port refuses connections");
            // the window's run ends the process: the folder goes now
            let _ = dir.close();
            println!("window: PASS");
        },
    );
    if let Err(e) = run {
        fail(&e);
    }
}

//! app/window_per_platform (#37): the packaged window opens on the web UI (the kernel runs in the app's
//! own process), and closing it ends the app and closes the port; so does a SIGTERM
//! (#212). Scripted on Linux (a display and xdotool) and on macOS (the system's own `osascript`); a
//! Skip without the window build or those.

use fantastic_e2e::browser::host_proc::Proc as HostProc;
use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;
use std::process::Stdio;
use std::time::Duration;

fantastic_team_e2e::probe!("window_per_platform", body);

const MACOS: bool = cfg!(target_os = "macos");

/// What this host lacks for the window leg.
fn missing() -> Vec<String> {
    let mut out = Vec::new();
    if fantastic_team_e2e::tauri_app().is_none() {
        out.push("no tauri build (E2E_APP_TAURI_BIN)".to_string());
    }
    let tool = if MACOS { "osascript" } else { "xdotool" };
    if !MACOS && !cfg!(target_os = "linux") {
        out.push("not Linux or macOS".to_string());
    } else if !MACOS && !fantastic_team_e2e::display_env().iter().any(|(k, _)| k == "DISPLAY") {
        out.push("no DISPLAY (Xvfb)".to_string());
    }
    if fantastic_e2e::oslayer::which(tool).is_none() {
        out.push(format!("no {tool}"));
    }
    out
}

/// macOS: `osascript` runs `body` (JavaScript, `pid` the app's) and its one line of output.
fn mac_script(pid: &str, body: &str) -> String {
    let src = format!("function run() {{ const pid = {pid}; {body} }}");
    let out = std::process::Command::new("osascript").args(["-l", "JavaScript", "-e", &src]).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

/// The app's window: on Linux the id of its window titled `Fantastic Team` (xdotool), on macOS the
/// size of its window on screen (the window server's list; a title is not readable there without
/// the screen recording right, so the window is the app's own by its pid). Empty while there is none.
fn window_of(pid: &str) -> String {
    if MACOS {
        return mac_script(pid, "ObjC.import('CoreGraphics'); const all = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, 0))); const w = all.find((w) => w.kCGWindowOwnerPID === pid && w.kCGWindowLayer === 0 && w.kCGWindowBounds.Width >= 400); return w ? w.kCGWindowBounds.Width + 'x' + w.kCGWindowBounds.Height : '';");
    }
    let out = std::process::Command::new("xdotool").args(["search", "--all", "--onlyvisible", "--pid", pid, "--name", "Fantastic Team"]).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next().unwrap_or("").to_string()).unwrap_or_default()
}

/// Ask window `wid` to close, as its close button does: the `WM_DELETE_WINDOW` message, sent by the
/// system's own libX11 (the xdotool Ubuntu ships has no `windowquit`). Whether it was sent.
#[cfg(target_os = "linux")]
fn ask_close(wid: &str) -> bool {
    use std::ffi::{c_char, c_int, c_long, c_ulong, c_void};
    type Open = unsafe extern "C" fn(*const c_char) -> *mut c_void;
    type Atom = unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> c_ulong;
    type Send = unsafe extern "C" fn(*mut c_void, c_ulong, c_int, c_long, *mut c_long) -> c_int;
    type Close = unsafe extern "C" fn(*mut c_void) -> c_int;
    const CLIENT_MESSAGE: c_long = 33;
    let Ok(window) = wid.parse::<c_long>() else { return false };
    // SAFETY: each symbol is libX11's own with the signature its header gives, called on the
    // display just opened; the event is the 24 longs of an XEvent, laid out as XClientMessageEvent.
    unsafe {
        let lib = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_NOW);
        if lib.is_null() {
            return false;
        }
        let sym = [c"XOpenDisplay", c"XInternAtom", c"XSendEvent", c"XCloseDisplay"].map(|n| libc::dlsym(lib, n.as_ptr()));
        if sym.iter().any(|s| s.is_null()) {
            return false;
        }
        let open: Open = std::mem::transmute(sym[0]);
        let atom: Atom = std::mem::transmute(sym[1]);
        let send: Send = std::mem::transmute(sym[2]);
        let close: Close = std::mem::transmute(sym[3]);
        let display = open(std::ptr::null());
        if display.is_null() {
            return false;
        }
        let mut event = [0 as c_long; 24];
        event[0] = CLIENT_MESSAGE;
        event[4] = window;
        event[5] = atom(display, c"WM_PROTOCOLS".as_ptr(), 0) as c_long;
        event[6] = 32;
        event[7] = atom(display, c"WM_DELETE_WINDOW".as_ptr(), 0) as c_long;
        let sent = send(display, window as c_ulong, 0, 0, event.as_mut_ptr());
        close(display);
        sent != 0
    }
}

#[cfg(not(target_os = "linux"))]
fn ask_close(_wid: &str) -> bool {
    false
}

/// Close the window as its owner does: on Linux the window's own close ([`ask_close`]), on macOS the app's
/// Quit (a click on another program's window needs a right this test never asks for).
fn close_window(pid: &str, wid: &str) {
    if MACOS {
        mac_script(pid, "ObjC.import('AppKit'); const app = $.NSRunningApplication.runningApplicationWithProcessIdentifier(pid); return app.isNil() ? '' : String(app.terminate);");
    } else {
        ask_close(wid);
    }
}

/// No event: a short try until `f` holds, `timeout` a guard.
async fn until(timeout: f64, mut f: impl FnMut() -> bool) -> bool {
    let end = fantastic_team_e2e::now() + timeout;
    while fantastic_team_e2e::now() < end {
        if f() {
            return true;
        }
        fantastic_team_e2e::sleep(0.3).await;
    }
    false
}

/// The app in `folder` on `port`, its output in `log`.
fn open_app(t: &TeamCtx, app: &std::path::Path, folder: &std::path::Path, port: u16, log: &std::path::Path) -> Result<HostProc> {
    let f = std::fs::File::create(log)?;
    let mut cmd = tokio::process::Command::new(app);
    cmd.args(["--port", &port.to_string(), "--dir", &folder.display().to_string()])
        .env_clear()
        .env("PATH", fantastic_team_e2e::path_var())
        // the web view keeps its own files under the home it is given: the run folder's
        .env("HOME", t.run_dir.join("home"))
        .envs(fantastic_team_e2e::display_env())
        .current_dir(&t.run_dir)
        .stdin(Stdio::null())
        .stdout(f.try_clone()?)
        .stderr(f);
    HostProc::spawn(&mut cmd)
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let gone = missing();
    if !gone.is_empty() {
        return Err(format!("SKIP: no display, window tool or tauri build here: {}", gone.join(", ")).into());
    }
    let Some(tauri) = fantastic_team_e2e::tauri_app() else { return Ok(()) };
    let folder = t.run_dir.join("team");
    std::fs::create_dir_all(&folder)?;
    // the port: a team start's in this folder (on a port taken meanwhile it starts again on
    // another, #325), its run stopped before the app takes the port
    let keys = t.fake_keys()?;
    let mut seed = Team::new(&t.binary, &folder, &[("E2E_MODEL_KEY".into(), keys.model_key.clone())]);
    let picked = fantastic_e2e::host::free_port()?;
    seed.start(&cli::webui_args(picked)).await?;
    let port = seed.port.unwrap_or(picked);
    seed.stop().await;
    std::fs::create_dir_all(t.run_dir.join("home"))?;
    let log = t.run_dir.join("window.log");
    let mut w = open_app(t, &tauri, &folder, port, &log)?;
    let read = || fantastic_e2e::oslayer::read_lossy(&log);
    let printed = until(90.0, || read().contains("web UI at")).await;
    v.check("the app prints the web UI URL", printed, tail(&read(), 400));
    let url = read().lines().find_map(|l| l.split_once("web UI at").map(|(_, u)| u.trim().to_string())).unwrap_or_default();
    let path = url.splitn(4, '/').nth(3).map(|p| format!("/{p}")).unwrap_or_default();
    let answers = fantastic_e2e::http::request(port, "GET", &path, &[], b"", Duration::from_secs(5)).await.is_ok_and(|r| r.status == 200);
    v.check("the web UI answers", answers, url.clone());
    let mut wid = String::new();
    let pid = w.pid().to_string();
    until(30.0, || {
        wid = window_of(&pid);
        !wid.is_empty()
    })
    .await;
    let what = if MACOS { "a window of the app is on screen" } else { "a window titled `Fantastic Team` is open" };
    v.check(what, !wid.is_empty(), wid.clone());
    if !wid.is_empty() {
        close_window(&pid, &wid);
    }
    let what = if MACOS { "quitting the app ends it" } else { "closing the window ends the app" };
    v.check(what, w.wait(30.0).await.is_some(), tail(&read(), 400));
    let lock = folder.join(".fantastic").join("lock.yaml");
    v.check("the folder's lock is released", !lock.exists(), lock.display().to_string());
    let refused = until(10.0, || std::net::TcpStream::connect(("127.0.0.1", port)).is_err()).await;
    v.check("the port refuses connections", refused, "");
    w.stop().await;

    // #212: a SIGTERM (a logout, a service manager) stops the team as closing the window does
    let log = t.run_dir.join("window-sigterm.log");
    let mut w = open_app(t, &tauri, &folder, port, &log)?;
    let read = || fantastic_e2e::oslayer::read_lossy(&log);
    let up = until(90.0, || read().contains("web UI at")).await;
    v.check("started again in the folder, the app prints the web UI URL", up, tail(&read(), 400));
    w.term();
    let code = w.wait(30.0).await;
    v.check("a SIGTERM ends the app with exit code 0", code == Some(0), format!("exit {code:?} · {}", tail(&read(), 400)));
    v.check("after the SIGTERM the folder's lock is released", !lock.exists(), lock.display().to_string());
    let refused = until(10.0, || std::net::TcpStream::connect(("127.0.0.1", port)).is_err()).await;
    v.check("after the SIGTERM the port refuses connections", refused, "");
    w.stop().await;
    Ok(())
}

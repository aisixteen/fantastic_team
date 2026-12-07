//! app/window_per_platform (#37): the packaged window opens on the web UI, and closing it stops
//! the headless child. The scripted Linux leg; a Skip without the window build, a display or
//! xdotool.

use fantastic_e2e::browser::host_proc::Proc as HostProc;
use fantastic_team_e2e::prelude::*;
use std::process::Stdio;
use std::time::Duration;

fantastic_team_e2e::probe!("window_per_platform", body);

/// What this host lacks for the window leg.
fn missing() -> Vec<String> {
    let mut out = Vec::new();
    if fantastic_team_e2e::tauri_app().is_none() {
        out.push("no tauri build (E2E_APP_TAURI_BIN)".to_string());
    }
    if !cfg!(target_os = "linux") {
        out.push("not Linux".to_string());
    } else if !fantastic_team_e2e::display_env().iter().any(|(k, _)| k == "DISPLAY") {
        out.push("no DISPLAY (Xvfb)".to_string());
    }
    if fantastic_e2e::oslayer::which("xdotool").is_none() {
        out.push("no xdotool".to_string());
    }
    out
}

/// The pids whose parent is `pid` (`ps`).
fn children_of(pid: u32) -> Vec<u32> {
    let out = std::process::Command::new("ps").args(["-A", "-o", "pid=,ppid="]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    out.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let (c, p) = (it.next()?.parse::<u32>().ok()?, it.next()?.parse::<u32>().ok()?);
            (p == pid).then_some(c)
        })
        .collect()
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

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let gone = missing();
    if !gone.is_empty() {
        return Err(format!("SKIP: no Linux display or tauri build here: {}", gone.join(", ")).into());
    }
    let Some(tauri) = fantastic_team_e2e::tauri_app() else { return Ok(()) };
    let folder = t.run_dir.join("team");
    std::fs::create_dir_all(&folder)?;
    let port = fantastic_e2e::host::free_port()?;
    let log = t.run_dir.join("window.log");
    let f = std::fs::File::create(&log)?;
    let mut cmd = tokio::process::Command::new(&tauri);
    cmd.args(["--binary", &t.binary.display().to_string(), "--port", &port.to_string(), "--dir", &folder.display().to_string()])
        .env_clear()
        .env("PATH", fantastic_team_e2e::path_var())
        .envs(fantastic_team_e2e::display_env())
        .current_dir(&t.run_dir)
        .stdin(Stdio::null())
        .stdout(f.try_clone()?)
        .stderr(f);
    let mut w = HostProc::spawn(&mut cmd)?;
    let read = || fantastic_e2e::oslayer::read_lossy(&log);
    let printed = until(90.0, || read().contains("web UI at")).await;
    v.check("the app prints the web UI URL", printed, tail(&read(), 400));
    let url = read().lines().find_map(|l| l.split_once("web UI at").map(|(_, u)| u.trim().to_string())).unwrap_or_default();
    let path = url.splitn(4, '/').nth(3).map(|p| format!("/{p}")).unwrap_or_default();
    let answers = fantastic_e2e::http::request(port, "GET", &path, &[], b"", Duration::from_secs(5)).await.is_ok_and(|r| r.status == 200);
    v.check("the web UI answers", answers, url.clone());
    let kids = children_of(w.pid());
    v.check("one headless child", kids.len() == 1, format!("{kids:?}"));
    let kid = kids.first().copied().unwrap_or(0);
    let mut wid = String::new();
    let pid = w.pid().to_string();
    until(30.0, || {
        let out = std::process::Command::new("xdotool").args(["search", "--pid", &pid, "--name", "Fantastic Team"]).output();
        wid = out.map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next().unwrap_or("").to_string()).unwrap_or_default();
        !wid.is_empty()
    })
    .await;
    v.check("a window titled `Fantastic Team` is open", !wid.is_empty(), "");
    if !wid.is_empty() {
        let _ = std::process::Command::new("xdotool").args(["windowquit", &wid]).output();
    }
    v.check("closing the window ends the app", w.wait(30.0).await.is_some(), tail(&read(), 400));
    v.check("the headless child is gone", kid > 0 && until(15.0, || !fantastic_e2e::oslayer::pid_alive(kid)).await, "");
    let refused = until(10.0, || std::net::TcpStream::connect(("127.0.0.1", port)).is_err()).await;
    v.check("the port refuses connections", refused, "");
    w.stop().await;
    Ok(())
}

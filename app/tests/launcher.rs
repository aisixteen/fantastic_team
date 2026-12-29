//! THE LAUNCHER, as the user runs it: the real `fantastic_team_app` binary. It boots the team's
//! kernel IN ITS OWN PROCESS (no child), prints the page URL, answers it, and at Ctrl-C exits 0
//! with the port closed. A folder whose team already runs is answered with that team's page.
#![cfg(unix)]

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

const APP: &str = env!("CARGO_BIN_EXE_fantastic_team_app");

/// One test at a time: each forks the app.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// The app with `args`, its output in `log`.
fn app(args: &[&str], log: &Path) -> Child {
    let f = std::fs::File::create(log).unwrap();
    Command::new(APP)
        .args(args)
        .stdin(Stdio::null())
        .stdout(f.try_clone().unwrap())
        .stderr(f)
        .spawn()
        .unwrap()
}

/// No event: the app's output is a file; a short try until it holds `needle`, the app's exit
/// ends the wait, `limit` a guard.
fn wait_line(child: &mut Child, log: &Path, needle: &str, limit: Duration) -> Option<String> {
    let end = Instant::now() + limit;
    loop {
        let text = std::fs::read_to_string(log).unwrap_or_default();
        if let Some(l) = text.lines().find(|l| l.contains(needle)) {
            return Some(l.to_string());
        }
        if Instant::now() >= end || child.try_wait().ok().flatten().is_some() {
            return None;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Its exit code within `limit` (the exit is awaited; `limit` a guard).
fn exit_within(child: &mut Child, limit: Duration) -> Option<i32> {
    let end = Instant::now() + limit;
    loop {
        if let Some(st) = child.try_wait().unwrap() {
            return st.code();
        }
        if Instant::now() >= end {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The user's Ctrl-C.
fn interrupt(child: &Child) {
    let ok = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok, "SIGINT to the app");
}

/// The pids whose parent is `pid` (`ps`).
fn children_of(pid: u32) -> Vec<u32> {
    let out = Command::new("ps")
        .args(["-A", "-o", "pid=,ppid="])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let (c, p) = (
                it.next()?.parse::<u32>().ok()?,
                it.next()?.parse::<u32>().ok()?,
            );
            (p == pid).then_some(c)
        })
        .collect()
}

/// Does `path` on `port` answer 200?
async fn answers(port: u16, path: &str) -> bool {
    let Ok(mut c) = tokio::net::TcpStream::connect(("127.0.0.1", port)).await else {
        return false;
    };
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if c.write_all(req.as_bytes()).await.is_err() {
        return false;
    }
    let mut out = Vec::new();
    let _ = c.read_to_end(&mut out).await;
    out.starts_with(b"HTTP/1.1 200")
}

#[tokio::test(flavor = "multi_thread")]
async fn the_app_serves_the_page_from_its_own_process_and_stop_leaves_nothing() {
    let _one = SERIAL.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let team = dir.path().join("team");
    std::fs::create_dir_all(&team).unwrap();
    let port = free_port();
    let log = dir.path().join("start.log");
    let mut a = app(
        &["--port", &port.to_string(), "--dir", team.to_str().unwrap()],
        &log,
    );
    let line = wait_line(&mut a, &log, "web UI at", Duration::from_secs(60));
    // the page, open on the main canvas (both found by bundle)
    let at = format!("web UI at http://127.0.0.1:{port}");
    let path = line
        .as_deref()
        .and_then(|l| l.trim().split_once(&at))
        .map(|(_, path)| path.to_string())
        .unwrap_or_default();
    assert!(
        path.split_once("/file/index.html?canvas=")
            .is_some_and(|(page, canvas)| page.len() > 1 && !canvas.is_empty()),
        "{line:?}"
    );
    assert!(answers(port, &path).await, "the page answers 200");
    assert!(
        children_of(a.id()).is_empty(),
        "the kernel runs in the app's process: no child"
    );
    assert!(team.join(".fantastic").is_dir(), "the folder was seeded");
    // the running team is told by its web host's record, stored a moment after the line above
    let web = team.join(".fantastic/agents/web/agent.yaml");
    let named = format!("port: {port}");
    let by = Instant::now() + Duration::from_secs(30);
    while !std::fs::read_to_string(&web).is_ok_and(|r| r.lines().any(|l| l == named)) {
        assert!(Instant::now() < by, "the web host's record names its port");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // a second app on the folder names the running team's page and starts nothing (#548)
    let log2 = dir.path().join("second.log");
    let mut b = app(
        &[
            "--port",
            &free_port().to_string(),
            "--dir",
            team.to_str().unwrap(),
        ],
        &log2,
    );
    let code = exit_within(&mut b, Duration::from_secs(60));
    let said = std::fs::read_to_string(&log2).unwrap_or_default();
    let want = format!(
        "this folder's team already runs (pid {}): http://127.0.0.1:{port}{path}",
        a.id()
    );
    assert_eq!((code, said.trim()), (Some(0), want.as_str()));
    assert!(answers(port, &path).await, "the running team still answers");
    interrupt(&a);
    assert_eq!(
        exit_within(&mut a, Duration::from_secs(30)),
        Some(0),
        "exits 0 on Ctrl-C"
    );
    assert!(
        !answers(port, &path).await,
        "the port is closed after the stop"
    );
}

/// With no `--port`, a program already on the packaged port does not stop the app: the page is
/// served on a free one.
#[tokio::test(flavor = "multi_thread")]
async fn a_taken_packaged_port_gives_way_to_a_free_one() {
    let _one = SERIAL.lock().await;
    // held here, or by whoever holds it already
    let _held = std::net::TcpListener::bind(("127.0.0.1", fantastic_team_app::DEFAULT_PORT));
    let dir = tempfile::tempdir().unwrap();
    let team = dir.path().join("team");
    std::fs::create_dir_all(&team).unwrap();
    let log = dir.path().join("start.log");
    let mut a = app(&["--dir", team.to_str().unwrap()], &log);
    let line = wait_line(&mut a, &log, "web UI at", Duration::from_secs(60));
    let (port, path) = line
        .as_deref()
        .and_then(|l| l.split_once("http://127.0.0.1:"))
        .and_then(|(_, at)| at.trim().split_once('/'))
        .map(|(port, path)| (port.parse::<u16>().unwrap(), format!("/{path}")))
        .unwrap_or_default();
    let served = port != fantastic_team_app::DEFAULT_PORT && answers(port, &path).await;
    interrupt(&a);
    let code = exit_within(&mut a, Duration::from_secs(30));
    assert!(served, "{line:?}");
    assert_eq!(code, Some(0), "exits 0 on Ctrl-C");
}

/// A `--port` another program holds ends the app with the reason (base#1443): what answers there
/// is not the team's page, so no address is printed.
#[tokio::test(flavor = "multi_thread")]
async fn a_taken_port_asked_for_ends_the_app_and_names_no_page() {
    let _one = SERIAL.lock().await;
    let other = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = other.local_addr().unwrap().port();
    let dir = tempfile::tempdir().unwrap();
    let team = dir.path().join("team");
    std::fs::create_dir_all(&team).unwrap();
    let log = dir.path().join("start.log");
    let mut a = app(
        &["--port", &port.to_string(), "--dir", team.to_str().unwrap()],
        &log,
    );
    let code = exit_within(&mut a, Duration::from_secs(60));
    let said = std::fs::read_to_string(&log).unwrap_or_default();
    let _ = a.kill();
    assert_eq!(code, Some(1), "{said}");
    assert!(!said.contains("web UI at"), "{said}");
    assert!(
        said.contains(&format!("cannot listen on 127.0.0.1:{port}")),
        "{said}"
    );
}

#[test]
fn a_bad_port_is_refused_with_exit_2_before_anything_starts() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("bad.log");
    for bad in ["0", "70000", "x"] {
        let mut a = app(&["--port", bad], &log);
        assert_eq!(
            exit_within(&mut a, Duration::from_secs(10)),
            Some(2),
            "--port {bad}"
        );
        let out = std::fs::read_to_string(&log).unwrap_or_default();
        assert!(out.contains("--port"), "{out}");
    }
}

/// A folder the app cannot show a page of: it says which folder and why, exits 1 and lets the
/// folder go (a second start gets the same answer, not that the folder is held).
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_without_a_page_is_refused_by_name_and_let_go() {
    const ROOT: (&str, &str) = (
        "",
        "id: kernel_state\nhandler_module: kernel_state.tools\nmemory_store_id: kernel_memory\n",
    );
    const MEMORY: (&str, &str) = (
        "agents/kernel_memory",
        "id: kernel_memory\nhandler_module: ram_store.tools\n",
    );
    const WEB: (&str, &str) = ("agents/web", "id: web\nhandler_module: web.tools\n");
    const CANVAS: (&str, &str) = ("agents/c", "id: c\nhandler_module: canvas.tools\n");
    let _one = SERIAL.lock().await;
    for (records, why) in [
        (&[ROOT, MEMORY][..], "no `web` agent"),
        (&[ROOT, MEMORY, WEB][..], "the tree holds no canvas"),
        (
            &[ROOT, MEMORY, WEB, CANVAS][..],
            "no web host holds a canvas page",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let team = dir.path().join("team");
        for (at, text) in records {
            let at = team.join(".fantastic").join(at);
            std::fs::create_dir_all(&at).unwrap();
            std::fs::write(at.join("agent.yaml"), text).unwrap();
        }
        for start in ["first", "second"] {
            let log = dir.path().join(format!("{start}.log"));
            let mut a = app(
                &[
                    "--port",
                    &free_port().to_string(),
                    "--dir",
                    team.to_str().unwrap(),
                ],
                &log,
            );
            let code = exit_within(&mut a, Duration::from_secs(60));
            let said = std::fs::read_to_string(&log).unwrap_or_default();
            assert_eq!(code, Some(1), "{start}: {said}");
            let refusal = format!("fantastic-team-app: {}: ", team.display());
            let line = said.lines().find(|l| l.starts_with(&refusal));
            assert!(
                line.is_some_and(|l| l[refusal.len()..].contains(why)),
                "{start}, {why}: {said}"
            );
        }
    }
}

//! THE LAUNCHER, as the user runs it: the real `fantastic_team_app` binary. `--attach` to a page
//! that is up prints its URL, starts nothing and leaves the server up at Ctrl-C; `--attach` to a
//! port nobody serves fails and starts nothing; `--binary B --port P` starts ONE child (the
//! team's `webui --port P`), prints the page and, at Ctrl-C, exits 0 with the child gone.
#![cfg(unix)]

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use fantastic_team_app::READY_PATH;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const APP: &str = env!("CARGO_BIN_EXE_fantastic_team_app");

/// One test at a time: each forks the app and writes scripts it then runs.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A loopback listener on a free port: 200 for `GET READY_PATH`, 404 for anything else (as the
/// real web host answers).
async fn serve_page() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let resp: &[u8] = if req.split_whitespace().nth(1) == Some(READY_PATH) {
                    b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\nok"
                } else {
                    b"HTTP/1.0 404 Not Found\r\nContent-Length: 0\r\n\r\n"
                };
                let _ = s.write_all(resp).await;
                let _ = s.shutdown().await;
            });
        }
    });
    port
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
    let ok = Command::new("kill").args(["-INT", &child.id().to_string()]).status().is_ok_and(|s| s.success());
    assert!(ok, "SIGINT to the app");
}

/// The pids whose parent is `pid` (`ps`).
fn children_of(pid: u32) -> Vec<u32> {
    let out = Command::new("ps").args(["-A", "-o", "pid=,ppid="]).output().unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let (c, p) = (it.next()?.parse::<u32>().ok()?, it.next()?.parse::<u32>().ok()?);
            (p == pid).then_some(c)
        })
        .collect()
}

fn alive(pid: u32) -> bool {
    Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

async fn answers(port: u16) -> bool {
    let Ok(mut c) = tokio::net::TcpStream::connect(("127.0.0.1", port)).await else { return false };
    let req = format!("GET {READY_PATH} HTTP/1.0\r\n\r\n");
    if c.write_all(req.as_bytes()).await.is_err() {
        return false;
    }
    let mut out = Vec::new();
    let _ = c.read_to_end(&mut out).await;
    out.starts_with(b"HTTP/1.0 200")
}

#[tokio::test(flavor = "multi_thread")]
async fn attach_to_a_live_page_starts_nothing_and_leaves_the_server_up() {
    let _one = SERIAL.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let port = serve_page().await;
    let url = format!("http://127.0.0.1:{port}{READY_PATH}");
    let log = dir.path().join("attach.log");
    let mut a = app(&["--attach", &url], &log);
    let line = wait_line(&mut a, &log, "web UI at", Duration::from_secs(30));
    assert!(line.as_deref().is_some_and(|l| l.trim().ends_with(&url)), "{line:?}");
    assert!(children_of(a.id()).is_empty(), "attach starts no child");
    interrupt(&a);
    assert_eq!(exit_within(&mut a, Duration::from_secs(20)), Some(0), "exits 0 on Ctrl-C");
    assert!(answers(port).await, "the server it attached to is still up");
}

#[tokio::test(flavor = "multi_thread")]
async fn attach_to_a_port_nobody_serves_fails_and_starts_nothing() {
    let _one = SERIAL.lock().await;
    let dir = tempfile::tempdir().unwrap();
    // held, never served: nobody answers on it
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    drop(held);
    let log = dir.path().join("dead.log");
    let mut a = app(&["--attach", &format!("http://127.0.0.1:{port}/")], &log);
    let pid = a.id();
    // the launcher waits 30 s for a 200, then fails
    let code = exit_within(&mut a, Duration::from_secs(90));
    let out = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(code.is_some_and(|c| c != 0), "a non-zero exit: {code:?}\n{out}");
    assert!(out.contains("no 200"), "{out}");
    assert!(children_of(pid).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn start_runs_one_child_and_stop_leaves_none() {
    let _one = SERIAL.lock().await;
    let dir = tempfile::tempdir().unwrap();
    // the team binary's stand-in: it records its command line and waits; the page is served
    // here, on the port it was handed
    let bin = dir.path().join("fake_team");
    let args_file = dir.path().join("args.txt");
    std::fs::write(&bin, format!("#!/bin/sh\necho \"$@\" > {}\nexec sleep 600\n", args_file.display())).unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let port = serve_page().await;
    let team_dir = dir.path().join("team");
    std::fs::create_dir_all(&team_dir).unwrap();
    let log = dir.path().join("start.log");
    let mut s = app(&["--binary", bin.to_str().unwrap(), "--port", &port.to_string(), "--dir", team_dir.to_str().unwrap()], &log);
    let line = wait_line(&mut s, &log, "web UI at", Duration::from_secs(30));
    let page = format!("http://127.0.0.1:{port}{READY_PATH}");
    assert!(line.as_deref().is_some_and(|l| l.trim().ends_with(&page)), "{line:?}");
    let kids = children_of(s.id());
    assert_eq!(kids.len(), 1, "exactly one child: {kids:?}");
    // the child may not have written its command line yet
    let end = Instant::now() + Duration::from_secs(30);
    let mut args = String::new();
    while args.trim().is_empty() && Instant::now() < end {
        args = std::fs::read_to_string(&args_file).unwrap_or_default();
        if args.trim().is_empty() {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    assert_eq!(args.trim(), format!("webui --port {port}"), "the child got the team's `webui --port N` and nothing else");
    interrupt(&s);
    assert_eq!(exit_within(&mut s, Duration::from_secs(20)), Some(0), "exits 0 on Ctrl-C");
    let end = Instant::now() + Duration::from_secs(10);
    while alive(kids[0]) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(!alive(kids[0]), "stop leaves no child process");
}

#[test]
fn a_bad_port_is_refused_with_exit_2_before_anything_starts() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("bad.log");
    for bad in ["0", "70000", "x"] {
        let mut a = app(&["--port", bad], &log);
        assert_eq!(exit_within(&mut a, Duration::from_secs(10)), Some(2), "--port {bad}");
        let out = std::fs::read_to_string(&log).unwrap_or_default();
        assert!(out.contains("--port"), "{out}");
    }
}

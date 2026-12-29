//! #224: `fantastic_team webui [--port N] [--host ADDR]` serves the team page from the
//! binary, on a real kernel: the page and its socket answer on the port, `--host` is the
//! address the web host binds, a team already running answers with its page, and `webui`
//! with `canvas` is refused before anything is written. Unix only: the tests send signals.
#![cfg(unix)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

mod common;
use common::{free_port, serial};

/// A running binary; stopped (SIGTERM, then reaped) when dropped.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = Command::new("kill")
            .args(["-TERM", &self.0.id().to_string()])
            .status();
        let end = Instant::now() + Duration::from_secs(10);
        while self.0.try_wait().ok().flatten().is_none() {
            if Instant::now() > end {
                let _ = self.0.kill();
                let _ = self.0.wait();
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn start(dir: &Path, args: &[&str]) -> Running {
    Running(
        Command::new(env!("CARGO_BIN_EXE_fantastic_team"))
            .args(args)
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    )
}

/// How long a command that is refused may take to end.
const REFUSAL_LIMIT: Duration = Duration::from_secs(60);

fn run_to_end(dir: &Path, args: &[&str]) -> Output {
    run_to_end_within(dir, args, REFUSAL_LIMIT)
}

/// Run the binary to its end, judged over `limit`, never waited on forever (#241). A
/// command that is still running at the limit is killed and named: a refused second
/// `webui` that got past the lock check became the directory's running team. A
/// command that ended while its output stays open is named too: something it left
/// behind holds its stdout or stderr. `Command::output` would hang on either.
fn run_to_end_within(dir: &Path, args: &[&str], limit: Duration) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fantastic_team"));
    cmd.args(args).current_dir(dir);
    run_within(cmd, limit)
}

/// [`run_to_end_within`] for any command.
fn run_within(mut cmd: Command, limit: Duration) -> Output {
    let args: Vec<String> = std::iter::once(cmd.get_program())
        .chain(cmd.get_args())
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let drain = |mut pipe: Box<dyn Read + Send>| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            let _ = tx.send(buf);
        });
        rx
    };
    let stdout = drain(Box::new(child.stdout.take().unwrap()));
    let stderr = drain(Box::new(child.stderr.take().unwrap()));
    let pid = child.id();
    let (tx, exited) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait());
    });
    let end = Instant::now() + limit;
    let left = || end.saturating_duration_since(Instant::now());
    let Ok(status) = exited.recv_timeout(left()) else {
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status();
        panic!(
            "{args:?} was still running after {limit:?}: it did not end, it became a running team"
        );
    };
    let status = status.unwrap();
    let out = |rx: std::sync::mpsc::Receiver<Vec<u8>>, name: &str| {
        rx.recv_timeout(left()).unwrap_or_else(|_| {
            panic!("{args:?} ended ({status}) but its {name} stayed open past {limit:?}: a process it left holds it")
        })
    };
    let stdout = out(stdout, "stdout");
    let stderr = out(stderr, "stderr");
    Output {
        status,
        stdout,
        stderr,
    }
}

/// One HTTP/1.0 GET; the status and the whole response, or None while nothing listens.
fn get(port: u16, path: &str) -> Option<(u16, String)> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut c = TcpStream::connect_timeout(&addr, Duration::from_millis(500)).ok()?;
    c.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let req = format!("GET {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    c.write_all(req.as_bytes()).ok()?;
    let mut buf = Vec::new();
    c.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    let status = text.split_whitespace().nth(1)?.parse().ok()?;
    Some((status, text))
}

const PAGE: &str = "/canvas_page/file/index.html";

fn wait_page(child: &mut Running, port: u16) -> String {
    wait_page_within(child, port, Duration::from_secs(60))
}

/// Poll the page until it answers 200; panics when the process exits or `limit` passes.
/// One `get` is one try: a process that is up and listening can be slow to accept for a
/// moment on a loaded machine (#241), so "answers" is judged over `limit`, not one try.
fn wait_page_within(child: &mut Running, port: u16, limit: Duration) -> String {
    let end = Instant::now() + limit;
    loop {
        if let Some(st) = child.0.try_wait().unwrap() {
            panic!("the binary exited with {st} before the page answered on {port}");
        }
        if let Some((200, text)) = get(port, PAGE) {
            return text;
        }
        assert!(Instant::now() < end, "the page never answered on {port}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A websocket handshake on `/canvas_root/ws` and one `call` frame; the handshake head and
/// the first non-`event` frame.
static NEXT_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

fn ws_call(port: u16, target: &str, payload: serde_json::Value) -> (String, serde_json::Value) {
    let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let hs = format!(
        "GET /canvas_root/ws HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    c.write_all(hs.as_bytes()).unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut b = [0u8; 1];
        c.read_exact(&mut b).unwrap();
        head.push(b[0]);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    // What follows a refused upgrade is an HTTP body, not frames (#241: a 404 from a
    // host without the socket leg read as a frame and failed the JSON parse).
    assert!(
        head.starts_with("HTTP/1.1 101"),
        "no upgrade on {port}: {head}"
    );
    let msg = serde_json::json!({"type": "call", "target": target, "payload": payload, "id": format!("p{}", NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::SeqCst))})
        .to_string();
    assert!(msg.len() < 65536);
    let mut frame = vec![0x81, 0x80 | 126];
    frame.extend_from_slice(&(msg.len() as u16).to_be_bytes());
    frame.extend_from_slice(&[0, 0, 0, 0]);
    frame.extend_from_slice(msg.as_bytes());
    c.write_all(&frame).unwrap();
    loop {
        let mut h2 = [0u8; 2];
        c.read_exact(&mut h2).unwrap();
        let len = match h2[1] & 0x7f {
            126 => {
                let mut l = [0u8; 2];
                c.read_exact(&mut l).unwrap();
                u16::from_be_bytes(l) as usize
            }
            127 => {
                let mut l = [0u8; 8];
                c.read_exact(&mut l).unwrap();
                u64::from_be_bytes(l) as usize
            }
            n => n as usize,
        };
        let mut body = vec![0u8; len];
        c.read_exact(&mut body).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        // the reply is the call's ack; its result comes as the settle event (#795), read
        // here as the page's shim reads it: the reply with the settle's data
        let settle = &v["payload"];
        if v["type"] == "event" && settle["type"] == "settle" {
            let r =
                serde_json::json!({"type": "reply", "id": settle["re"], "data": settle["data"]});
            return (head, r);
        }
        if v["type"] != "event" && v["data"]["status"] != "accepted" {
            return (head, v);
        }
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn webui_port_serves_the_canvas_page_and_its_socket() {
    let _s = serial();
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let mut team = start(dir.path(), &["webui", "--port", &port.to_string()]);
    let page = wait_page(&mut team, port);
    assert!(
        page.contains("<html") || page.contains("<!DOCTYPE"),
        "{page}"
    );
    // the socket: the handshake and the page client's first call, `renderer {id}` on the
    // kernel, answered under the call's id with the renderer source of the stock `sidebar` the page
    // mounts in its left column
    let (head, reply) = ws_call(
        port,
        "kernel",
        serde_json::json!({"type": "renderer", "id": "sidebar"}),
    );
    assert!(head.starts_with("HTTP/1.1 101"), "{head}");
    assert!(
        reply["id"].as_str().is_some_and(|i| i.starts_with('p')),
        "{reply}"
    );
    assert_eq!(reply["type"], "reply", "{reply}");
    assert!(
        reply["data"]["source"]
            .as_str()
            .is_some_and(|s| s.contains("export function mount")),
        "{reply}"
    );
    // a team agent the canvas does not hold is served too, through the leg's line on it
    let (_, reply) = ws_call(
        port,
        "kernel",
        serde_json::json!({"type": "renderer", "id": "lead"}),
    );
    assert!(reply["data"]["error"].is_null(), "{reply}");
    // the sidebar's agent list reads the kernel tree as itself, through its own lines
    for payload in [
        serde_json::json!({"type": "tree"}),
        serde_json::json!({"type": "chats"}),
        serde_json::json!({"type": "inquiries"}),
        serde_json::json!({"type": "list", "path": ""}),
    ] {
        let (_, r) = ws_call(port, "agents", payload.clone());
        assert!(r["data"]["error"].is_null(), "{payload}: {r}");
    }
    // the base thin client the page imports is served beside it (the canvas page's own file:
    // `client/index.js` since base#1100, no bundle)
    let (client, _) = get(port, "/canvas_page/file/client/index.js").unwrap();
    assert_eq!(client, 200);
    // the records the page needs are on disk: the host, its leg and its page (the stock tree's)
    let web = dir.path().join(".fantastic/agents/web");
    for rec in [
        "agent.yaml",
        "agents/canvas_page/agent.yaml",
        "agents/canvas_ws/agent.yaml",
    ] {
        assert!(web.join(rec).is_file(), "{rec} missing under {web:?}");
    }
    assert!(!web.join("agents/team_page").exists() && !web.join("agents/team_ws").exists());
}

#[test]
fn webui_announces_the_page_it_serves() {
    let _s = serial();
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let mut team = start(dir.path(), &["webui", "--port", &port.to_string()]);
    wait_page(&mut team, port);
    let mut out = team.0.stdout.take().unwrap();
    let _ = Command::new("kill")
        .args(["-TERM", &team.0.id().to_string()])
        .status();
    let mut seen = String::new();
    let mut buf = [0u8; 512];
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        match out.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => seen.push_str(&String::from_utf8_lossy(&buf[..n])),
        }
    }
    assert!(
        seen.contains(&format!(
            "the team page: http://127.0.0.1:{port}{PAGE}?canvas=canvas_root"
        )),
        "{seen}"
    );
}

#[test]
fn a_host_that_is_not_an_address_and_a_bad_port_are_refused() {
    let _s = serial();
    for (args, want) in [
        (
            &["webui", "--host", "localhost"][..],
            "--host must be an IP address, got `localhost`",
        ),
        (
            &["webui", "--port", "0"],
            "--port must be 1..65535, got `0`",
        ),
        (&["webui", "--port"], "--port needs a number"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let o = run_to_end(dir.path(), args);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", text(&o.stderr));
        assert!(
            text(&o.stderr).contains(want),
            "{args:?}: {}",
            text(&o.stderr)
        );
        assert!(
            !dir.path().join(".fantastic").exists(),
            "{args:?}: a refused command writes nothing"
        );
    }
}

#[test]
fn webui_and_canvas_together_are_refused_before_anything_is_written() {
    let _s = serial();
    for args in [
        &["webui", "--port", "8123", "canvas"][..],
        &["canvas", "--port", "8123", "webui"],
    ] {
        let dir = tempfile::tempdir().unwrap();
        let o = run_to_end(dir.path(), args);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", text(&o.stderr));
        let err = text(&o.stderr);
        assert!(
            err.contains("`webui` and `canvas` cannot run together"),
            "{args:?}: {err}"
        );
        assert!(!dir.path().join(".fantastic").exists(), "{args:?}");
    }
}

/// #548: every word that would start a team is answered with the running one's page, and exits 0.
/// (`docs/coverage.md` names this test, so it keeps its name until that row is written again.)
#[test]
fn a_kernel_already_running_here_refuses_webui() {
    let _s = serial();
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let mut team = start(dir.path(), &["webui", "--port", &port.to_string()]);
    wait_page(&mut team, port);
    // The kernel writes a record behind its change: the page can answer before the folder names
    // the port, and a start in between gets fantastic's own refusal (`webui::running`).
    let web = dir.path().join(".fantastic/agents/web/agent.yaml");
    let end = Instant::now() + Duration::from_secs(30);
    while !std::fs::read_to_string(&web).is_ok_and(|r| r.contains(&format!("port: {port}\n"))) {
        assert!(Instant::now() < end, "the web host's record names its port");
        std::thread::sleep(Duration::from_millis(50));
    }
    let other = free_port();
    let other_port = other.to_string();
    let state = dir.path().join(".fantastic");
    let page = fantastic_team::webui::main_page(&state, "127.0.0.1", port).unwrap();
    let want = format!(
        "this folder's team already runs (pid {}): {page}\n",
        team.0.id()
    );
    for args in [
        &["webui", "--port", &other_port][..],
        &["webui"],
        &["--headless"],
        &["canvas"],
    ] {
        let o = run_to_end(dir.path(), args);
        assert_eq!(o.status.code(), Some(0), "{args:?}: {}", text(&o.stderr));
        assert_eq!(text(&o.stdout), want, "{args:?}");
    }
    assert!(
        team.0.try_wait().unwrap().is_none(),
        "the running team is untouched"
    );
    // The answer wrote nothing into the running team's records: its web host does not
    // name the second command's port.
    let rec = std::fs::read_to_string(dir.path().join(".fantastic/agents/web/agent.yaml")).unwrap();
    assert!(!rec.contains(&format!("port: {other}")), "{rec}");
    // And the team still serves. The second start is over; the question is whether the
    // running team answers, which `wait_page_within` asks until it does or the limit
    // passes (#241: a single try raced the team's own accept on a loaded machine).
    wait_page_within(&mut team, port, Duration::from_secs(30));
}

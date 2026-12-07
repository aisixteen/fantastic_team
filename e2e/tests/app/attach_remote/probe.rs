//! app/attach_remote (#49): the app attaches to a team on another box through the user's own
//! `ssh -L`; ssh gets the loopback forward and nothing else, and nothing secret passes through
//! the app or lands in a file of the run.

use fantastic_e2e::browser::host_proc::Proc as HostProc;
use fantastic_team_e2e::prelude::*;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

fantastic_team_e2e::probe!("attach_remote", body);

/// The page the team serves (fantastic's canvas page); the app waits for it and prints it.
const PAGE: &str = "/canvas_page/file/index.html";

/// The user's ssh, replaced: it records its argv (one per line) and its pid, then waits for the
/// app to stop it. The probe plays the forward it was asked for while it lives.
const FAKE_SSH: &str = "#!/bin/sh\nprintf '%s\\n' \"$@\" > ssh_argv.txt\necho $$ > ssh_pid.txt\nexec sleep 600\n";

/// A process the probe spawns (base's group-leader guard), its output in a log file.
struct Proc {
    p: HostProc,
    log: PathBuf,
}

impl Proc {
    fn spawn(argv: &[String], env: &[(String, String)], cwd: &Path, log: PathBuf) -> Result<Self> {
        let f = std::fs::File::create(&log)?;
        let mut cmd = tokio::process::Command::new(&argv[0]);
        cmd.args(&argv[1..]).env_clear().envs(env.iter().map(|(a, b)| (a, b))).current_dir(cwd).stdin(Stdio::null()).stdout(f.try_clone()?).stderr(f);
        Ok(Self { p: HostProc::spawn(&mut cmd)?, log })
    }
    fn log(&self) -> String {
        fantastic_e2e::oslayer::read_lossy(&self.log)
    }
    /// No event: the line is in the log file; its exit ends the wait at once, `timeout` a guard.
    async fn wait_line(&mut self, needle: &str, timeout: f64) -> Option<String> {
        let end = fantastic_team_e2e::now() + timeout;
        loop {
            if let Some(l) = self.log().lines().find(|l| l.contains(needle)) {
                return Some(l.to_string());
            }
            if fantastic_team_e2e::now() >= end || self.p.exited().is_some() {
                return None;
            }
            fantastic_team_e2e::sleep(0.15).await;
        }
    }
    /// The user's Ctrl-C.
    fn interrupt(&self) {
        #[cfg(unix)]
        if let Ok(p) = i32::try_from(self.p.pid()) {
            // SAFETY: a signal to the process this guard spawned
            unsafe {
                libc::kill(p, libc::SIGINT);
            }
        }
    }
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

/// No event: another process's port; a short try until it answers 200, `timeout` a guard.
async fn wait_http(port: u16, path: &str, timeout: f64) -> bool {
    let end = fantastic_team_e2e::now() + timeout;
    while fantastic_team_e2e::now() < end {
        if fantastic_e2e::http::request(port, "GET", path, &[], b"", Duration::from_secs(3)).await.is_ok_and(|r| r.status == 200) {
            return true;
        }
        fantastic_team_e2e::sleep(0.2).await;
    }
    false
}

/// No event: a pid that is not ours to wait on; a short try, `timeout` a guard.
async fn wait_gone(pid: u32, timeout: f64) -> bool {
    let end = fantastic_team_e2e::now() + timeout;
    while fantastic_team_e2e::now() < end {
        if !fantastic_e2e::oslayer::pid_alive(pid) {
            return true;
        }
        fantastic_team_e2e::sleep(0.2).await;
    }
    false
}

/// No event: a short try until the port refuses a connection, `timeout` a guard.
async fn wait_refused(port: u16, timeout: f64) -> bool {
    let end = fantastic_team_e2e::now() + timeout;
    while fantastic_team_e2e::now() < end {
        if tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_err() {
            return true;
        }
        fantastic_team_e2e::sleep(0.2).await;
    }
    false
}

/// The forward ssh -L would make: 127.0.0.1:`local` to 127.0.0.1:`remote`, while `ssh` lives.
/// The request's `Host` names the team's own port on its box (the old Python probe's "remote
/// box" re-sent each request to that port too): the team's web host answers 403 to another.
fn forward(local: u16, remote: u16, ssh: u32) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let Ok(l) = tokio::net::TcpListener::bind(("127.0.0.1", local)).await else { return };
        while fantastic_e2e::oslayer::pid_alive(ssh) {
            // the accept is the event; the timeout only lets the ssh's exit close the port
            let Ok(Ok((mut c, _))) = tokio::time::timeout(Duration::from_millis(200), l.accept()).await else { continue };
            tokio::spawn(async move {
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                let Ok(mut r) = tokio::net::TcpStream::connect(("127.0.0.1", remote)).await else { return };
                let mut head = vec![0u8; 8192];
                let Ok(n) = c.read(&mut head).await else { return };
                let text = String::from_utf8_lossy(&head[..n]).replace(&format!("127.0.0.1:{local}"), &format!("127.0.0.1:{remote}"));
                if r.write_all(text.as_bytes()).await.is_err() {
                    return;
                }
                let _ = tokio::io::copy_bidirectional(&mut c, &mut r).await;
            });
        }
    })
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    if cfg!(windows) {
        return Err("SKIP: the fake ssh is a shell script (a Unix host)".into());
    }
    let app = t.binary.with_file_name("fantastic_team_app");
    if !app.is_file() {
        return Err(format!("SKIP: fantastic_team_app is not built next to the team binary ({})", app.display()).into());
    }
    let keys = t.fake_keys()?;
    let folder = t.run_dir.join("team");
    std::fs::create_dir_all(&folder)?;
    t.work = folder.clone();
    let path = fantastic_team_e2e::path_var();
    let team_env = vec![("E2E_MODEL_KEY".to_string(), keys.model_key.clone()), ("PATH".to_string(), path.clone())];
    let app_env = vec![("PATH".to_string(), path)];

    // the team on the "remote box": the real binary's web UI on its own port
    let remote = fantastic_e2e::host::free_port()?;
    let argv = vec![t.binary.display().to_string(), "webui".into(), "--port".into(), remote.to_string()];
    let mut team = Proc::spawn(&argv, &team_env, &folder, t.run_dir.join("team.log"))?;
    let up = wait_http(remote, PAGE, 60.0).await;
    v.check("the team serves its web UI on its port", up, tail(&team.log(), 600));
    if !up {
        team.p.stop().await;
        return Ok(());
    }

    let ssh = t.run_dir.join("fake_ssh");
    std::fs::write(&ssh, FAKE_SSH)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755))?;
    }
    let argv_path = t.run_dir.join("ssh_argv.txt");
    let pid_path = t.run_dir.join("ssh_pid.txt");
    let mut tunnel = Proc::spawn(&[app.display().to_string(), "--tunnel".into(), format!("fakehost:{remote}"), "--ssh".into(), ssh.display().to_string()], &app_env, &t.run_dir, t.run_dir.join("tunnel.log"))?;
    let app_pid = tunnel.p.pid();
    // the fake ssh is up once it wrote its pid; then the probe plays its forward
    let end = fantastic_team_e2e::now() + 30.0;
    while fantastic_team_e2e::now() < end && !pid_path.is_file() {
        fantastic_team_e2e::sleep(0.1).await;
    }
    let argv: Vec<String> = std::fs::read_to_string(&argv_path).unwrap_or_default().lines().map(str::to_string).collect();
    let ssh_pid: u32 = std::fs::read_to_string(&pid_path).unwrap_or_default().trim().parse().unwrap_or(0);
    let local: u16 = argv.iter().position(|a| a == "-L").and_then(|i| argv.get(i + 1)).and_then(|s| s.split(':').nth(1)).and_then(|p| p.parse().ok()).unwrap_or(0);
    let fwd = forward(local, remote, ssh_pid);

    let line = tunnel.wait_line("web UI at", 60.0).await.unwrap_or_default();
    let url = format!("http://127.0.0.1:{local}{PAGE}");
    v.check("the app prints a loopback URL for the tunnel", local > 0 && line.trim().ends_with(&format!("web UI at {url}")), tunnel.log());
    let page = fantastic_e2e::http::request(local, "GET", PAGE, &[], b"", Duration::from_secs(5)).await.ok();
    let body_text = page.as_ref().map(|r| String::from_utf8_lossy(&r.body).into_owned()).unwrap_or_default();
    v.check("the page answers through the tunnel", page.as_ref().is_some_and(|r| r.status == 200) && body_text.to_lowercase().contains("<html"), page.map(|r| r.status.to_string()).unwrap_or_default());
    let want: Vec<String> = ["-N", "-o", "ExitOnForwardFailure=yes", "-L", &format!("127.0.0.1:{local}:127.0.0.1:{remote}"), "fakehost"].iter().map(|s| (*s).to_string()).collect();
    v.check("ssh got the forward bound to 127.0.0.1 only, and nothing else", argv == want, format!("{argv:?}"));
    let secretish = regex::Regex::new(r"(?i)://|@|-i$|token|key|pem|password").expect("a valid pattern");
    v.check("no key, token, URL or user info in ssh's argv", !argv.iter().any(|a| secretish.is_match(a)), format!("{argv:?}"));
    v.check("ssh is the app's child process", ssh_pid > 0 && children_of(app_pid).contains(&ssh_pid), format!("{ssh_pid} {:?}", children_of(app_pid)));

    let out = tunnel.log();
    for (what, needle) in [("model key", keys.model_key.as_str()), ("app key text", keys.pem_chunk.as_str())] {
        let hits = files_holding(&t.run_dir, needle, &["secrets"], &[]);
        v.check(format!("the {what} is in no file of the run (outside secrets/)"), hits.is_empty(), format!("{hits:?}"));
        v.check(format!("the {what} is not in the app's output nor the page"), !out.contains(needle) && !body_text.contains(needle), "");
    }
    let leaky = regex::Regex::new(r"(?i)@|api[_-]?key|BEGIN").expect("a valid pattern");
    v.check("the app's output names no key and no user info", !leaky.is_match(&out), tail(&out, 400));

    tunnel.interrupt();
    v.check("the app exits 0 on SIGINT", tunnel.p.wait(20.0).await == Some(0), tail(&tunnel.log(), 400));
    v.check("ssh is gone with it", ssh_pid > 0 && wait_gone(ssh_pid, 10.0).await, "");
    v.check("the tunnel's port is closed", wait_refused(local, 10.0).await, "");
    v.check("the team on the other port is still running", wait_http(remote, PAGE, 5.0).await, "");
    fwd.abort();

    // a URL with user info is refused, and its password is never echoed
    let secret = "s3cr3tpw-9157";
    let mut b = Proc::spawn(&[app.display().to_string(), "--attach".into(), format!("http://bob:{secret}@127.0.0.1:{remote}/")], &app_env, &t.run_dir, t.run_dir.join("userinfo.log"))?;
    let b_pid = b.p.pid();
    let started = children_of(b_pid);
    let code = b.p.wait(20.0).await;
    v.check("--attach with user info exits 2, starts nothing, and does not echo the password", code == Some(2) && started.is_empty() && !b.log().contains(secret), format!("{started:?} {}", b.log()));
    // a host that ssh would read as an option is refused before ssh runs
    std::fs::remove_file(&argv_path).ok();
    let mut c = Proc::spawn(&[app.display().to_string(), "--tunnel".into(), "-oProxyCommand=touch_x".into(), "--ssh".into(), ssh.display().to_string()], &app_env, &t.run_dir, t.run_dir.join("optionhost.log"))?;
    let code = c.p.wait(20.0).await;
    v.check("--tunnel with a host that looks like an ssh option exits 2 and runs no ssh", code == Some(2) && !argv_path.exists(), c.log());
    team.p.stop().await;
    Ok(())
}

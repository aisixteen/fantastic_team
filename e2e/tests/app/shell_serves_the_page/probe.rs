//! app/shell_serves_the_page (#180): the app shell (`fantastic_team_app`, no window) in an empty
//! folder boots the team's kernel IN ITS OWN PROCESS, prints `web UI at <url>` with the page's
//! path, and that page answers. The kernel it runs is the team's (seeded with the lead); a stop
//! ends the app and closes the port. No display is needed; without the shell built next to the
//! team binary it is a Skip.

use fantastic_e2e::browser::host_proc::Proc as HostProc;
use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;
use std::process::Stdio;
use std::time::Duration;

fantastic_team_e2e::probe!("shell_serves_the_page", body);

/// The pids of `pid`'s child processes (Linux: `/proc/<pid>/task/*/children`); None elsewhere.
fn children_of(pid: u32) -> Option<Vec<String>> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let tasks = std::fs::read_dir(format!("/proc/{pid}/task")).ok()?;
    let mut kids = Vec::new();
    for t in tasks.flatten() {
        if let Ok(s) = std::fs::read_to_string(t.path().join("children")) {
            kids.extend(s.split_whitespace().map(str::to_string));
        }
    }
    Some(kids)
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let app = t.binary.with_file_name("fantastic_team_app");
    if !app.is_file() {
        return Err(format!(
            "SKIP: fantastic_team_app is not built next to the team binary ({})",
            app.display()
        )
        .into());
    }
    let folder = t.run_dir.join("team");
    std::fs::create_dir_all(&folder)?;
    let probe = Team::new(&t.binary, &folder, &[]);
    let port = fantastic_e2e::host::free_port()?;
    let log = t.run_dir.join("app.log");
    let f = std::fs::File::create(&log)?;
    let mut cmd = tokio::process::Command::new(&app);
    cmd.args([
        "--port".to_string(),
        port.to_string(),
        "--dir".to_string(),
        folder.display().to_string(),
    ])
    .env_clear()
    .envs(probe.env.iter().map(|(a, b)| (a, b)))
    .current_dir(&t.run_dir)
    .stdin(Stdio::null())
    .stdout(f.try_clone()?)
    .stderr(f);
    let mut proc = HostProc::spawn(&mut cmd)?;
    let read = || fantastic_e2e::oslayer::read_lossy(&log);
    // no event: the line is in the app's log file; a short try, its exit ends the wait, 90 s a
    // failure guard
    let end = fantastic_team_e2e::now() + 90.0;
    while fantastic_team_e2e::now() < end
        && proc.exited().is_none()
        && !read().contains("web UI at")
    {
        fantastic_team_e2e::sleep(0.2).await;
    }
    let at = format!("web UI at http://127.0.0.1:{port}");
    let path = read()
        .lines()
        .find_map(|l| l.trim().split_once(&at).map(|(_, p)| p.trim().to_string()))
        .unwrap_or_default();
    v.check(
        "the app prints the page's address on its port: a page path open on a canvas",
        path.split_once("/file/index.html?canvas=")
            .is_some_and(|(page, canvas)| page.len() > 1 && !canvas.is_empty()),
        tail(&read(), 600),
    );
    // the address is printed once the page answers (#180): asked once, right after the line
    let first = fantastic_e2e::http::request(port, "GET", &path, &[], b"", Duration::from_secs(5))
        .await
        .map(|r| r.status)
        .unwrap_or(0);
    v.check(
        "the page answers 200 as soon as its address is printed",
        first == 200,
        format!("status {first}"),
    );
    if let Some(kids) = children_of(proc.pid()) {
        v.check(
            "the kernel runs in the app's own process: the app has no child",
            kids.is_empty(),
            format!("children {kids:?}"),
        );
    } else {
        println!("  the child-process check reads /proc: Linux only");
    }
    let ids = probe.agent_ids().await;
    v.check(
        "the app's kernel is the team's, seeded in the empty folder with the lead",
        team::channel(&folder).exists() && ids.iter().any(|i| i == "lead"),
        format!("{ids:?}"),
    );
    proc.term();
    let code = proc.wait(30.0).await;
    v.check(
        "a stop ends the app",
        code.is_some(),
        format!("exit {code:?}\n{}", tail(&read(), 400)),
    );
    proc.stop().await;
    let closed = fantastic_e2e::http::request(port, "GET", &path, &[], b"", Duration::from_secs(3))
        .await
        .is_err();
    v.check("the port refuses connections after the stop", closed, "");
    Ok(())
}

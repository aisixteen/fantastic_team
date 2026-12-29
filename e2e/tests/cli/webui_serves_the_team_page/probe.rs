//! webui_serves_the_team_page (#224): the `webui` recipe word serves the team page from the
//! built binary, on the team's own kernel; `webui` with `canvas`, in either order, is refused
//! before anything is written, and so is a flag no program takes (#16).

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;
use std::process::Stdio;
use std::time::Duration;

fantastic_team_e2e::probe!("webui_serves_the_team_page", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    // `webui` and `canvas` together, in each order, and a flag no program takes: refused, exit 2,
    // no state folder
    let together = "`webui` and `canvas` cannot run together";
    for (i, (word, last, says)) in [
        ("webui", "canvas", together),
        ("canvas", "webui", together),
        ("webui", "--no-such-flag", "unknown `--no-such-flag`"),
    ]
    .iter()
    .enumerate()
    {
        let dir = t.run_dir.join(format!("refused{i}"));
        std::fs::create_dir_all(&dir)?;
        let probe = Team::new(&t.binary, &dir, &[]);
        let port = fantastic_e2e::host::free_port()?.to_string();
        let args = [*word, "--port", &port, *last];
        let out = tokio::time::timeout(
            Duration::from_secs(30),
            tokio::process::Command::new(&t.binary)
                .args(args)
                .env_clear()
                .envs(probe.env.iter().map(|(a, b)| (a, b)))
                .current_dir(&dir)
                .stdin(Stdio::null())
                .output(),
        )
        .await;
        let (code, err) = match out {
            Ok(Ok(o)) => (
                o.status.code(),
                String::from_utf8_lossy(&o.stderr).to_string(),
            ),
            Ok(Err(e)) => (None, e.to_string()),
            Err(_) => (None, "still running after 30 s".into()),
        };
        let line = format!("{word} --port N {last}");
        v.check(
            format!("`{line}` is refused with exit 2 and says why"),
            code == Some(2) && err.contains(says),
            format!("exit {code:?}: {}", cut(&err, 400)),
        );
        v.check(
            format!("`{line}` writes no state folder"),
            !probe.state().exists(),
            probe.state().display().to_string(),
        );
    }
    // `webui --port N` in an empty folder: the first run seeds the team and serves its page
    let dir = t.run_dir.join("team");
    std::fs::create_dir_all(&dir)?;
    let mut team = Team::new(&t.binary, &dir, &[]);
    let port = fantastic_e2e::host::free_port()?;
    team.start(&["webui".to_string(), "--port".to_string(), port.to_string()])
        .await?;
    // the port the team serves (the start picks another when this one was taken, #325)
    let port = team.port.unwrap_or(port);
    let up = page::wait_http(port, page::PAGE, 30.0).await;
    let res =
        fantastic_e2e::http::request(port, "GET", page::PAGE, &[], b"", Duration::from_secs(5))
            .await;
    let (status, html) = match &res {
        Ok(r) => (r.status, String::from_utf8_lossy(&r.body).to_string()),
        Err(e) => (0, e.to_string()),
    };
    v.check(
        "the binary serves the team page on the `webui` port",
        up && status == 200 && (html.contains("<html") || html.contains("<!DOCTYPE")),
        format!("status {status}: {}", cut(&html, 300)),
    );
    v.check(
        "it prints the page's address",
        team.log()
            .contains(&format!("http://127.0.0.1:{port}{}", page::PAGE)),
        tail(&team.log(), 600),
    );
    // the page is the team's own kernel: the one the CLI channel reaches, seeded with the lead
    let ids = team.agent_ids().await;
    v.check(
        "the page's kernel is the team's, seeded with the lead and its tools",
        ["lead", "bundles", "worker_exec", "web"]
            .iter()
            .all(|w| ids.iter().any(|i| i == w)),
        format!("{ids:?}"),
    );
    let code = team.stop().await;
    v.check(
        "the team stops on SIGTERM",
        code == Some(0),
        format!("exit {code:?}"),
    );
    let gone =
        fantastic_e2e::http::request(port, "GET", page::PAGE, &[], b"", Duration::from_secs(3))
            .await
            .is_err();
    v.check("the port refuses connections once it stopped", gone, "");
    // #325: a port another process took before the team bound it: the start stops the team and
    // starts it again on a port picked anew, and the page answers there
    let held = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    let taken = held.local_addr()?.port();
    let dir = t.run_dir.join("taken");
    std::fs::create_dir_all(&dir)?;
    let mut team = Team::new(&t.binary, &dir, &[]);
    team.start(&["webui".to_string(), "--port".to_string(), taken.to_string()])
        .await?;
    let port = team.port.unwrap_or(taken);
    let up = port != taken && page::wait_http(port, page::PAGE, 30.0).await;
    v.check(
        "a start on a port another process holds serves the page on a port picked anew",
        up,
        format!("held {taken}, the team serves {port}"),
    );
    team.stop().await;
    drop(held);
    Ok(())
}

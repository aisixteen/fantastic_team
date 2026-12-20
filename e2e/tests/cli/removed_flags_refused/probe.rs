//! removed_flags_refused (#16): the first agent's instructions flags are gone. The built binary
//! refuses `--instructions` and `--resend-instructions` (alone or after `--headless`) and the old
//! `--dir` the way fantastic refuses any unknown word: exit 2, the word named, nothing written in
//! the folder. The same folder then starts as usual.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;
use std::process::Stdio;

fantastic_team_e2e::probe!("removed_flags_refused", body);

/// Each refused command line, with the word the refusal names.
const REFUSED: [(&[&str], &str); 5] = [
    (&["--instructions", "lead.md"], "--instructions"),
    (&["--resend-instructions"], "--resend-instructions"),
    (
        &["--headless", "--instructions", "lead.md"],
        "--instructions",
    ),
    (
        &["--headless", "--resend-instructions"],
        "--resend-instructions",
    ),
    (&["--dir", "elsewhere"], "--dir"),
];

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let dir = t.run_dir.join("team");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("lead.md"), "You are the lead.\n")?;
    let mut team = Team::new(&t.binary, &dir, &[]);
    for (args, word) in REFUSED {
        let out = tokio::time::timeout(
            std::time::Duration::from_secs(30),
            tokio::process::Command::new(&t.binary)
                .args(args)
                .env_clear()
                .envs(team.env.iter().map(|(a, b)| (a, b)))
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
        let line = args.join(" ");
        v.check(
            format!("`{line}` exits 2"),
            code == Some(2),
            format!("exit {code:?}: {}", cut(&err, 400)),
        );
        v.check(
            format!("`{line}`: the refusal names `{word}` as an unknown word"),
            err.contains(&format!("unknown `{word}`")),
            cut(&err, 400),
        );
        v.check(
            format!("`{line}` writes no state folder"),
            !team.state().exists(),
            team.state().display().to_string(),
        );
    }
    // the folder the refusals left starts as usual: its first run seeds the lead
    team.start_headless().await?;
    let ids = team.agent_ids().await;
    v.check(
        "the same folder then starts and seeds the lead",
        ids.iter().any(|i| i == "lead"),
        format!("{ids:?}"),
    );
    team.stop().await;
    Ok(())
}

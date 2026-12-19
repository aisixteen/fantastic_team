//! The connector pushes and opens the draft PR as the app; the worker never held the token. The
//! PR body carries the usage footer with the running binary's sha256.

use fantastic_team_e2e::prelude::*;
use sha2::{Digest, Sha256};

const BRANCH: &str = "team/issue-1";

fantastic_team_e2e::probe!("github_pr_through_connector", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t, Boot::default()).await?;
    let pulled = t.team().send("tasks", json!({"type": "pull"})).await;
    v.check("the registry took the issue", pulled["result"]["created"] == json!(["acme/widgets#1"]), pulled.to_string());
    let played = cli::hand_over(t, "Do the task acme/widgets#1: its instructions are issue 1 of acme/widgets, read it through github", 120.0, None, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn", played && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let token = t.forge.token.clone();
    let pulls = t.forge.pulls();
    v.check("the forge got exactly one POST /pulls", pulls.len() == 1, "");
    if let Some((rec, j)) = pulls.first() {
        let auth = rec.header("authorization");
        v.check("it is a draft from the work branch", j["draft"] == true && j["head"] == BRANCH, "");
        v.check("it was opened as the app, with the minted installation token", auth.ends_with(&token), cut(&auth, 12));
        // the PR footer (#10): the lane's usage, then the hash of the binary the run ran on (#137)
        let body = j["body"].as_str().unwrap_or_default();
        let hash: String = Sha256::digest(std::fs::read(&t.binary)?).iter().map(|b| format!("{b:02x}")).collect();
        v.check(
            "the PR body ends with the usage footer and the running binary's sha256",
            body.starts_with("Adds greeting.txt.\n\n") && body.contains("Lane `w1` · model `scripted-model` · wall 0h 01m 15s") && body.ends_with(&format!("binary sha256 `{hash}`")),
            cut(body, 400),
        );
    }
    let bodies = m.raw_bodies().join("");
    v.check("no model request ever held the token", !bodies.contains(&token), "");
    v.check("the worker's env printed no token or key", !bodies.contains("E2E_") && !bodies.contains(&t.secrets.model_key), "");
    v.check("the team's output never held the token", !t.team().log().contains(&token), "");
    let cfg = std::fs::read_to_string(t.run_dir.join("clone").join(".git").join("config"))?;
    v.check("the clone's .git/config holds no token", !cfg.contains(&token), "");
    v.check("the work branch reached the forge", t.forge.requests().iter().any(|r| r.path.ends_with("git-receive-pack") && r.authorized == Some(true)), "");
    t.team_mut().stop().await;
    Ok(())
}

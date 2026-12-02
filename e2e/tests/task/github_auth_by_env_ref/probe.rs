//! GitHub auth by configuration (#303): a push and a PR in personal mode, local only with no
//! credential. App mode is covered by task/github_merge_through_connector.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;
use std::path::PathBuf;

const LOCAL: &str = "no GitHub credential defined: local work only";

fantastic_team_e2e::probe!("github_auth_by_env_ref", body);

/// A worktree on `team/<name>` with one commit; (path, replies).
async fn work(team: &Team, wdir: &std::path::Path, name: &str) -> (PathBuf, Vec<Value>) {
    let wt = wdir.join("work").join("wt").join(name);
    let a = team.send("git", json!({"type": "worktree_add", "path": wt, "branch": format!("team/{name}"), "base": "main"})).await;
    let _ = std::fs::write(wt.join(format!("{name}.txt")), format!("{name}\n"));
    let b = team.send("git", json!({"type": "commit", "path": wt, "message": format!("Add {name}.txt")})).await;
    (wt, vec![a, b])
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let token = t.forge.token.clone();
    cli::start(t, Start { sub: Some("personal".into()), env: vec![("E2E_GH_TOKEN".into(), token.clone())], fleet: Some("fleet_personal".into()), ..Start::default() }).await?;
    std::fs::create_dir_all(t.work.join("work").join("wt"))?;
    let team = t.team();
    let refl = team.send("github", json!({"type": "reflect"})).await;
    v.check("personal: reflect shows auth.mode personal", refl["result"]["auth"] == json!({"mode": "personal"}), cut(&refl.to_string(), 300));
    let (wt, made) = work(team, &t.work, "personal").await;
    v.check("personal: the worktree and the commit were made", made.iter().all(|x| x["status"] == "completed"), cut(&json!(made).to_string(), 300));
    let push = team.send("github", json!({"type": "push", "branch": "team/personal", "path": wt})).await;
    let pr = team.send("github", json!({"type": "pr_create", "repo": REPO, "branch": "team/personal", "title": "Add personal", "body": "Adds personal.txt."})).await;
    let f = &t.forge;
    v.check("personal: the branch is on the forge", !f.rev("refs/heads/team/personal").is_empty(), cut(&push.to_string(), 300));
    v.check("personal: the git push was authorized", f.requests().iter().any(|r| r.path.ends_with("git-receive-pack") && r.authorized == Some(true)), "");
    let posts = f.to("POST", &format!("/repos/{REPO}/pulls"));
    let num = pr["result"]["number"].as_u64().unwrap_or(0);
    v.check(
        "personal: exactly one draft PR from the branch, sent with the token",
        posts.len() == 1 && posts[0].header("authorization").ends_with(&token) && f.prs().get(&num).is_some_and(|p| p.draft),
        cut(&pr.to_string(), 300),
    );
    v.check(
        "personal: no installation lookup and no token mint reached the forge",
        f.to("GET", &format!("/repos/{REPO}/installation")).is_empty() && f.to("POST", "/app/installations/42/access_tokens").is_empty(),
        "",
    );
    let replies = json!([refl, push, pr, made]).to_string();
    v.check("personal: the token is in no reply and not in the team's log", !replies.contains(&token) && !team.log().contains(&token), "");
    t.team_mut().stop().await;

    let n0 = t.forge.requests().len();
    cli::start(t, Start { sub: Some("local".into()), fleet: Some("fleet_local".into()), ..Start::default() }).await?;
    std::fs::create_dir_all(t.work.join("work").join("wt"))?;
    let team = t.team();
    let refl = team.send("github", json!({"type": "reflect"})).await;
    let auth = &refl["result"]["auth"];
    v.check(
        "local: the team booted and reflect shows auth.mode local with the note",
        auth["mode"] == "local" && auth["note"].as_str().unwrap_or("").contains(LOCAL),
        cut(&refl.to_string(), 300),
    );
    let (wt, made) = work(team, &t.work, "local").await;
    v.check("local: the team works locally (worktree and commit)", made.iter().all(|x| x["status"] == "completed"), cut(&json!(made).to_string(), 300));
    let calls = [
        ("push", json!({"type": "push", "branch": "team/local", "path": wt})),
        ("pr_create", json!({"type": "pr_create", "repo": REPO, "branch": "team/local", "title": "T", "body": "B"})),
        ("issues", json!({"type": "issues", "repo": REPO})),
        ("comment", json!({"type": "comment", "repo": REPO, "number": 1, "body": "hi"})),
    ];
    for (name, payload) in calls {
        let r = team.send("github", payload).await;
        let text = r.to_string();
        v.check(format!("local: {name} says local only, no 401"), text.contains(LOCAL) && !text.contains("401"), cut(&text, 300));
    }
    let now = t.forge.requests().len();
    v.check("local: nothing reached the forge", now == n0, format!("{} requests", now - n0));
    t.team_mut().stop().await;
    Ok(())
}

//! GitHub auth by configuration (#303): a push, a fetch and a PR in personal mode, local only with no
//! credential. App mode is covered by task/github_merge_through_connector.

use fantastic_team_e2e::prelude::*;
use std::path::PathBuf;

const LOCAL: &str = "no GitHub credential defined: local work only";

fantastic_team_e2e::probe!("github_auth_by_env_ref", body);

/// A worktree of the clone on `team/<name>` with one commit, by the test's own git; its path and
/// whether git made both.
fn work(t: &TeamCtx, name: &str) -> (PathBuf, bool) {
    let wt = t.work.join("work").join("wt").join(name);
    let (made, _, _) = cli::git(&t.run_dir.join("clone"), &["worktree", "add", "-q", "-b", &format!("team/{name}"), &wt.display().to_string(), "main"]);
    let wrote = std::fs::write(wt.join(format!("{name}.txt")), format!("{name}\n")).is_ok();
    let (added, _, _) = cli::git(&wt, &["add", "-A"]);
    let (committed, _, _) = cli::git(&wt, &["commit", "-q", "-m", &format!("Add {name}.txt")]);
    (wt, made && wrote && added && committed)
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let token = t.forge.token.clone();
    cli::start(t, Start { sub: Some("personal".into()), env: vec![("E2E_GH_TOKEN".into(), token.clone())], setup: Some("setup_personal".into()), ..Start::default() }).await?;
    let team = t.team();
    let refl = team.send("github", json!({"type": "reflect"})).await;
    v.check("personal: reflect shows auth.mode personal", refl["result"]["auth"] == json!({"mode": "personal"}), cut(&refl.to_string(), 300));
    let (wt, made) = work(t, "personal");
    v.check("personal: the worktree and the commit were made", made, "");
    let push = team.send("github", json!({"type": "push", "branch": "team/personal", "path": wt})).await;
    let fetch = team.send("github", json!({"type": "fetch", "path": wt})).await;
    let pr = team.send("github", json!({"type": "pr_create", "repo": REPO, "branch": "team/personal", "title": "Add personal", "body": "Adds personal.txt."})).await;
    let f = &t.forge;
    v.check("personal: the branch is on the forge", !f.rev("refs/heads/team/personal").is_empty(), cut(&push.to_string(), 300));
    v.check("personal: the git push was authorized", f.requests().iter().any(|r| r.path.ends_with("git-receive-pack") && r.authorized == Some(true)), "");
    v.check(
        "personal: the fetch was authorized and brought in the forge's branches",
        fetch["result"]["fetched"] == true && f.requests().iter().any(|r| r.path.ends_with("git-upload-pack") && r.authorized == Some(true)),
        cut(&fetch.to_string(), 300),
    );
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
    let replies = json!([refl, push, fetch, pr]).to_string();
    v.check("personal: the token is in no reply and not in the team's log", !replies.contains(&token) && !team.log().contains(&token), "");
    t.team_mut().stop().await;

    let n0 = t.forge.requests().len();
    cli::start(t, Start { sub: Some("local".into()), setup: Some("setup_local".into()), ..Start::default() }).await?;
    let team = t.team();
    let refl = team.send("github", json!({"type": "reflect"})).await;
    let auth = &refl["result"]["auth"];
    v.check(
        "local: the team booted and reflect shows auth.mode local with the note",
        auth["mode"] == "local" && auth["note"].as_str().unwrap_or("").contains(LOCAL),
        cut(&refl.to_string(), 300),
    );
    let (wt, made) = work(t, "local");
    v.check("local: the team works locally (worktree and commit)", made, "");
    let calls = [
        ("push", json!({"type": "push", "branch": "team/local", "path": wt})),
        ("fetch", json!({"type": "fetch", "path": wt})),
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

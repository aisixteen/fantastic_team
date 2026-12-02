//! Merge through the connector, sent by a scripted lead (#273, Decision A). The probe makes three
//! branches and draft PRs itself; the lead, an AI chat granted only `merge` on `github`, merges
//! each. The green draft is made ready and squash-merged; red and pending checks refuse by name;
//! nothing else merged.

use fantastic_team_e2e::prelude::*;
use std::collections::BTreeMap;

const BRANCHES: [(&str, &str); 3] = [("green", "team/issue-1"), ("red", "team/issue-2"), ("pending", "team/issue-3")];

fantastic_team_e2e::probe!("github_merge_through_connector", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let keys = t.fake_keys()?;
    cli::start(t, Start { env: vec![("E2E_APP_ID".into(), keys.app_id.clone()), ("E2E_APP_PEM".into(), keys.pem.clone())], ..Start::default() }).await?;
    std::fs::create_dir_all(t.work.join("work").join("wt"))?;
    for (name, branch) in BRANCHES {
        let wt = t.run_dir.join("work").join("wt").join(name);
        let team = t.team();
        let a = team.send("git", json!({"type": "worktree_add", "path": wt, "branch": branch, "base": "main"})).await;
        let _ = std::fs::write(wt.join(format!("{name}.txt")), format!("{name}\n"));
        let b = team.send("git", json!({"type": "commit", "path": wt, "message": format!("Add {name}.txt")})).await;
        let c = team.send("github", json!({"type": "push", "branch": branch, "path": wt})).await;
        v.check(
            format!("{name}: the branch was made, committed and pushed"),
            [&a, &b, &c].iter().all(|x| x["status"] == "completed") && !t.forge.rev(&format!("refs/heads/{branch}")).is_empty(),
            cut(&json!([a, b, c]).to_string(), 300),
        );
    }
    t.forge.set_checks("team/issue-2", vec![("lint", "completed", Some("success")), ("tests", "completed", Some("failure"))]);
    t.forge.set_checks("team/issue-3", vec![("tests", "in_progress", None)]);
    let mut replies = Vec::new();
    let mut number: BTreeMap<&str, u64> = BTreeMap::new();
    for (name, branch) in BRANCHES {
        let pr = t.team().send("github", json!({"type": "pr_create", "repo": REPO, "branch": branch, "title": format!("Add {name}"), "body": format!("Adds {name}.txt.")})).await;
        let n = pr["result"]["number"].as_u64().unwrap_or(0);
        number.insert(name, n);
        v.check(format!("{name}: a draft PR was opened"), t.forge.prs().get(&n).is_some_and(|p| p.draft), pr.to_string());
        replies.push(pr);
    }
    let (g, rd, pd) = (number["green"], number["red"], number["pending"]);
    let mut b = Map::new();
    b.insert("green_pr".into(), json!(g));
    b.insert("red_pr".into(), json!(rd));
    b.insert("pending_pr".into(), json!(pd));
    t.model().bind(&[], b)?;
    let before = t.forge.rev("main");
    let text = format!("Merge pull requests {rd}, {pd} and {g} of {REPO} through the github connector, one at a time, in that order, then report which merged.");
    t.team().send(LEAD, json!({"type": "send", "text": text})).await;
    cli::wait_served(t, 120.0, None).await;
    let m = t.model().clone();
    let bodies = m.raw_bodies();
    let f = &t.forge;
    let merges: Vec<_> = f.requests().into_iter().filter(|r| r.method == "PUT" && r.path.ends_with("/merge")).collect();
    v.check("the scripted lead played every turn, none past the end", m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    v.check("red: the lead's merge was refused naming the check and its state", bodies.iter().any(|b| b.contains("not passed: tests (failure)")), "");
    v.check("pending: the lead's merge was refused naming the check and its state", bodies.iter().any(|b| b.contains("not passed: tests (in_progress)")), "");
    let prs = f.prs();
    v.check("red and pending: the PRs are still open", prs[&rd].state == "open" && prs[&pd].state == "open", "");
    v.check(
        "no merge request reached the forge for the red or pending PR",
        !merges.iter().any(|r| [rd, pd].iter().any(|n| r.path.ends_with(&format!("/pulls/{n}/merge")))),
        "",
    );
    v.check(
        "the forge got exactly one merge, for the green PR",
        merges.len() == 1 && merges[0].path == format!("/repos/{REPO}/pulls/{g}/merge"),
        format!("{:?}", merges.iter().map(|m| m.path.clone()).collect::<Vec<_>>()),
    );
    v.check(
        "the merge reached the forge as the app (the minted installation token)",
        merges.first().is_some_and(|m| m.header("authorization").ends_with(&f.token)),
        merges.first().map_or_else(|| "no merge".into(), |m| cut(&m.header("authorization"), 12)),
    );
    v.check("the green draft PR was made ready before the merge", !prs[&g].draft && f.to("POST", "/graphql").len() == 1, "");
    v.check("the green PR is closed", prs[&g].state == "closed", "");
    let log = f.main_log();
    v.check(
        "the forge's main has one new squashed commit with the PR's title",
        log.len() >= 2 && log[0] == format!("Add green (#{g})") && log[1] == "seed" && f.rev("main") != before,
        format!("{log:?}"),
    );
    let main = f.rev("main");
    v.check("the merge's answer reached the lead (the squash commit's sha)", main != before && bodies.iter().any(|b| b.contains(&main)), "");
    v.check("the squashed commit holds the PR's file", !f.rev("main:green.txt").is_empty(), "");
    v.check("the red and pending files are not on main", f.rev("main:red.txt").is_empty() && f.rev("main:pending.txt").is_empty(), "");
    let token = f.token.clone();
    v.check("no reply holds the token", !json!(replies).to_string().contains(&token), "");
    v.check("no model request held the token", !bodies.iter().any(|b| b.contains(&token)), "");
    v.check("the team's output never held the token", !t.team().log().contains(&token), "");
    t.team_mut().stop().await;
    Ok(())
}

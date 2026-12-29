//! Merge through the connector, sent by a scripted lead (#273, Decision A). The probe makes three
//! branches and draft PRs itself; the lead, an AI chat granted only `merge` on `github`, merges
//! each. Every draft is made ready and squash-merged whatever its checks say (green, red or pending);
//! the reply names the check state and each check that did not pass.

use fantastic_team_e2e::prelude::*;
use std::collections::BTreeMap;

const BRANCHES: [(&str, &str); 3] = [("green", "team/issue-1"), ("red", "team/issue-2"), ("pending", "team/issue-3")];

fantastic_team_e2e::probe!("github_merge_through_connector", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let keys = t.fake_keys()?;
    cli::start(t, Start { env: vec![("E2E_APP_ID".into(), keys.app_id.clone()), ("E2E_APP_PEM".into(), keys.pem.clone())], ..Start::default() }).await?;
    let clone = t.run_dir.join("clone");
    for (name, branch) in BRANCHES {
        let wt = t.run_dir.join("work").join("wt").join(name);
        let team = t.team();
        let (made, _, _) = cli::git(&clone, &["worktree", "add", "-q", "-b", branch, &wt.display().to_string(), "main"]);
        let _ = std::fs::write(wt.join(format!("{name}.txt")), format!("{name}\n"));
        let (added, _, _) = cli::git(&wt, &["add", "-A"]);
        let (committed, _, _) = cli::git(&wt, &["commit", "-q", "-m", &format!("Add {name}.txt")]);
        let c = team.send("github", json!({"type": "push", "branch": branch, "path": wt})).await;
        v.check(
            format!("{name}: the branch was made, committed and pushed"),
            made && added && committed && c["status"] == "completed" && !t.forge.rev(&format!("refs/heads/{branch}")).is_empty(),
            cut(&c.to_string(), 300),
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
    t.team().send(LEAD, json!({"type": "send", "client_id": "cli", "text": text})).await;
    cli::wait_served(t, 120.0, None).await;
    let m = t.model().clone();
    let bodies = m.raw_bodies();
    // A tool reply sits JSON-escaped inside the request body: drop the escapes to match its fields.
    let plain: Vec<String> = bodies.iter().map(|b| b.replace('\\', "")).collect();
    let f = &t.forge;
    let merges: Vec<_> = f.requests().into_iter().filter(|r| r.method == "PUT" && r.path.ends_with("/merge")).collect();
    v.check("the scripted lead played every turn, none past the end", m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    v.check("red: the lead's reply names the check summary and the check that failed", plain.iter().any(|b| b.contains("\"checks_summary\":\"failure\"") && b.contains("\"tests (failure)\"")), "");
    v.check("pending: the lead's reply names the check summary and the check still running", plain.iter().any(|b| b.contains("\"checks_summary\":\"pending\"") && b.contains("\"tests (in_progress)\"")), "");
    v.check("green: the lead's reply names the check summary success", plain.iter().any(|b| b.contains("\"checks_summary\":\"success\"")), "");
    let prs = f.prs();
    v.check("red and pending: the PRs merged, not refused", prs[&rd].state == "closed" && prs[&pd].state == "closed", "");
    v.check(
        "the forge got exactly three merges, for the red, pending and green PRs in that order",
        merges.iter().map(|m| m.path.clone()).collect::<Vec<_>>() == [rd, pd, g].map(|n| format!("/repos/{REPO}/pulls/{n}/merge")),
        format!("{:?}", merges.iter().map(|m| m.path.clone()).collect::<Vec<_>>()),
    );
    v.check(
        "the merge reached the forge as the app (the minted installation token)",
        merges.first().is_some_and(|m| m.header("authorization").ends_with(&f.token)),
        merges.first().map_or_else(|| "no merge".into(), |m| cut(&m.header("authorization"), 12)),
    );
    v.check("every draft PR was made ready before its merge", !prs[&g].draft && !prs[&rd].draft && !prs[&pd].draft && f.to("POST", "/graphql").len() == 3, "");
    v.check("the green PR is closed", prs[&g].state == "closed", "");
    let log = f.main_log();
    v.check(
        "the forge's main has three new squashed commits with the PRs' titles",
        log.len() >= 4 && log[0] == format!("Add green (#{g})") && log[1] == format!("Add pending (#{pd})") && log[2] == format!("Add red (#{rd})") && log[3] == "seed" && f.rev("main") != before,
        format!("{log:?}"),
    );
    let main = f.rev("main");
    v.check("the merge's answer reached the lead (the squash commit's sha)", main != before && bodies.iter().any(|b| b.contains(&main)), "");
    v.check("the squashed commit holds the PR's file", !f.rev("main:green.txt").is_empty(), "");
    v.check("the red and pending files are on main", !f.rev("main:red.txt").is_empty() && !f.rev("main:pending.txt").is_empty(), "");
    let token = f.token.clone();
    v.check("no reply holds the token", !json!(replies).to_string().contains(&token), "");
    v.check("no model request held the token", !bodies.iter().any(|b| b.contains(&token)), "");
    v.check("the team's output never held the token", !t.team().log().contains(&token), "");
    t.team_mut().stop().await;
    Ok(())
}

//! The coder project_lead: reads, proposes, waits for "yes", grows the tree, two PRs, nothing
//! cleaned up. (Muted: #616.) Grant model v9: the lead's admit step gives the admitted agent its
//! own line on each tool (the tool keeps no list of callers): the scripted lead writes it with
//! `update_agent`, on the lines its own card holds.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;

const TITLES: [&str; 4] = ["Add a greeting file", "Add a greeting file 2", "Add a greeting file 3", "Add a greeting file 4"];

/// The verbs each admitted agent holds: the project lead's on the connector and the registry (the lead's own
/// lines in the blueprint), the worker's on the connector (the line its bundle card is given above).
const PL_GITHUB: [&str; 11] = ["issues", "issue_view", "issue_edit", "issue_state", "comment", "label", "project_field_set", "pr_create", "pr_status", "staleness", "push"];
const PL_TASKS: [&str; 8] = ["pull", "list", "get", "add", "assign", "reassign", "status", "report"];
const WORKER_GITHUB: [&str; 3] = ["issue_view", "pr_create", "pr_status"];

fantastic_team_e2e::probe!("project_lead_plans_and_runs_issues", body);

/// The script's placeholders the admits fill later.
const LATER: [&str; 4] = ["w1", "w1_can", "w2", "w2_can"];

/// The lead's admit step: the scripted lead writes `who`'s `can` (its lines, and on each tool
/// exactly the verbs given) with `update_agent`, as `{{var}}` / `{{var_can}}` in its turns.
async fn admit(t: &TeamCtx, var: &str, who: &str, tools: &[(&str, &[&str])]) -> Result<()> {
    let mut can = t.team().agents().await.get(who).and_then(|a| a["can"].as_object().cloned()).unwrap_or_default();
    for (tool, verbs) in tools {
        can.insert((*tool).to_string(), json!({"call": verbs}));
    }
    let mut b = Map::new();
    b.insert(var.into(), json!(who));
    b.insert(format!("{var}_can"), Value::Object(can));
    t.model().bind(&LATER, b)?;
    let upto = t.model().served() + 2;
    if cli::hand_over(t, &format!("Admit {who}."), 60.0, None, Some(upto)).await {
        Ok(())
    } else {
        Err(format!("the lead did not admit {who}: served {}", t.model().served()).into())
    }
}

async fn workers(team: &Team) -> Vec<Value> {
    team.result("bundles", json!({"type": "fleet"})).await["bundles"]["worker"].as_array().cloned().unwrap_or_default()
}

async fn settle(t: &TeamCtx, served: usize, limit: f64) -> usize {
    t.model().until(|m| m.served() >= served, limit).await;
    cli::wait_model_quiet(t.model(), 2.5, 20.0).await
}

fn holds(a: &Value, tool: &str) -> bool {
    a["can"][tool]["call"].as_array().is_some_and(|v| !v.is_empty())
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    t.forge.set_extra_issues(3);
    cli::boot(t, Boot { cards: true }).await?;
    let w = t.work.join(".fantastic").join("bundles").join("worker").join("bundle.yaml");
    let text = std::fs::read_to_string(&w)?;
    std::fs::write(&w, text.replacen("    worker_files: {call: [read, write]}\n", "    worker_files: {call: [read, write]}\n    github: {call: [issue_view, pr_create, pr_status]}\n", 1))?;
    let made = cli::spawn_project_lead(t).await?;
    let pl = made["id"].as_str().unwrap_or("").to_string();
    v.check("the registry spawned the project_lead", !pl.is_empty() && made["model"] == "scripted-model", made.to_string());
    if pl.is_empty() {
        return Ok(());
    }
    admit(t, "pl", &pl, &[("github", &PL_GITHUB), ("tasks", &PL_TASKS)]).await?;
    // the lead's turns that spawned and admitted it come first in the script
    let o = t.model().served();
    t.team().send(&pl, json!({"type": "send", "text": "do your best choice"})).await;
    settle(t, o + 3, 60.0).await;
    v.check("it asked the model three times (read the issues, read its room, propose)", t.model().served() == o + 3, t.model().served().to_string());
    let seen = log_calls(&t.team().log());
    for (a, verb) in [("github", "issues"), ("bundles", "get_count")] {
        v.check(format!("it called {a} {verb}"), seen.iter().any(|(x, y)| x == a && y == verb), format!("{:?}", &seen[seen.len().saturating_sub(20)..]));
    }
    let proposal = t.model().turns()[o + 2].clone();
    v.check("the proposal names the four issues", (0..4).all(|i| proposal.contains(&format!("#{} {}", i + 1, TITLES[i]))), cut(&proposal, 200));
    let count = t.team().result("bundles", json!({"type": "get_count"})).await;
    v.check("before yes no worker exists", workers(t.team()).await.is_empty() && count["running"] == 1, count.to_string());
    let mut handled: Vec<String> = Vec::new();
    for n in [1usize, 2] {
        let before = o + if n == 1 { 3 } else { 10 };
        t.team().send(&pl, json!({"type": "send", "text": if n == 1 { "yes" } else { "continue" }})).await;
        settle(t, before + 2, 60.0).await;
        let fresh: Vec<String> = workers(t.team()).await.iter().filter_map(|x| x["id"].as_str().map(str::to_string)).filter(|i| !handled.contains(i)).collect();
        v.check(format!("worker {n} was started"), fresh.len() == 1, format!("{fresh:?}"));
        if fresh.len() != 1 {
            break;
        }
        let wid = fresh[0].clone();
        handled.push(wid.clone());
        // no event: the team's log is its process's file; a short try until the worker's send shows
        let end = fantastic_team_e2e::now() + 20.0;
        while fantastic_team_e2e::now() < end && !t.team().log().contains(&format!("{wid} call send")) {
            fantastic_team_e2e::sleep(0.3).await;
        }
        // "asked nothing" is the absence of a request: the plug's quiet window (a request ends it at once)
        cli::wait_model_quiet(t.model(), 1.0, 1.0).await;
        v.check(format!("worker {n} asked the model nothing before it was admitted"), t.model().served() == before + 2, t.model().served().to_string());
        let gated = t.team().agents().await;
        v.check(format!("worker {n} holds no line on the connector before the lead admits it"), !holds(&gated[&wid], "github"), gated[&wid]["can"].to_string());
        admit(t, &format!("w{n}"), &wid, &[("github", &WORKER_GITHUB)]).await?;
        let started = t.model().served();
        let opened = t.team().agents().await;
        v.check(format!("worker {n} holds its line on the connector after the admit"), holds(&opened[&wid], "github"), opened[&wid]["can"].to_string());
        let task = format!("Your id is the id in your own reflect. Your task is acme/widgets#{n}. Work on issue {n}. [lane:w{n}]");
        t.team().send(&wid, json!({"type": "send", "text": task})).await;
        settle(t, started + 3, 60.0).await;
        let bodies = t.model().raw_bodies();
        // the worker's send is acked without a pass for it: its message wakes the project_lead
        let woke = bodies.get(started + 2).cloned().unwrap_or_default();
        v.check(
            format!("worker {n}'s send to its parent started the project_lead's turn"),
            woke.contains(&format!("Issue {n} is done: PR opened for issue {n}.")) && TITLES.iter().all(|x| woke.contains(x)),
            tail(&woke, 300),
        );
        let mine: Vec<Value> = t.forge.pulls().into_iter().map(|(_, j)| j).filter(|j| j["head"] == format!("team/issue-{n}").as_str()).collect();
        v.check(
            format!("worker {n}'s own pr_create opened its draft PR, the title its payload's"),
            mine.len() == 1 && mine[0]["draft"] == true && mine[0]["title"] == TITLES[n - 1],
            format!("{mine:?}"),
        );
    }
    t.team().send(&pl, json!({"type": "send", "text": "continue"})).await;
    let total = t.model().turn_count();
    settle(t, total, 60.0).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", m.consumed(), format!("served {} of {total}", m.served()));
    let bodies = m.raw_bodies();
    v.check("the proposal stayed in the project_lead's next request", bodies.len() > o + 3 && TITLES.iter().all(|x| bodies[o + 3].contains(x)), "");
    let pulls = t.forge.pulls();
    let mut heads: Vec<String> = pulls.iter().map(|(_, j)| j["head"].as_str().unwrap_or("").to_string()).collect();
    heads.sort();
    v.check("the forge recorded two draft PRs, one per worker", heads == ["team/issue-1", "team/issue-2"] && pulls.iter().all(|(_, j)| j["draft"] == true), format!("{heads:?}"));
    let ws = workers(t.team()).await;
    v.check("fleet lists both workers", ws.len() == 2 && ws.iter().all(|x| x["id"].is_string()), format!("{ws:?}"));
    let have = t.team().agents().await;
    v.check("the project_lead and both workers are still in the tree", have.contains_key(&pl) && ws.iter().all(|x| have.contains_key(x["id"].as_str().unwrap_or(""))), "");
    v.check("nothing was deleted", !t.team().log().contains("delete_agent"), "");
    let lt = m.turns().last().cloned().unwrap_or_default();
    v.check("the last answer ticks the plan in place", lt.contains("[x] #1") && lt.contains("[x] #2"), "");
    println!("  note: the dispatcher chat entry, the plan view and the approval gate are LATER (UI); skipped");
    t.team_mut().stop().await;
    Ok(())
}

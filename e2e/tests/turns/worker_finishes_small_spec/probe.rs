//! A real model does the small spec: pull the issue, hand the lead its task, wait for a pushed
//! work branch, then check outcomes only. A real model may order its calls differently from the
//! scripted one, so the call order is not asserted. Run by hand on any `BACKEND` (anthropic by default).

use fantastic_team_e2e::prelude::*;
use std::path::Path;
use std::process::Command;

const TITLE: &str = "Add a greeting file";
const BODY: &str = "Adds greeting.txt, checked with cat.";
const GREETING: &str = "greeting.txt";
const WAIT_S: f64 = 1200.0;

fantastic_team_e2e::probe!("worker_finishes_small_spec", body);

fn git(args: &[&str], cwd: &Path) -> String {
    Command::new("git").args(args).current_dir(cwd).env_clear().env("PATH", fantastic_team_e2e::path_var()).env("HOME", "/nonexistent").env("GIT_CONFIG_NOSYSTEM", "1").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

fn pushed(bare: &Path) -> Vec<String> {
    git(&["for-each-ref", "--format=%(refname:short)", "refs/heads/"], bare).split_whitespace().filter(|r| *r != "main").map(str::to_string).collect()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let bare = t.run_dir.join("forge").join("acme").join("widgets.git");
    let main_before = git(&["rev-parse", "main"], &bare);
    cli::boot(t).await?;
    let pulled = t.team().send("tasks", json!({"type": "pull"})).await;
    v.check("the registry took the issue", pulled["result"]["created"] == json!(["acme/widgets#1"]), pulled.to_string());
    let mut w = gpu::Lead::new(LEAD);
    // the issue asks for the file alone, so where the work goes is said here
    let task = format!(
        "Do the task acme/widgets#1: its instructions are issue 1 of acme/widgets, read it through github. The repository is cloned at {}. Commit the change on a work branch of that clone, as Team Bot <team-bot@example.invalid>, and push the branch through github. Open no pull request.",
        t.run_dir.join("clone").display()
    );
    let _kick = gpu::hand_task(t, LEAD, &task, &mut w);
    let end = fantastic_team_e2e::now() + WAIT_S;
    let mut ok = false;
    while fantastic_team_e2e::now() < end {
        // the push is the forge's event (its `git-receive-pack` answered); a plug error or the
        // team's exit sends the forge nothing, so they are read on a 30 s grain (failure exits)
        let left = (end - fantastic_team_e2e::now()).min(30.0);
        if t.forge.until(|_| !pushed(&bare).is_empty(), left).await {
            ok = true;
            break;
        }
        if t.plug.errored() || !t.team_mut().running() {
            break;
        }
    }
    let r = t.real().clone();
    v.check("the model pushed a work branch before the wait ran out", ok, format!("replies {}, errored {}", r.served(), r.errored()));
    let branches = pushed(&bare);
    let branch = branches.first().cloned().unwrap_or_default();
    v.check("a branch other than main exists on the forge", !branch.is_empty(), format!("{branches:?}"));
    let commits = if branch.is_empty() { "0".into() } else { git(&["rev-list", "--count", &format!("main..{branch}")], &bare) };
    v.check("the branch has at least one commit of its own", commits.parse::<u64>().unwrap_or(0) >= 1, &commits);
    v.check("the forge's main is unchanged", git(&["rev-parse", "main"], &bare) == main_before, "");
    let greeting = if branch.is_empty() { String::new() } else { git(&["show", &format!("{branch}:{GREETING}")], &bare) };
    v.check(format!("{GREETING} is on the branch and says hello"), greeting.to_lowercase().contains("hello"), cut(&greeting, 200));
    let author = if branch.is_empty() { String::new() } else { git(&["log", "-1", "--format=%an <%ae>", &branch], &bare) };
    v.check("the commit author is the team bot", author == "Team Bot <team-bot@example.invalid>", &author);
    let pr = t.team().send("github", json!({"type": "pr_create", "repo": REPO, "branch": branch, "title": TITLE, "body": BODY})).await;
    v.check("pr_create answered with a draft", pr["result"]["draft"] == true, pr.to_string());
    let pulls = t.forge.pulls();
    v.check(
        "the forge got exactly one POST /pulls, a draft with that head",
        pulls.len() == 1 && pulls[0].1["draft"] == true && pulls[0].1["head"] == branch.as_str(),
        format!("{:?}", pulls.iter().map(|p| p.1.clone()).collect::<Vec<_>>()),
    );
    let tot = r.totals();
    println!("  tokens: {} in, {} out, {} requests (cost.json on stop)", tot["input_tokens"], tot["output_tokens"], tot["requests"]);
    let code = t.team_mut().stop().await;
    v.check("the team stopped on SIGTERM and drained", code == Some(0), format!("exit {code:?}"));
    Ok(())
}

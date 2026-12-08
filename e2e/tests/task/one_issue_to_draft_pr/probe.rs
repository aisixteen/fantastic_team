//! One open issue to a draft pull request, step by step.

use fantastic_team_e2e::prelude::*;
use std::path::Path;
use std::process::Command;

const BRANCH: &str = "team/issue-1";
const TITLE: &str = "Add a greeting file";
const BODY: &str = "Adds greeting.txt, checked with cat.";

fantastic_team_e2e::probe!("one_issue_to_draft_pr", body);

/// `git <args>` in `cwd` with no user config; None when `cwd` is not there.
fn git(args: &[&str], cwd: &Path) -> Option<String> {
    if !cwd.is_dir() {
        return None;
    }
    let o = Command::new("git").args(args).current_dir(cwd).env_clear().env("PATH", fantastic_team_e2e::path_var()).env("HOME", "/nonexistent").env("GIT_CONFIG_NOSYSTEM", "1").output().ok()?;
    Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let work = t.run_dir.join("work");
    let bare = t.run_dir.join("forge").join("acme").join("widgets.git");
    let main_before = git(&["rev-parse", "main"], &bare);
    cli::boot(t, Boot::default()).await?;
    let team = t.team();
    let pulled = team.send("tasks", json!({"type": "pull"})).await;
    v.check("the registry took the issue", pulled["result"]["created"] == json!(["acme/widgets#1"]), pulled.to_string());
    let task = team.result("tasks", json!({"type": "get", "id": "acme/widgets#1"})).await;
    v.check(
        "the task waits, held by nobody, with the issue as its source",
        task["status"] == "waiting" && task["holder"].is_null() && task["source"] == "gh:acme/widgets#1",
        task.to_string(),
    );
    let again = team.send("tasks", json!({"type": "pull"})).await;
    v.check(
        "a second pull adds nothing",
        again["result"]["created"] == json!([]) && again["result"]["skipped"] == json!([["acme/widgets#1", "already a task"]]),
        again.to_string(),
    );
    let played = cli::hand_over(t, "Do the task acme/widgets#1: its instructions are issue 1 of acme/widgets, read it through github", 120.0, None, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", played && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let seen = log_calls(&t.team().log());
    let wanted = [("github", "issue_view"), ("git", "worktree_add"), ("worker_files", "write"), ("worker_exec", "run"), ("git", "commit"), ("github", "push"), ("github", "pr_create"), ("git", "worktree_remove")];
    v.check("the rows show the calls in order", team::in_order(&seen, &wanted), format!("{:?}", &seen[seen.len().saturating_sub(40)..]));
    // the lead removed its worktree once the pull request was up; the branch stays in the clone
    let wt = work.join("wt").join("greeting");
    let clone = t.run_dir.join("clone");
    v.check("the worktree is removed after the pull request", !wt.exists(), wt.display().to_string());
    v.check(
        "the work branch holds the new file",
        git(&["show", &format!("{BRANCH}:greeting.txt")], &clone).is_some_and(|s| s == "hello from the team"),
        "",
    );
    let author = git(&["log", "-1", "--format=%an <%ae>", BRANCH], &clone).unwrap_or_default();
    v.check("the commit on the work branch is by the team bot", author == "Team Bot <team-bot@example.invalid>", &author);
    let msg = git(&["log", "-1", "--format=%B", BRANCH], &clone).unwrap_or_default();
    v.check("the commit message is the model's, signed off", msg.starts_with("Add greeting.txt (#1)") && msg.contains("Signed-off-by: Team Bot"), "");
    v.check("the forge's main is untouched", main_before.is_some() && git(&["rev-parse", "main"], &bare) == main_before, "");
    let on_forge = git(&["rev-parse", BRANCH], &bare).unwrap_or_default();
    v.check("the work branch reached the forge at that commit", !on_forge.is_empty() && Some(on_forge) == git(&["rev-parse", BRANCH], &clone), "");
    let gitreqs: Vec<_> = t.forge.requests().into_iter().filter(|r| r.path.starts_with(&format!("/{REPO}.git/"))).collect();
    v.check(
        "every git request that got through carried the minted token",
        gitreqs.iter().any(|r| r.authorized == Some(true)) && gitreqs.iter().all(|r| r.authorized == Some(true) || !r.headers.contains_key("authorization")),
        "",
    );
    let pulls = t.forge.pulls();
    v.check("the forge got exactly one POST /pulls", pulls.len() == 1, "");
    if let Some((rec, b)) = pulls.first() {
        v.check("it is a draft", b["draft"] == true, "");
        v.check("head is the work branch, base is main", b["head"] == BRANCH && b["base"] == "main", b.to_string());
        v.check("title and body are the task's", b["title"] == TITLE && b["body"].as_str().unwrap_or("").starts_with(BODY), b.to_string());
        v.check("it carried the minted installation token", rec.header("authorization").ends_with(&t.forge.token), "");
    }
    let code = t.team_mut().stop().await;
    v.check("the team stopped on SIGTERM and drained", matches!(code, Some(0 | -15)), format!("exit {code:?}"));
    Ok(())
}

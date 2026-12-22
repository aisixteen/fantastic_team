//! A commit and a `worktree_add` cut by a kill -9 (team #450): after the restart the git agent
//! repairs the stale locks and the half-made worktree, whose branch opens again, and every refusal names its cause.

use fantastic_team_e2e::prelude::*;
use std::path::Path;

fantastic_team_e2e::probe!("kill_mid_commit_worktree", body);

/// The replies to the lead's `git` calls its model read from request `from` on, in order: each
/// request ends with the newest reply (its last message).
fn git_replies(t: &TeamCtx, from: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in t.model().raw_bodies().iter().skip(from) {
        let body: Value = serde_json::from_str(raw).unwrap_or_default();
        let last = body["messages"].as_array().and_then(|m| m.last()).cloned().unwrap_or_default();
        let reply: String = last["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect();
        let git = reply.starts_with("[reply to ") && (reply.contains("git commit") || reply.contains("git worktree_add"));
        if git && !out.contains(&reply) {
            out.push(reply);
        }
    }
    out
}

/// Whether the records the setup wrote are on disk: the git agent's repo and workspace, the
/// provider's endpoint and the lead's model. The kernel writes a record behind its reply to the
/// update, so a kill -9 that lands first would restart on the shipped records.
fn set_up_on_disk(t: &TeamCtx) -> bool {
    let disk = t.team().disk_records();
    let rec = |id: &str| disk.get(id).cloned().unwrap_or_default();
    let endpoint = t.plug.ai_record().get("endpoint").cloned().unwrap_or_default();
    let model = t.vars.get("model_name").cloned().unwrap_or_default();
    let (git, provider, lead) = (rec("git"), rec(PROVIDER), rec(LEAD));
    git["repo_dir"].as_str().is_some_and(|d| d.ends_with("/clone"))
        && !endpoint.is_null()
        && provider["endpoint"] == endpoint
        && lead["model"] == model.as_str()
}

/// Plant a lock file left by a process that is gone.
fn plant_lock(path: &Path) -> bool {
    std::fs::write(path, "").is_ok()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t, Boot::default()).await?;
    let clone = t.run_dir.join("clone");
    let wt = t.run_dir.join("work").join("wt");
    let (one, half) = (wt.join("one"), wt.join("half"));
    let played = cli::hand_over(t, "Make the worktree of team/issue-1 at work/wt/one.", 120.0, None, Some(2)).await;
    v.check("the first message played its worktree_add and its done", played && one.join(".git").is_file(), format!("served {} · {}", t.model().served(), one.display()));
    let state = t.team().state();
    let landed = fantastic_e2e::fswatch::until(&state, || set_up_on_disk(t), 60.0).await;
    v.check("the records the setup wrote are on disk before the kill", landed, format!("{:?}", t.team().disk_records().get("git").map(|g| g["repo_dir"].clone())));
    let code = t.team_mut().kill().await;
    v.check("the team was killed (SIGKILL, no drain)", code == Some(-9), format!("{code:?}"));

    // WHAT THE KILL LEFT, planted while the team is down (a kill cannot be timed inside one git
    // process, so the probe lays the state it leaves): the work the lead wrote and had not
    // committed, the repo's and the worktree's `index.lock` of the commit it cut, and a
    // half-made worktree (its admin entry and branch, no folder) of a `worktree_add` it cut.
    std::fs::write(one.join("greeting.txt"), "hello from the team\n")?;
    let repo_lock = clone.join(".git").join("index.lock");
    let one_lock = clone.join(".git").join("worktrees").join("one").join("index.lock");
    let planted = plant_lock(&repo_lock) && plant_lock(&one_lock);
    let half_s = half.display().to_string();
    let (made, _, err) = cli::git(&clone, &["worktree", "add", "-b", "team/half", &half_s, "main"]);
    let gone = made && std::fs::remove_dir_all(&half).is_ok();
    v.check("the planted state: both locks, and a worktree entry whose folder is gone", planted && gone && clone.join(".git").join("worktrees").join("half").is_dir(), format!("locks {planted} · half {made} {err}"));
    let (blocked, _, stderr) = cli::git(&one, &["add", "-A"]);
    v.check("the planted lock blocks a plain git add in the worktree", !blocked && stderr.contains("index.lock"), cut(&stderr, 300));

    t.team_mut().start_headless().await?;
    let at = t.model().served();
    let upto = at + 4;
    let played = cli::hand_over(t, "Your pass was cut by a restart: commit the work in work/wt/one, then make its worktree again.", 120.0, None, Some(upto)).await;
    v.check("the second message played its commit, two worktree_adds and its done", played, format!("served {}", t.model().served()));
    let replies = git_replies(t, at);
    let reply = |i: usize| replies.get(i).cloned().unwrap_or_default();
    v.check("the commit after the restart went through", reply(0).contains("git commit") && reply(0).contains("\"committed\":true") && !reply(0).contains("error"), cut(&reply(0), 400));
    v.check("both stale locks are gone", !repo_lock.exists() && !one_lock.exists(), format!("repo {} · one {}", repo_lock.exists(), one_lock.exists()));
    let (_, log, _) = cli::git(&clone, &["log", "--format=%s", "team/issue-1"]);
    v.check("the work branch holds the commit", log.lines().next() == Some("Add greeting.txt (#1)"), cut(&log, 300));
    let (_, list, _) = cli::git(&clone, &["worktree", "list", "--porcelain"]);
    v.check("the half-made worktree's dead entry was pruned: the one listed there is whole", list.contains(&half_s) && !list.contains("prunable"), cut(&list, 600));
    v.check(
        "the repeated worktree_add of work/wt/one is refused by name: the path already exists",
        reply(1).contains("already exists") && reply(1).contains("one"),
        cut(&reply(1), 400),
    );
    v.check(
        "the worktree_add of the pruned work/wt/half opens it again on its branch",
        reply(2).contains("team/half") && reply(2).contains("\"created\":true") && half.is_dir(),
        cut(&reply(2), 400),
    );

    // A LOCK MADE AFTER THE BOOT belongs to a live git: the repair leaves it, and the refusal
    // names it.
    std::fs::write(one.join("greeting.txt"), "hello from the team\nsecond line\n")?;
    let live = plant_lock(&one_lock);
    let at = t.model().served();
    let upto = at + 2;
    let played = cli::hand_over(t, "Commit the second line in work/wt/one.", 120.0, None, Some(upto)).await;
    let m = t.model().clone();
    v.check("the third message played its commit and its done, none past the end", played && m.consumed() && m.overrun() == 0, format!("served {} of {} · overrun {}", m.served(), m.turn_count(), m.overrun()));
    let refused = git_replies(t, at).first().cloned().unwrap_or_default();
    v.check("a lock made after the boot is left in place", live && one_lock.exists(), one_lock.display().to_string());
    v.check("the commit it blocks is refused, and the refusal names index.lock", refused.contains("git commit") && refused.contains("index.lock") && !refused.contains("\"committed\":true"), cut(&refused, 400));
    let (_, log, _) = cli::git(&clone, &["log", "--format=%s", "team/issue-1"]);
    v.check("no commit was made past the live lock", log.lines().next() == Some("Add greeting.txt (#1)"), cut(&log, 300));
    let _ = std::fs::remove_file(&one_lock);
    t.team_mut().stop().await;
    Ok(())
}

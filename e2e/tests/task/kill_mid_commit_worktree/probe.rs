//! A commit and a `git worktree add` cut by a kill -9 (team #450): after the restart the lead, as
//! its card says, deletes the one lock git names and prunes the half-made worktree, whose branch
//! opens again, and every refusal names its cause.

use fantastic_team_e2e::prelude::*;
use std::path::Path;

fantastic_team_e2e::probe!("kill_mid_commit_worktree", body);

/// The replies to the lead's `run` calls its model read from request `from` on, in order: each
/// request ends with the newest reply (its last message).
fn run_replies(t: &TeamCtx, from: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in t.model().raw_bodies().iter().skip(from) {
        let body: Value = serde_json::from_str(raw).unwrap_or_default();
        let last = body["messages"].as_array().and_then(|m| m.last()).cloned().unwrap_or_default();
        let reply: String = last["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect();
        if reply.starts_with("[reply to ") && reply.contains("worker_exec run") && !out.contains(&reply) {
            out.push(reply);
        }
    }
    out
}

/// Whether the records the setup wrote are on disk: the connector's forge, the
/// provider's endpoint and the lead's model. The kernel writes a record behind its reply to the
/// update, so a kill -9 that lands first would restart on the shipped records.
fn set_up_on_disk(t: &TeamCtx) -> bool {
    let disk = t.team().disk_records();
    let rec = |id: &str| disk.get(id).cloned().unwrap_or_default();
    let endpoint = t.plug.ai_record().get("endpoint").cloned().unwrap_or_default();
    let model = t.vars.get("model_name").cloned().unwrap_or_default();
    let (github, provider, lead) = (rec("github"), rec(PROVIDER), rec(LEAD));
    github["api_url"] == t.forge.url()
        && !endpoint.is_null()
        && provider["endpoint"] == endpoint
        && lead["model"] == model.as_str()
}

/// Plant a lock file left by a process that is gone.
fn plant_lock(path: &Path) -> bool {
    std::fs::write(path, "").is_ok()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t).await?;
    let clone = t.run_dir.join("clone");
    let wt = t.run_dir.join("work").join("wt");
    let (one, half) = (wt.join("one"), wt.join("half"));
    let played = cli::hand_over(t, "Make the worktree of team/issue-1 at work/wt/one.", 120.0, None, Some(2)).await;
    v.check("the first message played its worktree and its done", played && one.join(".git").is_file(), format!("served {} · {}", t.model().served(), one.display()));
    let state = t.team().state();
    let landed = fantastic_e2e::fswatch::until(&state, || set_up_on_disk(t), 60.0).await;
    v.check("the records the setup wrote are on disk before the kill", landed, format!("{:?}", t.team().disk_records().get("github").map(|g| g["api_url"].clone())));
    let code = t.team_mut().kill().await;
    v.check("the team was killed (SIGKILL, no drain)", code == Some(-9), format!("{code:?}"));

    // WHAT THE KILL LEFT, planted while the team is down (a kill cannot be timed inside one git
    // process, so the probe lays the state it leaves): the work the lead wrote and had not
    // committed, the worktree's `index.lock` of the commit it cut, and a half-made worktree (its
    // admin entry and branch, no folder) of a `git worktree add` it cut.
    std::fs::write(one.join("greeting.txt"), "hello from the team\n")?;
    let one_lock = clone.join(".git").join("worktrees").join("one").join("index.lock");
    let planted = plant_lock(&one_lock);
    let half_s = half.display().to_string();
    let (made, _, err) = cli::git(&clone, &["worktree", "add", "-b", "team/half", &half_s, "main"]);
    let gone = made && std::fs::remove_dir_all(&half).is_ok();
    v.check("the planted state: the lock, and a worktree entry whose folder is gone", planted && gone && clone.join(".git").join("worktrees").join("half").is_dir(), format!("lock {planted} · half {made} {err}"));
    let (blocked, _, stderr) = cli::git(&one, &["add", "-A"]);
    v.check("the planted lock blocks a plain git add in the worktree", !blocked && stderr.contains("index.lock"), cut(&stderr, 300));

    t.team_mut().start_headless().await?;
    let at = t.model().served();
    let upto = at + 6;
    let played = cli::hand_over(t, "Your pass was cut by a restart: commit the work in work/wt/one, then make the worktrees again.", 120.0, None, Some(upto)).await;
    v.check("the second message played its commits, the lock's delete, two worktrees and its done", played, format!("served {}", t.model().served()));
    let replies = run_replies(t, at);
    let reply = |i: usize| replies.get(i).cloned().unwrap_or_default();
    v.check(
        "the commit the stale lock blocks is refused, and git names the lock's file",
        reply(0).contains("\"exit_code\":128") && reply(0).contains(&one_lock.display().to_string()),
        cut(&reply(0), 400),
    );
    v.check("the lead deleted that one file", reply(1).contains("\"exit_code\":0") && !one_lock.exists(), cut(&reply(1), 400));
    v.check("the commit after it went through", reply(2).contains("\"exit_code\":0"), cut(&reply(2), 400));
    let (_, log, _) = cli::git(&clone, &["log", "--format=%s", "team/issue-1"]);
    v.check("the work branch holds the commit", log.lines().next() == Some("Add greeting.txt (#1)"), cut(&log, 300));
    let (_, list, _) = cli::git(&clone, &["worktree", "list", "--porcelain"]);
    v.check("the half-made worktree's dead entry was pruned: the one listed there is whole", list.contains(&half_s) && !list.contains("prunable"), cut(&list, 600));
    v.check(
        "a second worktree at work/wt/one is refused by name: the path already exists",
        !reply(3).contains("\"exit_code\":0") && reply(3).contains("already exists"),
        cut(&reply(3), 400),
    );
    v.check(
        "the pruned work/wt/half opens again on its branch",
        reply(4).contains("\"exit_code\":0") && cli::git(&half, &["branch", "--show-current"]).1.trim() == "team/half",
        cut(&reply(4), 400),
    );

    // THE LOCK OF A LIVE GIT: nothing of the team removes it by itself, and git's refusal names it.
    std::fs::write(one.join("greeting.txt"), "hello from the team\nsecond line\n")?;
    let live = plant_lock(&one_lock);
    let at = t.model().served();
    let upto = at + 2;
    let played = cli::hand_over(t, "Commit the second line in work/wt/one.", 120.0, None, Some(upto)).await;
    let m = t.model().clone();
    v.check("the third message played its commit and its done, none past the end", played && m.consumed() && m.overrun() == 0, format!("served {} of {} · overrun {}", m.served(), m.turn_count(), m.overrun()));
    let refused = run_replies(t, at).first().cloned().unwrap_or_default();
    v.check("a live lock is left in place", live && one_lock.exists(), one_lock.display().to_string());
    v.check("the commit it blocks is refused, and the refusal names index.lock", refused.contains("index.lock") && refused.contains("\"exit_code\":128"), cut(&refused, 400));
    let (_, log, _) = cli::git(&clone, &["log", "--format=%s", "team/issue-1"]);
    v.check("no commit was made past the live lock", log.lines().next() == Some("Add greeting.txt (#1)"), cut(&log, 300));
    let _ = std::fs::remove_file(&one_lock);
    t.team_mut().stop().await;
    Ok(())
}

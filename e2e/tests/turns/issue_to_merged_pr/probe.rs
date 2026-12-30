//! A real model takes an open issue to its end on the fake forge, told no more than which issue,
//! where the clone is and who the commits are by: how the work goes on from there is the lead's own
//! card. Outcomes only. Run by hand.

use fantastic_team_e2e::prelude::*;

const WAIT_S: f64 = 2400.0;
const AUTHOR: &str = "Team Bot <team-bot@example.invalid>";
const TASK: &str = "acme/widgets#1";

fantastic_team_e2e::probe!("issue_to_merged_pr", body);

/// Where the forge's requests, in their order, hold the first `method` on a path that ends in `end`
/// with a body `is` accepts.
fn at(t: &TeamCtx, method: &str, end: &str, is: impl Fn(&Value) -> bool) -> Option<usize> {
    t.forge
        .requests()
        .iter()
        .position(|r| r.method == method && r.path.ends_with(end) && is(&r.json()))
}

fn issue_closed(t: &TeamCtx) -> Option<usize> {
    at(t, "PATCH", "/issues/1", |b| b["state"] == "closed")
}

/// The task the issue is, as `tasks` holds it (pulled or added by the lead).
async fn task(t: &TeamCtx) -> Value {
    t.team()
        .result("tasks", json!({"type": "get", "id": TASK}))
        .await
}

/// The clone's worktrees, the clone itself left out.
fn worktrees(clone: &std::path::Path) -> Vec<String> {
    let list = cli::git(clone, &["worktree", "list", "--porcelain"]).1;
    list.lines()
        .filter_map(|l| l.strip_prefix("worktree "))
        .skip(1)
        .map(str::to_string)
        .collect()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t).await?;
    let clone = t.run_dir.join("clone");
    let bare = t.forge.bare();
    let main_before = t.forge.rev("main");
    let text = format!(
        "Do issue 1 of {REPO}. Its clone is {}. Commits are by {AUTHOR}.",
        clone.display()
    );
    let mut w = gpu::Lead::new(LEAD);
    let _kick = gpu::hand_task(t, LEAD, &text, &mut w);
    let tree = clone.clone();
    let ended = gpu::until_outcome(t, WAIT_S, move |t| {
        let tree = tree.clone();
        Box::pin(async move {
            issue_closed(t).is_some()
                && task(t).await["status"] == "done"
                && gpu::started_left(t).await.is_empty()
                && worktrees(&tree).is_empty()
        })
    })
    .await;
    let tot = t.real().totals();
    v.check(
        "the work came to its end before the wait ran out",
        ended,
        format!("{tot}"),
    );

    let prs = t.forge.prs();
    let merged = t
        .forge
        .requests()
        .iter()
        .filter(|r| r.method == "PUT" && r.path.ends_with("/merge"))
        .count();
    v.check(
        "one pull request was opened, and it is merged",
        prs.len() == 1 && merged >= 1 && prs.values().all(|p| p.state == "closed"),
        format!("{merged} merge calls; {prs:?}"),
    );
    let (merge, close) = (at(t, "PUT", "/merge", |_| true), issue_closed(t));
    v.check(
        "the issue was closed after the merge",
        matches!((merge, close), (Some(m), Some(c)) if m < c),
        format!("merge {merge:?}, close {close:?}"),
    );
    let files = cli::git(
        &bare,
        &[
            "diff",
            "--name-only",
            "--diff-filter=A",
            &main_before,
            "main",
        ],
    )
    .1;
    let greets = files.lines().any(|f| {
        let text = cli::git(&bare, &["show", &format!("main:{f}")]).1;
        format!("{f} {text}").to_lowercase().contains("greet")
            || text.to_lowercase().contains("hello")
    });
    v.check("main has the new greeting file", greets, files);
    let head = prs
        .values()
        .next()
        .map(|p| p.head.clone())
        .unwrap_or_default();
    let authors = cli::git(
        &bare,
        &[
            "log",
            "--format=%an <%ae>",
            &format!("{main_before}..{head}"),
        ],
    )
    .1;
    v.check(
        "every commit of the work branch is by the author the person named",
        !authors.is_empty() && authors.lines().all(|a| a == AUTHOR),
        authors,
    );
    let done = task(t).await;
    v.check(
        "the task is done and holds its report",
        done["status"] == "done" && done["report"]["state"] == "done",
        done.to_string(),
    );
    let left = gpu::started_left(t).await;
    v.check(
        "no agent the lead started is left",
        left.is_empty(),
        format!("{left:?}"),
    );
    let trees = worktrees(&clone);
    v.check(
        "no worktree is left",
        trees.is_empty(),
        format!("{trees:?}"),
    );
    println!(
        "  tokens: {} in, {} out, {} requests (cost.json on stop)",
        tot["input_tokens"], tot["output_tokens"], tot["requests"]
    );
    let code = t.team_mut().stop().await;
    v.check(
        "the team stopped on SIGTERM and drained",
        code == Some(0),
        format!("exit {code:?}"),
    );
    Ok(())
}

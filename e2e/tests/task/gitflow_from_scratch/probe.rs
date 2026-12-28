//! A repo with no clone yet, and a project that exists nowhere (team #499).
//!
//! The team starts with the first repo's pair. A second repo, acme/gadgets, is on the forge with
//! its first commit and has no clone on disk; a third project, `fresh`, exists nowhere. The
//! scripted lead clones acme/gadgets with a command of the worker's exec (a remote that needs no
//! key: here the bare repo's path), makes the folder for its worktrees and its pair, and takes one
//! task to a draft pull request. It starts `fresh` with `git init` and a first commit, makes its
//! git connector alone (no remote, so no github connector), and takes one task to a commit on a
//! work branch.

use fantastic_team_e2e::prelude::*;
use std::path::Path;

const BRANCH: &str = "team/gadgets-1";
const FRESH_BRANCH: &str = "team/fresh-1";

fantastic_team_e2e::probe!("gitflow_from_scratch", body);

/// The trimmed output of the lib's `git <args>` in `cwd`; None when `cwd` is not there.
fn git(args: &[&str], cwd: &Path) -> Option<String> {
    cwd.is_dir()
        .then(|| cli::git(cwd, args).1.trim().to_string())
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let work = t.run_dir.join("work");
    cli::boot(t).await?;
    // the person's part: the second repo on the forge with its first commit. Its seeding clone
    // is outside the team's folder and removed: the work folder holds no clone of it
    let second = forge::make_bare(&t.forge.root, forge::SECOND_REPO)?;
    let seed = t.scratch("seed")?;
    forge::seed_clone(&second, &seed.join(forge::SECOND_NAME))?;
    std::fs::remove_dir_all(&seed)?;
    let second_main = git(&["rev-parse", "main"], &second);
    let clone = work.join(forge::SECOND_NAME);
    let fresh = work.join("fresh");
    v.check(
        "before the lead starts, the work folder holds neither repository",
        !clone.exists() && !fresh.exists(),
        "",
    );
    let before = cli::ids(t.team()).await;
    let played = cli::hand_over(
        t,
        "Do the task acme/gadgets#1 with one worker: add NOTES.md to acme/gadgets, which has no clone here yet. Then start a new project `fresh` with a PLAN.md; commits by Team Bot <team-bot@example.invalid>.",
        180.0,
        None,
        None,
    )
    .await;
    let m = t.model().clone();
    v.check(
        "the scripted model played every turn, none past the end",
        played && m.consumed(),
        format!("served {} of {}", m.served(), m.turn_count()),
    );
    let team = t.team();
    let seen = log_calls(&team.log());
    let wanted = [
        ("worker_exec", "run"),
        ("kernel_state", "create_agent"),
        ("kernel_state", "create_agent"),
        ("git_gadgets", "worktree_add"),
        ("github_gadgets", "push"),
        ("github_gadgets", "pr_create"),
        ("worker_exec", "run"),
        ("kernel_state", "create_agent"),
        ("git_fresh", "worktree_add"),
        ("git_fresh", "status"),
        ("git_fresh", "worktree_remove"),
    ];
    v.check(
        "the rows show the calls in order",
        team::in_order(&seen, &wanted),
        format!("{:?}", &seen[seen.len().saturating_sub(40)..]),
    );
    // both repositories were made by the team's calls
    v.check(
        "the clone of the second repo is in the work folder, at the forge's main",
        second_main.is_some() && git(&["rev-parse", "main"], &clone) == second_main,
        "",
    );
    v.check(
        "the new repository is in the work folder, its first commit by the author the person named",
        git(
            &["log", "--reverse", "--format=%an <%ae> %s", "main"],
            &fresh,
        )
        .is_some_and(|s| s == "Team Bot <team-bot@example.invalid> Start fresh"),
        git(&["log", "--format=%an <%ae> %s", "main"], &fresh).unwrap_or_default(),
    );
    // the connectors the lead made: two git, one github
    let tree = cli::tree(team).await;
    let made: Vec<(&String, &str)> = tree
        .iter()
        .filter(|(id, _)| !before.contains_key(*id))
        .filter(|(_, (h, _))| h == "team_git.tools" || h == "team_github.tools")
        .map(|(id, (h, _))| (id, h.as_str()))
        .collect();
    let parent = |id: &str| tree.get(id).map(|(_, p)| p.clone()).unwrap_or_default();
    v.check(
        "the lead made two git connectors and one github connector, under itself",
        made.len() == 3
            && made.iter().filter(|(_, h)| *h == "team_git.tools").count() == 2
            && ["git_gadgets", "github_gadgets", "git_fresh"]
                .iter()
                .all(|id| parent(id) == "lead"),
        format!("{made:?}"),
    );
    let agents = team.agents().await;
    let rec = |id: &str| agents.get(id).cloned().unwrap_or_default();
    let gf = rec("git_fresh");
    v.check(
        "the new repository's git connector is on it, its remote a name with no address",
        gf["repo_dir"] == fresh.display().to_string() && gf["remote"] == "origin",
        gf.to_string(),
    );
    // the first: a branch on the forge and one draft pull request
    let on_forge = git(&["rev-parse", BRANCH], &second).unwrap_or_default();
    v.check(
        "the work branch reached the second repo on the forge at the clone's commit",
        !on_forge.is_empty() && Some(on_forge) == git(&["rev-parse", BRANCH], &clone),
        "",
    );
    v.check(
        "it holds the worker's file, and the forge's main is untouched",
        git(&["show", &format!("{BRANCH}:NOTES.md")], &clone)
            .is_some_and(|s| s == "notes for gadgets")
            && git(&["rev-parse", "main"], &second) == second_main,
        "",
    );
    let pulls = t.forge.pulls_of(forge::SECOND_REPO);
    v.check(
        "the second repo got exactly one POST /pulls, a draft from the work branch to main",
        pulls.len() == 1
            && pulls.first().is_some_and(|(_, b)| {
                b["draft"] == true && b["head"] == BRANCH && b["base"] == "main"
            }),
        format!("{}", pulls.len()),
    );
    // the new one: a commit on a work branch, and nothing that needs a remote
    v.check(
        "the new repository's work branch holds the worker's file",
        git(&["show", &format!("{FRESH_BRANCH}:PLAN.md")], &fresh)
            .is_some_and(|s| s == "plan for fresh"),
        "",
    );
    let author = git(&["log", "-1", "--format=%an %s", FRESH_BRANCH], &fresh).unwrap_or_default();
    v.check(
        "the worker's commit there carries the author on the lead's git connector",
        author == "Team Bot Add PLAN.md (fresh-plan)",
        &author,
    );
    let remote: Vec<&(String, String)> = seen
        .iter()
        .filter(|(to, verb)| to == "git_fresh" && (verb == "fetch" || verb == "push"))
        .collect();
    v.check(
        "no `fetch` and no `push` went to the new repository's connector",
        remote.is_empty(),
        format!("{remote:?}"),
    );
    v.check(
        "the new repository has no remote",
        git(&["remote"], &fresh).is_some_and(|s| s.is_empty()),
        "",
    );
    let config =
        |repo: &Path| std::fs::read_to_string(repo.join(".git").join("config")).unwrap_or_default();
    let (c1, c2) = (config(&clone), config(&fresh));
    v.check(
        "neither clone's config holds the forge's token",
        !c1.is_empty()
            && !c2.is_empty()
            && !c1.contains(&t.forge.token)
            && !c2.contains(&t.forge.token),
        "",
    );
    v.check(
        "both workers are deleted and both worktrees removed",
        !tree.contains_key("w_gadgets")
            && !tree.contains_key("w_fresh")
            && !work
                .join("wt")
                .join(forge::SECOND_NAME)
                .join("issue-1")
                .exists()
            && !work.join("wt").join("fresh").join("plan").exists(),
        format!("{:?}", tree.keys().collect::<Vec<_>>()),
    );
    let code = t.team_mut().stop().await;
    v.check(
        "the team stopped on SIGTERM and drained",
        code == Some(0),
        format!("exit {code:?}"),
    );
    Ok(())
}

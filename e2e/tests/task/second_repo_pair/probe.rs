//! A second repo gets its own git and github pair, made by the lead (team #414).
//!
//! The team starts with the first repo's pair (`git` and `github` on acme/widgets). The person
//! has put a clone of a second repo, acme/gadgets, and a folder for its worktrees in the team's
//! work folder. The scripted lead
//! makes that repo's pair under itself with `create_agent` (the lines the github connector needs
//! set inside the create call), opens a worktree on the new git connector, starts a worker that
//! commits there, then pushes and opens the draft pull request through the new github connector.

use fantastic_team_e2e::prelude::*;
use std::path::Path;
use std::process::Command;

const BRANCH: &str = "team/gadgets-1";
const TITLE: &str = "Add notes";
const BODY: &str = "Adds NOTES.md, made by a worker on the acme/gadgets pair.";
const WORKER: &str = "w_gadgets";

fantastic_team_e2e::probe!("second_repo_pair", body);

/// `git <args>` in `cwd` with no user config; None when `cwd` is not there.
fn git(args: &[&str], cwd: &Path) -> Option<String> {
    if !cwd.is_dir() {
        return None;
    }
    let o = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .env("PATH", fantastic_team_e2e::path_var())
        .env("HOME", "/nonexistent")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let work = t.run_dir.join("work");
    let first = t.forge.bare();
    let first_main = git(&["rev-parse", "main"], &first);
    cli::boot(t, Boot::default()).await?;
    // the person's part: the second repo on the forge, its clone and its worktrees folder in the
    // team's work folder (the git connector refuses a `workspace_root` that does not exist)
    let second = forge::make_bare(&t.forge.root, forge::SECOND_REPO)?;
    let clone = work.join(forge::SECOND_NAME);
    forge::seed_clone(&second, &clone)?;
    std::fs::create_dir_all(work.join("wt").join(forge::SECOND_NAME))?;
    let second_main = git(&["rev-parse", "main"], &second);
    let played = cli::hand_over(
        t,
        "Do the task acme/gadgets#1 with one worker: add NOTES.md to acme/gadgets. Its clone is work/gadgets.",
        120.0,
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
        ("kernel_state", "create_agent"),
        ("kernel_state", "create_agent"),
        ("git_gadgets", "worktree_add"),
        ("bundles", "create"),
        ("worker_files", "write"),
        ("worker_exec", "run"),
        ("github_gadgets", "push"),
        ("github_gadgets", "pr_create"),
        ("git_gadgets", "worktree_remove"),
        ("kernel_state", "delete_agent"),
    ];
    v.check(
        "the rows show the calls in order",
        team::in_order(&seen, &wanted),
        format!("{:?}", &seen[seen.len().saturating_sub(40)..]),
    );
    // the new pair, under the lead, beside the first repo's pair
    let tree = cli::tree(team).await;
    let parent = |id: &str| tree.get(id).map(|(_, p)| p.clone()).unwrap_or_default();
    v.check(
        "both connectors of the new pair sit under the lead",
        parent("git_gadgets") == "lead" && parent("github_gadgets") == "lead",
        format!("{:?}", tree.keys().collect::<Vec<_>>()),
    );
    let agents = team.agents().await;
    let rec = |id: &str| agents.get(id).cloned().unwrap_or_default();
    let g = rec("git_gadgets");
    v.check(
        "the new git connector holds the second repo's clone",
        g["handler_module"] == "team_git.tools"
            && g["repo_dir"] == clone.display().to_string()
            && g["remote"] == format!("{}/{}.git", t.forge.url(), forge::SECOND_REPO),
        g.to_string(),
    );
    let gh = rec("github_gadgets");
    v.check(
        "the new github connector names the second repo only and pushes through the new git connector",
        gh["handler_module"] == "team_github.tools"
            && gh["repos"] == json!([forge::SECOND_REPO])
            && gh["git"] == "git_gadgets",
        gh.to_string(),
    );
    let gh1 = rec("github");
    v.check(
        "the first repo's pair is unchanged",
        gh1["repos"] == json!([forge::REPO]) && gh1["git"] == "git",
        gh1.to_string(),
    );
    v.check(
        "the worker is deleted once its task is done",
        !tree.contains_key(WORKER),
        format!("{:?}", tree.keys().collect::<Vec<_>>()),
    );
    // the work: on the second repo, by the worker, and nowhere else
    let wt = work.join("wt").join(forge::SECOND_NAME).join("issue-1");
    v.check(
        "the worktree is removed after the pull request",
        !wt.exists(),
        wt.display().to_string(),
    );
    v.check(
        "the work branch of the second clone holds the worker's file",
        git(&["show", &format!("{BRANCH}:NOTES.md")], &clone)
            .is_some_and(|s| s == "notes for gadgets"),
        "",
    );
    v.check(
        "the worktree started from the second repo's own main",
        git(&["show", &format!("{BRANCH}:README.md")], &clone)
            .is_some_and(|s| s == format!("# {}", forge::SECOND_NAME)),
        "",
    );
    let author = git(&["log", "-1", "--format=%an %s", BRANCH], &clone).unwrap_or_default();
    v.check(
        "the commit is the worker's",
        author == "Worker Add NOTES.md (acme/gadgets#1)",
        &author,
    );
    let on_forge = git(&["rev-parse", BRANCH], &second).unwrap_or_default();
    v.check(
        "the work branch reached the second repo on the forge at that commit",
        !on_forge.is_empty() && Some(on_forge) == git(&["rev-parse", BRANCH], &clone),
        "",
    );
    v.check(
        "the second repo's main is untouched",
        second_main.is_some() && git(&["rev-parse", "main"], &second) == second_main,
        "",
    );
    v.check(
        "the first repo got no branch and its main is untouched",
        git(&["rev-parse", "--verify", "-q", BRANCH], &first).is_some_and(|s| s.is_empty())
            && first_main.is_some()
            && git(&["rev-parse", "main"], &first) == first_main,
        "",
    );
    let gitreqs: Vec<_> = t
        .forge
        .requests()
        .into_iter()
        .filter(|r| r.path.starts_with(&format!("/{}.git/", forge::SECOND_REPO)))
        .collect();
    v.check(
        "every git request to the second repo that got through carried the minted token",
        gitreqs.iter().any(|r| r.authorized == Some(true))
            && gitreqs
                .iter()
                .all(|r| r.authorized == Some(true) || !r.headers.contains_key("authorization")),
        "",
    );
    v.check(
        "no pull request went to the first repo",
        t.forge.pulls().is_empty(),
        "",
    );
    let pulls = t.forge.pulls_of(forge::SECOND_REPO);
    v.check(
        "the second repo got exactly one POST /pulls",
        pulls.len() == 1,
        "",
    );
    if let Some((rec, b)) = pulls.first() {
        v.check("it is a draft", b["draft"] == true, "");
        v.check(
            "head is the work branch, base is main",
            b["head"] == BRANCH && b["base"] == "main",
            b.to_string(),
        );
        v.check(
            "title and body are the lead's",
            b["title"] == TITLE && b["body"].as_str().unwrap_or("").starts_with(BODY),
            b.to_string(),
        );
        v.check(
            "it carried the minted installation token",
            rec.header("authorization").ends_with(&t.forge.token),
            "",
        );
    }
    let code = t.team_mut().stop().await;
    v.check(
        "the team stopped on SIGTERM and drained",
        matches!(code, Some(0 | -15)),
        format!("exit {code:?}"),
    );
    Ok(())
}

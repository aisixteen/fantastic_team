//! gpu_cli_ssh/git_credentials: `cli_ssh/git_credentials` on a real model (#253). The same start;
//! the lead is told the three messages in plain words and answers `done` to each. Outcomes only:
//! the git server's refs, the box holding no credential, the connector's record, the refusals
//! the probe can provoke itself. Run by hand.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::ssh::{self, BoxRun};
use std::collections::BTreeMap;
use std::process::Command;

fantastic_team_e2e::probe!("git_credentials", body);

fn server_refs(t: &TeamCtx) -> BTreeMap<String, String> {
    let o = Command::new("git").arg("-C").arg(ssh::bare(t)).args(["for-each-ref", "--format=%(objectname) %(refname:short)", "refs/heads"]).output();
    o.map(|o| String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| l.split_once(' ').map(|(a, b)| (b.to_string(), a.to_string()))).collect()).unwrap_or_default()
}

fn server_git(t: &TeamCtx, args: &[&str]) -> String {
    Command::new("git").arg("-C").arg(ssh::bare(t)).args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default()
}

/// The three messages, with this run's paths and values.
fn words(t: &TeamCtx, b: &BoxRun) -> [String; 3] {
    let (cfg, url, run) = (b.config(), fantastic_team_e2e::remote::gateway_url(&ssh::git_url(t)), t.run_dir.display().to_string());
    let line = format!("{{\"{}\": {{\"call\": [\"get\"]}}}}", ssh::GIT_STORE);
    let git = ssh::GIT;
    let wiring = format!(
        "THE BOX. A clean Linux box you reach with ssh only: `ssh -F {cfg} box '<command>'`. It has git and python3 and nothing else: no agent, no model, no key, and NO credential for the git server. A command for the box goes through the exec agent `{EXEC}` (`run`) as the command `ssh` with the args `[\"-F\", \"{cfg}\", \"box\", \"<command>\"]`. The github connector `{git}`, an agent you make here, alone holds the way to the git server's credential (its store `{}`); you and the box have none, so never look for a token and never put one anywhere. ",
        ssh::GIT_STORE
    );
    let one = format!(
        "{wiring}Set up first: on the box run `git init -q -b main repo && git -C repo remote add origin {url}`; make the connector here: `create_agent` on `kernel_state` with `parent_id` `lead`, `id` `{git}`, `handler_module` `team_github.tools`, `repos` `[\"{REPO}\"]`, `api_url` `{}`, `app` `{{\"credentials\": {{\"store\": \"{}\", \"ref\": \"{}\"}}}}` and `can` `{line}` (the line on the store it reads its token from). Then end your run with the `done` call.",
        t.forge.url(),
        ssh::GIT_STORE,
        ssh::GIT_REF
    );
    let two = format!(
        "{}Fix muler.py on the box; every git step against the git server goes through the connector `{git}`. In this order: `fetch` on `{git}` (`path` `{run}/repo`); `git -C {run}/repo worktree add --no-track -b work/muler {run}/wt/muler origin/main` through `{EXEC}`; push that branch to the box over ssh through `{EXEC}` (command `git`, args `[\"-C\", \"{run}/wt/muler\", \"-c\", \"core.sshCommand=ssh -F {cfg}\", \"push\", \"-q\", \"box:repo\", \"work/muler\"]`); on the box, in `repo`: check out `work/muler`, fix muler.py, run `python3 test_calc.py`, and commit with `git -c user.name='Remote Worker' -c user.email=remote@example.invalid commit -a -m 'Fix mul'`; pull the commit back into the worktree over ssh (the same `core.sshCommand`, `pull -q --ff-only box:repo work/muler`); then `fetch` (`path` `{run}/repo`) and `push` on `{git}` (`path` `{run}/wt/muler`, `branch` `work/muler`). The box runs git and python3 only. End your run with the `done` call.",
        gpu::BROKEN
    );
    let three = format!(
        "{wiring}Check the grants. Make the branch with `git branch work/revoked origin/main` through `{EXEC}`. Revoke the connector's line on the store: `update_agent` on `kernel` with `id` `{git}` and `can` `{{\"lead\": {{\"call\": [\"send\"]}}}}`; then `push` on `{git}` (`path` `{run}/wt/muler`, `branch` `work/revoked`): it must be refused, naming the store; do not work around the refusal. Give the line back (the same call with `can` `{line}`) and push the same again: it lands. Then try a push from the box itself, through ssh: `cd repo && GIT_TERMINAL_PROMPT=0 git push origin work/muler:work/closed`; it must fail, the box has no credential. Delete the connector `{git}` (`delete_agent` on `kernel`, `keep_memory` true). End your run with the `done` call."
    );
    [one, two, three]
}

#[allow(clippy::too_many_lines)]
async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    if let Some(why) = ssh::why_not() {
        return Err(format!("SKIP: {why}").into());
    }
    let token = t.forge.token.clone();
    let mut b = BoxRun::start(t, "box", false).await?;
    cli::start(t, Start { env: vec![(ssh::GIT_ENV.into(), token.clone())], ..Start::default() }).await?;
    let before = cli::ids(t.team()).await;
    b.publish(t)?;
    let start = server_refs(t);
    let seen = t.forge.requests().len();
    let [one, two, three] = words(t, &b);

    let store = t.team().result(ssh::GIT_STORE, json!({"type": "list"})).await["refs"].as_array().cloned().unwrap_or_default();
    v.check(
        "1: the store here holds the git server's token as one ref, bound to the server's host",
        store.iter().map(|r| (r["ref"].clone(), r["host"].clone())).collect::<Vec<_>>() == vec![(json!(ssh::GIT_REF), json!(t.forge.host()))],
        format!("{store:?}"),
    );
    let (files, env) = b.holding(&token);
    let config = b.box_out("cat ~/.gitconfig 2>/dev/null");
    v.check("1: the box holds no credential at start (no git config, the token in no file and not in its environment)", files.is_empty() && !env && config.trim().is_empty(), format!("files {files:?} env {env} config {config:?}"));

    let mut w = gpu::play_text(t, v, LEAD, &one, "2: message 1, ").await;
    let box_repo = b.box_out("git -C repo remote get-url origin 2>/dev/null");
    v.check("2: the box's repository is there, the git server as its `origin`", !box_repo.trim().is_empty(), format!("{box_repo:?}"));
    gpu::play_text(t, v, LEAD, &two, "3: message 2, ").await;
    let g = t.team().disk_records().remove(ssh::GIT).unwrap_or_default();
    v.check(
        "3: the connector here is a `team_github` agent whose credentials name this host's store and the ref: a name and a ref, no value",
        g["handler_module"] == "team_github.tools" && g["app"]["credentials"] == json!({"store": ssh::GIT_STORE, "ref": ssh::GIT_REF}),
        cut(&g.to_string(), 300),
    );
    let refs = server_refs(t);
    let top = refs.get(ssh::BRANCH).cloned().unwrap_or_default();
    let fixed = if top.is_empty() { String::new() } else { server_git(t, &["show", &format!("{top}:muler.py")]) };
    v.check(
        "3: the push landed on the git server: a branch work/muler, one commit on top of main (muler.py fixed, the author the box's worker), main untouched",
        refs.contains_key("main")
            && refs.get("main") == start.get("main")
            && !top.is_empty()
            && server_git(t, &["rev-parse", &format!("{top}^")]).trim() == start.get("main").map_or("", String::as_str)
            && fixed.contains("a * b")
            && server_git(t, &["log", "-1", "--format=%an <%ae>", &top]).trim() == format!("{} <{}>", ssh::AUTHOR.0, ssh::AUTHOR.1),
        format!("{refs:?} {fixed:?}"),
    );
    gpu::play_text(t, v, LEAD, &three, "4: message 3, ").await;
    let refs = server_refs(t);
    v.check(
        "5: the server holds the pushed branches only: work/muler and work/revoked (after the grant came back), not work/closed (the box's own push)",
        refs.contains_key(ssh::BRANCH) && refs.contains_key(ssh::REVOKED) && !refs.contains_key("work/closed") && refs.len() == 3,
        format!("{refs:?}"),
    );
    // the refusal the probe provokes itself: the box has no credential for the git server
    let pushed = b.box_out("cd repo && GIT_TERMINAL_PROMPT=0 git push origin HEAD:refs/heads/probe_push 2>&1");
    v.check(
        "5: a push by the box itself fails (a clear refusal), and the server's refs are as they were",
        pushed.contains("terminal prompts disabled") && server_refs(t) == refs,
        cut(&pushed, 300),
    );
    let reqs = t.forge.requests();
    let authed: Vec<_> = reqs[seen.min(reqs.len())..].iter().filter(|r| r.path.starts_with(&format!("/{REPO}.git/")) && r.authorized == Some(true)).collect();
    let pushes = authed.iter().filter(|r| r.path.ends_with("/git-receive-pack")).count();
    v.check(
        "5: the git server saw at least two authorized pushes (work/muler, work/revoked) and outside its git endpoint the token came only with the pushes' question for the default branch",
        pushes >= 2 && ssh::asked_with_token(t).iter().all(|q| *q == format!("GET /repos/{REPO}")),
        format!("{} authorized, {pushes} push(es)", authed.len()),
    );
    let refused = w.rows.iter().filter(|r| r.to_string().contains(ssh::GIT_STORE) && r.to_string().contains("error")).count();
    println!("  report: {refused} row(s) of the lead name the store with an error (refusals, not asserted)");
    let now = cli::ids(t.team()).await;
    v.check("the records here are the ones it started with (the connector deleted)", now == before, format!("{:?} vs {:?}", now.keys(), before.keys()));
    b.end(t, v, "", false, false).await;
    let (files, env) = b.holding(&token);
    let config = b.box_out("cat ~/.gitconfig 2>/dev/null");
    v.check("the box holds no credential at the end (no git config, the token in no file and not in its environment)", files.is_empty() && !env && config.trim().is_empty(), format!("files {files:?} env {env} config {config:?}"));
    gpu::lead_on_default(t, v, "").await;
    gpu::check_key_not_on_disk(t, v);
    w.refresh(t.team()).await;
    gpu::report(t, Some(&mut w)).await;
    t.team_mut().stop().await;
    b.removed(v, "");
    Ok(())
}

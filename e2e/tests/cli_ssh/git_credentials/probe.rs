//! cli_ssh/git_credentials (#253): the box never holds the git server's token. The github
//! connector runs HERE, its credentials naming this host's store (its ref added by the setup),
//! read per operation; the box does the work and its commit comes back over ssh. One lead, three
//! messages: 1 the box's repository and the connector, made with its line on the store; 2 fetch,
//! worktree, the work on the box (pushed there and pulled back over ssh), fetch, push; 3 the
//! store's line revoked (a push refused), given back (the push lands), and the box's own push to
//! the git server refused (it has no credential).

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::ssh::{self, BoxRun};
use std::collections::BTreeMap;
use std::process::Command;

const SETUP: &str = "Set up the box's repository and make the repo's github connector here, with the line on our store it reads its token from.";
const TASK: &str = "Fix muler.py on the box: a work branch from what the connector fetched, the work done there, its commit brought back and pushed by the connector.";
const CLOSE: &str = "Check the grants: push again with the store's grant revoked and given back, try a push from the box itself, then delete the connector.";

fantastic_team_e2e::probe!("git_credentials", body);

fn server_refs(t: &TeamCtx) -> BTreeMap<String, String> {
    let o = Command::new("git").arg("-C").arg(ssh::bare(t)).args(["for-each-ref", "--format=%(objectname) %(refname:short)", "refs/heads"]).output();
    o.map(|o| String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| l.split_once(' ').map(|(a, b)| (b.to_string(), a.to_string()))).collect()).unwrap_or_default()
}

fn server_git(t: &TeamCtx, args: &[&str]) -> String {
    Command::new("git").arg("-C").arg(ssh::bare(t)).args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default()
}

fn count(replies: &[String], text: &str) -> usize {
    replies.iter().filter(|r| r.contains(text)).count()
}

/// The lead's replies of the connector, every verb.
fn git_replies(t: &TeamCtx) -> Vec<String> {
    ["fetch", "push"].iter().flat_map(|verb| ssh::replies(t, "main", &format!("{} {verb}", ssh::GIT))).collect()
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
    b.bind(t, &[])?;
    // the phases: setup is the lead's turns up to its first `done`, work up to its second
    let script = t.model().script();
    let dones: Vec<usize> = script.iter().enumerate().filter(|(_, x)| x.get("calls").is_none()).map(|(i, _)| i + 1).collect();
    let (setup, work) = (dones.first().copied().unwrap_or(0), dones.get(1).copied().unwrap_or(0));

    let store = t.team().result(ssh::GIT_STORE, json!({"type": "list"})).await["refs"].as_array().cloned().unwrap_or_default();
    v.check(
        "1: the store here holds the git server's token as one ref, bound to the server's host",
        store.iter().map(|r| (r["ref"].clone(), r["host"].clone())).collect::<Vec<_>>() == vec![(json!(ssh::GIT_REF), json!(t.forge.host()))],
        format!("{store:?}"),
    );
    let (files, env) = b.holding(&token);
    let config = b.box_out("cat ~/.gitconfig 2>/dev/null");
    v.check("1: the box holds no credential at start (no git config, the token in no file and not in its environment)", files.is_empty() && !env && config.trim().is_empty(), format!("files {files:?} env {env} config {config:?}"));
    let ok = ssh::hand(t, LEAD, SETUP, Some(setup), 240.0).await;
    v.check("2: the scripted lead played message 1 (the box's repository, the connector here made with its line on the store)", ok, format!("served {} of {setup}", t.model().served()));
    let ok = ssh::hand(t, LEAD, TASK, Some(work), 240.0).await;
    v.check("3: the scripted lead played message 2 (fetch, worktree, the work on the box, its commit brought back, fetch, push)", ok, format!("served {} of {work}", t.model().served()));
    // the record on disk, not the agent's reflect: its reflect says only whether it holds credentials
    let g = t.team().disk_records().remove(ssh::GIT).unwrap_or_default();
    v.check(
        "3: the connector here is a `team_github` agent whose credentials name this host's store and the ref: a name and a ref, no value",
        g["handler_module"] == "team_github.tools" && g["app"]["credentials"] == json!({"store": ssh::GIT_STORE, "ref": ssh::GIT_REF}),
        cut(&g.to_string(), 300),
    );
    let replies = git_replies(t);
    for (what, want, times) in [("fetch (twice)", "\"fetched\":true", 2), ("push", "\"pushed\":true", 1)] {
        v.check(format!("3: the connector's `{what}` answered"), count(&replies, want) == times, format!("{:?}", replies.iter().map(|r| cut(r, 160)).collect::<Vec<_>>()));
    }
    let opened = ssh::exec_runs(t, "main").into_iter().find(|(a, _)| a.to_string().contains("worktree add")).map(|(_, r)| r).unwrap_or_default();
    v.check("3: the worktree on the fetched main was opened with plain git", opened.contains("\"exit_code\":0"), cut(&opened, 300));
    // message 2's box work: the runs that reach the box (`ssh`, or git over ssh to `box:repo`),
    // without message 1's `git init` there and message 3's refused push from there
    let runs: Vec<String> = ssh::exec_runs(t, "main")
        .into_iter()
        .filter(|(a, _)| {
            let line = a.to_string();
            (a["command"] == "ssh" || line.contains("box:repo")) && !line.contains("git init") && !line.contains("push origin")
        })
        .map(|(_, r)| r)
        .collect();
    v.check(
        "3: the work ran on the box and came back over ssh (the push to the box, checkout, fix, commit, the pull back: each exit 0)",
        runs.len() == 5 && runs.iter().all(|r| r.contains("\"exit_code\":0")),
        format!("{:?}", runs.iter().map(|r| cut(r, 160)).collect::<Vec<_>>()),
    );
    let refs = server_refs(t);
    let top = refs.get(ssh::BRANCH).cloned().unwrap_or_default();
    let files = if top.is_empty() { String::new() } else { server_git(t, &["show", &format!("{top}:muler.py")]) };
    v.check(
        "3: the push landed on the git server: a branch work/muler, one commit on top of main (muler.py fixed, the author the box's worker), main untouched",
        refs.keys().map(String::as_str).collect::<Vec<_>>() == ["main", ssh::BRANCH]
            && refs.get("main") == start.get("main")
            && server_git(t, &["rev-parse", &format!("{top}^")]).trim() == start.get("main").map_or("", String::as_str)
            && files.contains("a * b")
            && server_git(t, &["log", "-1", "--format=%an <%ae>", &top]).trim() == format!("{} <{}>", ssh::AUTHOR.0, ssh::AUTHOR.1),
        format!("{refs:?} {files:?}"),
    );
    let reqs = t.forge.requests();
    let authed: Vec<_> = reqs[seen.min(reqs.len())..].iter().filter(|r| r.path.starts_with(&format!("/{REPO}.git/")) && r.authorized == Some(true)).collect();
    let pushes = authed.iter().filter(|r| r.path.ends_with("/git-receive-pack")).count();
    v.check(
        "3: the token reached the git server only as git sends it (the connector's fetches and the push) and in the push's one question for the repo's default branch",
        pushes == 1 && authed.len() >= 4 && ssh::asked_with_token(t) == vec![format!("GET /repos/{REPO}")],
        format!("{} authorized, {pushes} push(es)", authed.len()),
    );
    let ok = ssh::hand(t, LEAD, CLOSE, None, 240.0).await;
    let m = t.model().clone();
    v.check("5: the scripted lead played message 3 (grant revoked, push refused, grant back, push; the box's own push refused)", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let pushed = ssh::replies(t, "main", &format!("{} push", ssh::GIT));
    let refused: Vec<&String> = pushed.iter().filter(|r| r.contains("\"error\"") && r.contains(ssh::GIT_STORE)).collect();
    v.check(
        "5: with the store's grant revoked a push is refused, naming the store and the ref",
        refused.len() == 1 && refused[0].contains(&format!("credential `{}` in `{}`", ssh::GIT_REF, ssh::GIT_STORE)) && !refused[0].contains("\"branch\""),
        cut(&format!("{refused:?}"), 400),
    );
    v.check(
        "5: the grant given back, the same push goes through",
        count(&pushed, &format!("\"branch\":\"{}\"", ssh::REVOKED)) == 1 && count(&pushed, "\"pushed\":true") == 2,
        format!("{:?}", pushed.iter().rev().take(4).map(|r| cut(r, 100)).collect::<Vec<_>>()),
    );
    v.check(
        "5: a push by the box itself fails: it holds no credential for the git server (a clear refusal)",
        ssh::came_back(t, None, "terminal prompts disabled", &format!("{EXEC} run")),
        "",
    );
    let refs = server_refs(t);
    v.check(
        "5: the server holds the pushed branches only: work/muler, work/revoked (after the grant came back), not work/closed",
        refs.keys().map(String::as_str).collect::<Vec<_>>() == ["main", ssh::BRANCH, ssh::REVOKED],
        format!("{refs:?}"),
    );
    // the team's own GitHub agent reads the same store for its verbs: only this connector's reads count
    let by = format!(" {} call get by {}", ssh::GIT_STORE, ssh::GIT);
    let gets: Vec<String> = t.team().log().lines().filter(|l| l.trim_end().ends_with(&by)).map(str::to_string).collect();
    v.check("5: the store was asked once per operation that reached it: 2 fetches and 2 pushes (the refused ones never read it)", gets.len() == 4, format!("{gets:?}"));
    let reqs = t.forge.requests();
    let pushes = reqs[seen.min(reqs.len())..].iter().filter(|r| r.path.ends_with("/git-receive-pack") && r.authorized == Some(true)).count();
    v.check("5: the git server saw two authorized pushes, none for the refused ones", pushes == 2, pushes.to_string());
    v.check("the scripted model played exactly its turns, none past the end", m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let now = cli::ids(t.team()).await;
    v.check("the records here are the ones it started with (the connector deleted)", now == before, format!("{:?} vs {:?}", now.keys(), before.keys()));
    b.end(t, v, "", false, false).await;
    let (files, env) = b.holding(&token);
    let config = b.box_out("cat ~/.gitconfig 2>/dev/null");
    v.check("the box holds no credential at the end (no git config, the token in no file and not in its environment)", files.is_empty() && !env && config.trim().is_empty(), format!("files {files:?} env {env} config {config:?}"));
    t.team_mut().stop().await;
    b.removed(v, "");
    Ok(())
}

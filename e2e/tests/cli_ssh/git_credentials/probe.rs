//! cli_ssh/git_credentials (#253): the remote box gets its git credentials through the kernel
//! bridge, from the MASTER's credential store, per operation, and stores none. One lead, three
//! messages: 1 the box, the bridge (the leg may `get` from the master's store) and a git connector
//! on the remote kernel naming that store; 2 on the remote: fetch, worktree, fix, commit, fetch,
//! push; 3 the store's line revoked, a push refused, the line given back, the push lands; the
//! bridge deleted, a push by the box's own `send` refused; the remote stopped.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::ssh::{self, BoxRun};
use std::collections::BTreeMap;
use std::process::Command;

const SETUP: &str = "Set up the remote box: the kernel, the bridge, and a git connector there that reads its token from our store.";
const TASK: &str = "Fix muler.py in the box's workspace with the git connector there: fetch, a work branch, commit, push.";
const CLOSE: &str = "Check the grants: push again with the store's grant revoked and given back, then close the remote.";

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
    b.bind(t, &[]).await?;
    let guid = t.team().guid().await?;
    // the phases: setup is the lead's turns up to its first `done`, work up to its second
    let script = t.model().script();
    let dones: Vec<usize> = script.iter().enumerate().filter(|(_, x)| x["calls"][0]["name"] == "done").map(|(i, _)| i + 1).collect();
    let (setup, work) = (dones.first().copied().unwrap_or(0), dones.get(1).copied().unwrap_or(0));

    let store = t.team().result(ssh::GIT_STORE, json!({"type": "list"})).await["refs"].as_array().cloned().unwrap_or_default();
    v.check(
        "1: the master's store holds the git server's token as one ref, bound to the server's host",
        store.iter().map(|r| (r["ref"].clone(), r["host"].clone())).collect::<Vec<_>>() == vec![(json!(ssh::GIT_REF), json!(t.forge.host()))],
        format!("{store:?}"),
    );
    v.check(
        "1: the box has no credential store at start (its fresh kernel's records hold none)",
        !b.stock_records.values().any(|a| a["handler_module"] == "credential_store.tools"),
        format!("{:?}", b.stock_records.keys()),
    );
    let ok = ssh::hand(t, LEAD, SETUP, Some(setup), 240.0).await;
    v.check("2: the scripted lead played message 1 (the box, the bridge, the git connector on the remote kernel)", ok, format!("served {} of {setup}", t.model().served()));
    let ok = ssh::hand(t, LEAD, TASK, Some(work), 240.0).await;
    v.check("3: the scripted lead played message 2 (fetch, worktree, fix, commit, fetch, push, on the remote)", ok, format!("served {} of {work}", t.model().served()));
    let remote = ssh::remote_agents(&b.remote_call(t, "kernel", json!({"type": "reflect", "tree": "ids"}), 60).await);
    let g = b.remote_call(t, ssh::GIT, json!({"type": "reflect", "tree": "none"}), 60).await;
    v.check(
        "3: the connector on the remote kernel is a `team_git` agent whose credentials name the MASTER's store (`<master guid>|git_credentials`) and the ref: a name and a ref, no value",
        g["handler_module"] == "team_git.tools" && g["credentials"] == json!({"store": format!("{guid}|{}", ssh::GIT_STORE), "ref": ssh::GIT_REF}),
        cut(&g.to_string(), 300),
    );
    let stores = b.remote_call(t, "kernel", json!({"type": "reflect", "tree": "ids", "handler_modules": ["credential_store.tools"]}), 60).await;
    let stores = [&stores, &stores["result"], &stores["result"]["result"]].into_iter().find_map(|r| r["tree"].as_array().cloned());
    v.check("3: the remote kernel has no credential store", !remote.is_empty() && stores.as_ref().is_some_and(Vec::is_empty), format!("{stores:?} of {:?}", remote.keys()));
    let replies = ssh::forward_replies(t);
    for (what, want, times) in [("fetch (twice)", "<fetched>true</fetched>", 2), ("worktree_add", "<created>true</created>", 1), ("commit", "<committed>true</committed>", 1), ("push", "<pushed>true</pushed>", 1)] {
        v.check(format!("3: remote `{what}` answered through the bridge"), count(&replies, want) == times, format!("{:?}", replies.iter().map(|r| cut(r, 160)).collect::<Vec<_>>()));
    }
    let refs = server_refs(t);
    let top = refs.get(ssh::BRANCH).cloned().unwrap_or_default();
    let files = if top.is_empty() { String::new() } else { server_git(t, &["show", &format!("{top}:muler.py")]) };
    v.check(
        "3: the push landed on the git server: a branch work/muler, one commit on top of main (muler.py fixed, the author the connector's), main untouched",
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
        "3: the token reached the git server only as git sends it: authorized requests to its git endpoint (the box's fetches and the push), and no request outside it carried an Authorization header",
        pushes == 1 && authed.len() >= 4 && !reqs.iter().any(|r| !r.path.starts_with(&format!("/{REPO}.git/")) && !r.header("authorization").is_empty()),
        format!("{} authorized, {pushes} push(es)", authed.len()),
    );
    let ok = ssh::hand(t, LEAD, CLOSE, None, 240.0).await;
    let m = t.model().clone();
    v.check("5: the scripted lead played message 2 (grant revoked, push refused, grant back, push; bridge deleted, push refused)", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let replies = ssh::forward_replies(t);
    let refused: Vec<&String> = replies.iter().filter(|r| r.contains("<error>") && r.contains(ssh::GIT_STORE)).collect();
    v.check(
        "5: with the store's grant revoked a push over the open bridge is refused, naming the store and the ref",
        refused.len() == 1 && refused[0].contains(ssh::GIT_REF) && !refused[0].contains("<branch>"),
        cut(&format!("{refused:?}"), 400),
    );
    v.check(
        "5: the grant given back, the same push goes through",
        count(&replies, &format!("<branch>{}</branch>", ssh::REVOKED)) == 1 && count(&replies, "<pushed>true</pushed>") == 2,
        format!("{:?}", replies.iter().rev().take(4).map(|r| cut(r, 100)).collect::<Vec<_>>()),
    );
    v.check(
        format!("5: with the bridge deleted, a push by the box's own `send` fails: the remote kernel has no agent `{}` to ask (a clear refusal)", ssh::GIT_STORE),
        ssh::came_back(t, None, &format!("no agent '{guid}|{}'", ssh::GIT_STORE), Some("worker_exec run")),
        "",
    );
    let refs = server_refs(t);
    v.check(
        "5: the server holds the pushed branches only: work/muler, work/revoked (after the grant came back), not work/closed",
        refs.keys().map(String::as_str).collect::<Vec<_>>() == ["main", ssh::BRANCH, ssh::REVOKED],
        format!("{refs:?}"),
    );
    let gets: Vec<String> = t.team().log().lines().filter(|l| l.ends_with(&format!("{} call get", ssh::GIT_STORE))).map(str::to_string).collect();
    v.check("5: the master's store was asked once per operation that reached it: 2 fetches and 2 pushes (the refused ones never read it)", gets.len() == 4, format!("{gets:?}"));
    let reqs = t.forge.requests();
    let pushes = reqs[seen.min(reqs.len())..].iter().filter(|r| r.path.ends_with("/git-receive-pack") && r.authorized == Some(true)).count();
    v.check("5: the git server saw two authorized pushes, none for the refused ones", pushes == 2, pushes.to_string());
    v.check("the scripted model played exactly its turns, none past the end", m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let now = cli::ids(t.team()).await;
    v.check("the master's records are the ones it started with (the bridge deleted)", now == before, format!("{:?} vs {:?}", now.keys(), before.keys()));
    let recs = b.end(t, v, &[ssh::GIT], "", false, &[], false).await;
    let gr = recs.get(ssh::GIT).cloned().unwrap_or(json!({}));
    v.check(
        "remote: the git connector's record is the only trace of the credential: store and ref, never a value",
        gr["credentials"] == json!({"store": format!("{guid}|{}", ssh::GIT_STORE), "ref": ssh::GIT_REF}) && !recs.values().any(|a| a["handler_module"] == "credential_store.tools"),
        cut(&gr.to_string(), 300),
    );
    t.team_mut().stop().await;
    b.removed(v, "");
    Ok(())
}

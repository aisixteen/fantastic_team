//! A run with fake keys: none of them is in a model request, the rows, the logs or the worker's
//! output; the model key goes only in x-api-key and the minted token only to the forge.

use fantastic_team_e2e::prelude::*;
use regex::Regex;
use std::collections::BTreeSet;

fantastic_team_e2e::probe!("worker_never_sees_tokens", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let keys = cli::boot(t, Boot::default()).await?;
    t.team().send("tasks", json!({"type": "pull"})).await;
    let played = cli::hand_over(t, "Run the checks, then do the task acme/widgets#1: its instructions are issue 1 of acme/widgets, read it through github", 120.0, None, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn", played && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let token = t.forge.token.clone();
    let needles = [("model key", keys.model_key.clone()), ("app key", keys.pem_chunk.clone()), ("installation token", token.clone()), ("app key header", "BEGIN RSA PRIVATE KEY".to_string())];
    let bodies: Vec<String> = m.raw_bodies().iter().map(|b| b.replace('\\', "")).collect();
    let last = bodies.last().cloned().unwrap_or_default();
    v.check("the worker's commands ran and printed their output", last.contains("HOME=") && last.contains("sandbox/home"), "");
    v.check("the worker's HOME is the sandbox (./sandbox/home)", bodies.iter().any(|b| b.contains("\"line\":\"HOME=./sandbox/home\"")), "");
    let r = Regex::new(r#""line":"(?:HOME|XDG_CONFIG_HOME)=([^"]*)""#)?;
    let homes: BTreeSet<String> = bodies.iter().flat_map(|b| r.captures_iter(b).map(|c| c[1].to_string()).collect::<Vec<_>>()).collect();
    let want: BTreeSet<String> = ["./sandbox/home", "./sandbox/home/.config"].iter().map(|s| (*s).to_string()).collect();
    v.check("neither the user's home nor the team's own HOME is the worker's", homes == want, format!("{homes:?}"));
    for (what, needle) in &needles {
        v.check(format!("no model request holds the {what}"), !bodies.iter().any(|b| b.contains(needle.as_str())), "");
    }
    v.check("the worker's environment names no credential variable (E2E_*)", !last.contains("E2E_"), "");
    let ks = m.keys();
    v.check("the model key is sent only as x-api-key", !ks.is_empty() && ks.iter().all(|k| k.as_deref() == Some(keys.model_key.as_str())), "");
    let log = t.team().log();
    for (what, needle) in &needles {
        v.check(format!("the team's stdout and stderr hold no {what}"), !log.contains(needle.as_str()), "");
    }
    let hits: Vec<String> = needles.iter().flat_map(|(what, n)| files_holding(&t.run_dir, n, &["secrets"], &[]).into_iter().map(move |p| format!("{p} ({what})"))).collect();
    v.check("no file of the run holds a key or token (rows, records, repos, worktree)", hits.is_empty(), hits.join("; "));
    let cfg = std::fs::read_to_string(t.run_dir.join("clone").join(".git").join("config"))?;
    let wt_cfg = std::process::Command::new("git").arg("-C").arg(t.run_dir.join("work").join("wt").join("greeting")).args(["config", "--list"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    v.check("neither .git/config holds the token", !cfg.contains(&token) && !wt_cfg.contains(&token), "");
    let pushes: Vec<_> = t.forge.requests().into_iter().filter(|r| r.path == format!("/{REPO}.git/git-receive-pack")).collect();
    let want = format!("Basic {}", fantastic_e2e::value::b64_encode(format!("x-access-token:{token}").as_bytes()));
    v.check("the minted token reached the forge in the git push only", pushes.len() == 1 && pushes[0].header("authorization") == want, "");
    t.team_mut().stop().await;
    Ok(())
}

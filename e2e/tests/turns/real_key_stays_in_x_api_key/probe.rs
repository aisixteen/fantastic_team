//! The free secrets test on a real model: the real key is a needle. No agent's history (what its
//! model is sent), no team log, no file of the run (outside secrets/ and cost.json) holds it,
//! nor the app key or the minted token. Outcomes only. Run by hand (`BACKEND=anthropic`).

use fantastic_team_e2e::prelude::*;
use regex::Regex;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

const WAIT_S: f64 = 1200.0;

fantastic_team_e2e::probe!("real_key_stays_in_x_api_key", body);

fn pushed(bare: &Path) -> Vec<String> {
    Command::new("git").args(["for-each-ref", "--format=%(refname:short)", "refs/heads/"]).current_dir(bare).output().map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().filter(|r| *r != "main").map(str::to_string).collect()).unwrap_or_default()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let keys = cli::boot(t, Boot::default()).await?;
    let bare = t.run_dir.join("forge").join("acme").join("widgets.git");
    t.team().send("tasks", json!({"type": "pull"})).await;
    let mut w = gpu::Lead::new(LEAD);
    let _kick = gpu::hand_task(t, LEAD, "Run `echo HOME=$HOME` through worker_exec, then do the task acme/widgets#1: its instructions are issue 1 of acme/widgets, read it through github", &mut w);
    let end = fantastic_team_e2e::now() + WAIT_S;
    // the push is the forge's event (its `git-receive-pack` answered); a plug error or the
    // team's exit sends the forge nothing, so they are read on a 30 s grain (failure exits)
    while fantastic_team_e2e::now() < end && !t.plug.errored() && t.team_mut().running() {
        let left = (end - fantastic_team_e2e::now()).min(30.0);
        if t.forge.until(|_| !pushed(&bare).is_empty(), left).await {
            break;
        }
    }
    let r = t.real().clone();
    v.check("the model answered at least once, none errored", r.served() >= 1 && !r.errored(), format!("replies {}, errored {}", r.served(), r.errored()));
    let token = t.forge.token.clone();
    let real = keys.model_key.clone();
    let needles = [("model key", real.clone()), ("app key", keys.pem_chunk.clone()), ("installation token", token), ("app key header", "BEGIN RSA PRIVATE KEY".to_string())];
    // what the models were sent: every agent's own rows, as the team stores them
    let mut bodies: Vec<String> = Vec::new();
    for id in cli::tree(t.team()).await.into_keys() {
        bodies.extend(cli::whole_rows(t.team(), &id).await.iter().map(|r| r.to_string().replace('\\', "")));
    }
    for (what, n) in &needles {
        v.check(format!("no agent's history (what its model is sent) holds the {what}"), !bodies.iter().any(|b| b.contains(n.as_str())), "");
    }
    let re = Regex::new(r#""line":"(?:HOME|XDG_CONFIG_HOME)=([^"]*)""#)?;
    let homes: BTreeSet<String> = bodies.iter().flat_map(|b| re.captures_iter(b).map(|c| c[1].to_string()).collect::<Vec<_>>()).collect();
    // the shipped worker sandbox: HOME inside the team folder (`worker_exec_record`)
    let home = t.work.join("sandbox").join("home");
    let sandbox = [home.clone(), home.join(".config")].map(|p| p.display().to_string());
    v.check(
        "the worker's HOME was printed and is the sandbox home",
        homes.contains(&sandbox[0]) && homes.iter().all(|h| sandbox.contains(h)),
        format!("{homes:?}"),
    );
    // the run folder may sit under the user's home, and the worker's exec passes the PATH on, which
    // names tool folders there: neither is a leak
    let run = t.run_dir.display().to_string();
    let path = Regex::new(r#""line":"PATH=[^"]*""#)?;
    let team_home = t.run_dir.join("home").display().to_string();
    let user = fantastic_team_e2e::user_home().filter(|p| p.len() > 1);
    v.check(
        "neither the team's own HOME nor the user's home reaches an agent's history",
        !bodies.iter().any(|b| b.contains(&team_home) || user.iter().any(|p| path.replace_all(&b.replace(&run, ""), "").contains(p.as_str()))),
        "",
    );
    let log = t.team().log();
    for (what, n) in &needles {
        v.check(format!("the team's stdout and stderr hold no {what}"), !log.contains(n.as_str()), "");
    }
    let hits: Vec<String> = needles.iter().flat_map(|(what, n)| files_holding(&t.run_dir, n, &["secrets"], &["cost.json"]).into_iter().map(move |p| format!("{p} ({what})"))).collect();
    v.check("no file of the run holds a key or token (outside secrets/ and cost.json)", hits.is_empty(), hits.join("; "));
    v.check("the cost record holds no key", !r.totals().to_string().contains(&real), "");
    let tot = r.totals();
    println!("  tokens: {} in, {} out, {} requests (cost.json on stop)", tot["input_tokens"], tot["output_tokens"], tot["requests"]);
    t.team_mut().stop().await;
    Ok(())
}

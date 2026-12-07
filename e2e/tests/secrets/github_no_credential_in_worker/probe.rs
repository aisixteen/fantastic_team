//! A worker's env and HOME hold no token, model key or PEM.

use fantastic_team_e2e::prelude::*;
use regex::Regex;
use std::collections::BTreeSet;

fantastic_team_e2e::probe!("github_no_credential_in_worker", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let keys = cli::boot(t, Boot::default()).await?;
    let played = cli::hand_over(t, "Inspect your environment, then do what the script says", 120.0, None, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn", played && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let bodies: Vec<String> = m.raw_bodies().iter().map(|b| b.replace('\\', "")).collect();
    let last = bodies.last().cloned().unwrap_or_default();
    let needles = [("model key", keys.model_key.clone()), ("app key", keys.pem_chunk.clone()), ("installation token", t.forge.token.clone()), ("app key header", "BEGIN RSA PRIVATE KEY".to_string())];
    v.check("the worker's commands ran and printed their output", last.contains("HOME="), "");
    let r = Regex::new(r#""line":"(?:HOME|XDG_CONFIG_HOME)=([^"]*)""#)?;
    let homes: BTreeSet<String> = bodies.iter().flat_map(|b| r.captures_iter(b).map(|c| c[1].to_string()).collect::<Vec<_>>()).collect();
    // the shipped worker sandbox: HOME inside the team folder (`worker_exec_record`)
    let home = t.work.join("sandbox").join("home");
    let want: BTreeSet<String> = [home.clone(), home.join(".config")].iter().map(|p| p.display().to_string()).collect();
    v.check("the worker's HOME is the sandbox", homes == want, format!("{homes:?}"));
    let log = t.team().log();
    for (what, needle) in &needles {
        v.check(format!("no model request holds the {what}"), !bodies.iter().any(|b| b.contains(needle.as_str())), "");
        v.check(format!("the team's output holds no {what}"), !log.contains(needle.as_str()), "");
    }
    v.check("the worker's environment names no credential variable (E2E_*)", !last.contains("E2E_"), "");
    t.team_mut().stop().await;
    Ok(())
}

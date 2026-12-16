//! lead_creates_two: the lead creates two workers through the bundles registry, they solve the
//! fixture (one file each), the lead deletes them. Lanes keep the one scripted plug in order: w1
//! works, then w2 (`after`), then the lead's own held turn. The steps and the outcome checks are
//! `scenarios`' (the gpu twin uses them too); the lanes are this test's own.

use fantastic_team_e2e::prelude::*;
use regex::Regex;

const TASK: &str = "Fix the failing test: have two workers do it, then delete them.";

fantastic_team_e2e::probe!("lead_creates_two", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let before = scenarios::create_two_start(t, v).await?;
    t.team().send(LEAD, json!({"type": "send", "client_id": "cli", "text": TASK})).await;
    cli::wait_served(t, 120.0, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let creates = scenarios::creates_of(t);
    v.check("the lead created 2 workers", creates.len() == 2, format!("{creates:?}"));
    scenarios::create_two_end(t, v, &before).await;
    let lanes = m.request_lanes();
    v.check("each worker asked the model (a lane of its own)", ["w1", "w2"].iter().all(|l| lanes.iter().any(|x| x == l)), format!("{lanes:?}"));
    let last = m.raw_bodies().last().cloned().unwrap_or_default();
    // the first two distinct ids (a create's ack and its end both name the child)
    let mut created: Vec<String> = Vec::new();
    for c in Regex::new(r#""id":\s*"(\w+_[0-9a-f]{6,})""#)?.captures_iter(&last.replace('\\', "")) {
        if created.len() < 2 && !created.contains(&c[1].to_string()) {
            created.push(c[1].to_string());
        }
    }
    v.check("the lead saw two minted worker ids", created.len() == 2, format!("{created:?}"));
    let tree = cli::tree(t.team()).await;
    v.check("the deleted workers are gone", !created.iter().any(|s| tree.contains_key(s)), format!("{created:?}"));
    cli::reports_reached(t, v, &["w1 done: adder.py is fixed and committed", "w2 done: muler.py is fixed and committed"], "main");
    cli::check_ins_played(t, v, &["main"]).await;
    Ok(())
}

//! cli_ssh/lead_spawns_two: the lead spawns w1 and w2 here, on the registry; w1 fixes adder.py
//! and reports; the lead sends w2 (minted) its work on the box: w2 runs every command there with
//! ssh through its host exec (pull, fix muler.py, commit, push). The lead deletes both.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::ssh::{self, BoxRun};
use regex::Regex;

const TASK: &str = "Fix the failing test: spawn two workers here, one for the box's workspace, then delete them.";

fantastic_team_e2e::probe!("lead_spawns_two", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    if let Some(why) = ssh::why_not() {
        return Err(format!("SKIP: {why}").into());
    }
    let mut b = BoxRun::start(t, "box", true).await?;
    let before = scenarios::spawn_two_start(t, v).await?;
    b.publish(t)?;
    b.bind(t, &[])?;
    let ok = ssh::hand(t, LEAD, TASK, None, 240.0).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let (ok, why) = cli::solved(t, &t.repo);
    v.check("solved in the local clone (the test passes on HEAD, the fix is committed)", ok, why);
    let spawns = scenarios::spawns_of(t);
    v.check("the lead spawned 2 workers, both here", spawns.len() == 2, format!("{spawns:?}"));
    let after = cli::tree(t.team()).await;
    let after = cli::without_new_schedulers(t.team(), &after, &before.keys().cloned().collect()).await;
    v.check("the records are the ones it started with (a lead's scheduler may stay) (both workers deleted)", after == before, format!("before {:?} after {:?}", before.keys(), after.keys()));
    let count = t.team().result("bundles", json!({"type": "get_count"})).await;
    v.check("the registry counts only what ran at start", count["running"] == scenarios::running_at_start(t), count.to_string());
    let lanes = m.request_lanes();
    v.check("each worker asked the model, both here (w1, and w2 for the box)", ["w1", "w2"].iter().all(|l| lanes.iter().any(|x| x == l)), format!("{lanes:?}"));
    let last = m.raw_bodies().last().cloned().unwrap_or_default();
    let mut minted: Vec<String> = Vec::new();
    for c in Regex::new(r#""id":\s*"(\w+_[0-9a-f]{6,})""#)?.captures_iter(&last.replace('\\', "")) {
        if !minted.contains(&c[1].to_string()) {
            minted.push(c[1].to_string());
        }
    }
    v.check("the lead saw two minted worker ids", minted.len() >= 2, format!("{minted:?}"));
    ssh::box_runs_ok(t, v, "w2");
    v.check("the box clone's last commit is w2's fix (read over ssh by the lead)", ssh::came_back(t, None, "\"line\":\"Fix mul\"", &format!("{EXEC} run")), "");
    cli::reports_reached(t, v, &[ssh::W1_REPORT], "main");
    cli::check_ins_played(t, v, &["main"]).await;
    b.end(t, v, "", true, true).await;
    b.removed(v, "");
    Ok(())
}

//! cli_ssh/leads_spawn_leads: the lead spawns s1 and s2 on the master's registry; s1 spawns its
//! worker, which fixes adder.py and pushes; the remote agent sends s2 (minted: opened to the leg at
//! that turn) its work and watches it; s2's worker (its tools the box's exec agent) pulls, fixes
//! muler.py and pushes; each parent deletes what it spawned.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::ssh::{self, BoxRun};

const TASK: &str = "Fix the failing test with two sub-leads here, one for the box's workspace (the remote asks it); delete what you spawned.";

fantastic_team_e2e::probe!("leads_spawn_leads", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    if let Some(why) = ssh::why_not() {
        return Err(format!("SKIP: {why}").into());
    }
    let mut b = BoxRun::start(t, "box", true).await?;
    let before = scenarios::spawn_leads_start(t, v).await?;
    b.publish(t)?;
    b.bind(t, &[]).await?;
    let ok = ssh::hand(t, LEAD, TASK, None, 240.0).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let (ok, why) = cli::solved(&t.repo);
    v.check("solved in the local clone (the test passes on HEAD, the fix is committed)", ok, why);
    let spawns = scenarios::spawns_of(t);
    v.check("4 spawns, all here: 2 sub-leads by the lead, 1 worker by each", spawns.len() == 4, format!("{spawns:?}"));
    let after = cli::tree(t.team()).await;
    let left: Vec<String> = t.team().agents().await.into_iter().filter(|(_, a)| fantastic_e2e::value::truthy(&a["spawned_by"])).map(|(i, _)| i).collect();
    v.check("no spawned agent is left", left.is_empty(), format!("{left:?}"));
    let orphans: Vec<&String> = after.iter().filter(|(_, (_, p))| !p.is_empty() && !after.contains_key(p)).map(|(i, _)| i).collect();
    v.check("no orphans: every agent's parent exists", orphans.is_empty(), format!("{orphans:?}"));
    let after = cli::without_new_schedulers(t.team(), &after, &before.keys().cloned().collect()).await;
    v.check("the records are the ones it started with (a lead's scheduler may stay) (the bridge deleted)", after == before, format!("before {:?} after {:?}", before.keys(), after.keys()));
    let count = t.team().result("bundles", json!({"type": "get_count"})).await;
    v.check("the registry counts nothing running", count["running"] == 0, count.to_string());
    let lanes = m.request_lanes();
    v.check("every lane asked the model, all on the master (s1, w1; s2 for the remote, w2)", ["s1", "s2", "w1", "w2"].iter().all(|l| lanes.iter().any(|x| x == l)), format!("{lanes:?}"));
    v.check("the remote work ran through the bridge: the work program exited 0", ssh::came_back(t, None, "<exit_code>0</exit_code>", None), format!("{:?}", ssh::forward_replies(t).last()));
    v.check("the box clone's last commit is w2's fix (read through the bridge)", ssh::came_back(t, None, "<line>Fix mul</line>", None), "");
    cli::check_ins_played(t, v, &["main"]).await;
    b.end(t, v, &[], "", true, &[("s2", "s2")], true).await;
    b.removed(v, "");
    Ok(())
}

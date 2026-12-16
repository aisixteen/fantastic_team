//! leads_create_leads: a lead creates two sub-leads, each creates a worker, the workers solve the
//! fixture, and each parent deletes what it created. Nothing created is left, and no agent is
//! left without its parent. The steps and the outcome checks are `scenarios`'.

use fantastic_team_e2e::prelude::*;

const TASK: &str = "Fix the failing test with sub-leads: they use workers; delete what you created.";

fantastic_team_e2e::probe!("leads_create_leads", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let before = scenarios::create_leads_start(t, v).await?;
    t.team().send(LEAD, json!({"type": "send", "client_id": "cli", "text": TASK})).await;
    let ok = cli::wait_served(t, 150.0, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    scenarios::create_leads_end(t, v, &before).await;
    let lanes = m.request_lanes();
    v.check("every lane asked the model", ["s1", "w1", "w2"].iter().all(|l| lanes.iter().any(|x| x == l)), format!("{lanes:?}"));
    cli::check_ins_played(t, v, &["main"]).await;
    Ok(())
}

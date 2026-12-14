//! precreated_1_2: a lead and two workers the lead makes, then rehydrated by a restart; the lead
//! tells each worker to fix one file, they solve. The tree after is the tree before. The steps
//! and the outcome checks are `scenarios`' (the gpu twin uses them too).

use fantastic_team_e2e::prelude::*;

const TASK: &str = "Fix the failing test: your two workers are w1 and w2.";

fantastic_team_e2e::probe!("precreated_1_2", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let before = scenarios::precreate(t, v, &scenarios::ONE_TWO).await?;
    t.team().send(LEAD, json!({"type": "send", "client_id": "cli", "text": TASK})).await;
    let ok = cli::wait_served(t, 120.0, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    scenarios::precreated_end(t, v, &before).await;
    let lanes = m.request_lanes();
    v.check("each agent of the tree that was told a task asked the model", ["w1", "w2"].iter().all(|l| lanes.iter().any(|x| x == l)), format!("{lanes:?}"));
    cli::check_ins_played(t, v, &["main"]).await;
    Ok(())
}

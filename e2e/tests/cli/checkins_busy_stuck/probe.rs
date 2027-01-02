//! cli/checkins_busy_stuck (#284): a lead with two sub-leads looks at them on two check-ins in a
//! row. One sub-lead stays generating across both (a slow scripted turn): the lead does not stop
//! it, it finishes and reports. The other is not generating and adds no row across both: it may be
//! waiting for its own long command, so the lead does not stop it either. The outcome checks are `scenarios`' (the ssh twin uses them).

use fantastic_team_e2e::prelude::*;

const TASK: &str = "Fix the failing test with two sub-leads; look at them on each check-in.";

fantastic_team_e2e::probe!("checkins_busy_stuck", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let before = scenarios::busy_stuck_start(t, v).await?;
    scenarios::busy_stuck_order(t)?;
    t.team().send(LEAD, json!({"type": "send", "client_id": "cli", "text": TASK})).await;
    let ok = cli::wait_served(t, 150.0, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let (ok, why) = cli::solved(t, &t.repo);
    v.check("solved (the test passes on HEAD, the fix is committed)", ok, why);
    scenarios::busy_stuck_end(t, v, &before, scenarios::S1_REPORT).await;
    let lanes = m.request_lanes();
    v.check("each sub-lead asked the model (a lane of its own)", ["s1", "s2"].iter().all(|l| lanes.iter().any(|x| x == l)), format!("{lanes:?}"));
    cli::check_ins_played(t, v, &["main"]).await;
    Ok(())
}

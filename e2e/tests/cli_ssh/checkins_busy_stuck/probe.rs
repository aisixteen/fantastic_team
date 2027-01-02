//! cli_ssh/checkins_busy_stuck: the ssh twin of `cli/checkins_busy_stuck`: the lead fixes muler.py
//! on the box itself (ssh through its host exec) and pushes from there; then its two sub-leads
//! here, one generating across both check-ins (left alone), one quiet (left alone too).

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::ssh::{self, BoxRun};

const TASK: &str = "Fix the failing test: muler.py in your workspace on the box, adder.py with a sub-lead here; look at them on each check-in.";

fantastic_team_e2e::probe!("checkins_busy_stuck", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    if let Some(why) = ssh::why_not() {
        return Err(format!("SKIP: {why}").into());
    }
    let mut b = BoxRun::start(t, "box", true).await?;
    let before = scenarios::busy_stuck_start(t, v).await?;
    scenarios::busy_stuck_order(t)?;
    b.publish(t)?;
    b.bind(t, &[])?;
    let ok = ssh::hand(t, LEAD, TASK, None, 240.0).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let (ok, why) = cli::solved(t, &t.repo);
    v.check("solved in the local clone (the test passes on HEAD, the fix is committed)", ok, why);
    scenarios::busy_stuck_end(t, v, &before, ssh::S1_REPORT).await;
    let lanes = m.request_lanes();
    v.check("each sub-lead asked the model, both here", ["s1", "s2"].iter().all(|l| lanes.iter().any(|x| x == l)), format!("{lanes:?}"));
    v.check("the box clone's last commit is the lead's fix, made there", b.box_head() == "Fix mul", b.box_head());
    cli::check_ins_played(t, v, &["main"]).await;
    b.end(t, v, "", true, true).await;
    b.removed(v, "");
    Ok(())
}

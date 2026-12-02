//! cli_ssh/checkins_busy_stuck: the ssh twin of `cli/checkins_busy_stuck`: the lead fixes muler.py
//! in the box itself (through the bridge) and pushes; then its two sub-leads on the master, one
//! generating across both check-ins (left alone), one idle (stopped, `task failed: …`).

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::ssh::{self, BoxRun};

const TASK: &str = "Fix the failing test: muler.py in your workspace on the remote box, adder.py with a sub-lead here; look at them on each check-in.";

fantastic_team_e2e::probe!("checkins_busy_stuck", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    if let Some(why) = ssh::why_not() {
        return Err(format!("SKIP: {why}").into());
    }
    let mut b = BoxRun::start(t, "box", true).await?;
    let before = scenarios::busy_stuck_start(t, v).await?;
    b.publish(t)?;
    b.bind(t, &[]).await?;
    let ok = ssh::hand(t, LEAD, TASK, None, 240.0).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let (ok, why) = cli::solved(&t.repo);
    v.check("solved in the local clone (the test passes on HEAD, the fix is committed)", ok, why);
    scenarios::busy_stuck_end(t, v, &before, ssh::S1_REPORT).await;
    let lanes = m.request_lanes();
    v.check("each sub-lead asked the model, both on the master", ["s1", "s2"].iter().all(|l| lanes.iter().any(|x| x == l)), format!("{lanes:?}"));
    cli::check_ins_played(t, v, &["main"]).await;
    b.end(t, v, &[], "", true, &[], true).await;
    b.removed(v, "");
    Ok(())
}

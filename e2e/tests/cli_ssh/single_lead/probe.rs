//! cli_ssh/single_lead: one lead, its workspace split across the local kernel and a remote one
//! in a Podman box (A: the lead laid as a record file; B waits for fantastic#518), each with a box
//! of its own. Locally it fixes adder.py and pushes; in its remote workspace (the box's exec
//! agent, through the bridge) it pulls, fixes muler.py, commits and pushes; then the folds.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::ssh::{self, BoxRun};

const TASK: &str = "Fix the failing test: adder.py here, muler.py in your workspace on the remote box; push both.";

fantastic_team_e2e::probe!("single_lead", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    if let Some(why) = ssh::why_not() {
        return Err(format!("SKIP: {why}").into());
    }
    let per_run = t.model().turn_count() / 2;
    let mut b = BoxRun::start(t, "box_a", true).await?;
    let (lead, before) = scenarios::single_by_hand(t, v, "create_agent_run").await?;
    b.publish(t)?;
    b.bind(t, &folds::ROW_NAMES).await?;
    let at = folds::at_of(&t.model().script());
    folds::widen(t, v, &lead).await;
    let ok = ssh::hand(t, &lead, TASK, Some(at + 3), 240.0).await;
    v.check("A: the first message played the work and the large reply, up to its `done`", ok, format!("served {} of {}", t.model().served(), at + 3));
    let found = folds::bind_rows(t, v, &lead, "A: ").await;
    let ok = ssh::hand(t, &lead, folds::MORE, Some(per_run), 240.0).await;
    v.check("A: it played every turn of its part", ok, format!("served {} of {per_run}", t.model().served()));
    scenarios::single_end(t, v, "A", &before).await;
    folds::check(t, v, "A: ", at, &found, &lead).await;
    let replies = ssh::forward_replies(t);
    let last5 = &replies[replies.len().saturating_sub(5)..];
    v.check(
        "A: the remote workspace's runs came back through the bridge (pull, fix, test, commit, push: exit 0)",
        last5.len() == 5 && last5.iter().all(|r| r.contains("<exit_code>0</exit_code>")),
        format!("{:?}", last5.iter().map(|r| cut(r, 200)).collect::<Vec<_>>()),
    );
    b.end(t, v, &[], "A: ", true, &[], true).await;
    t.team_mut().stop().await;
    b.removed(v, "A: ");
    println!("  B: skipped until fantastic#518 (the recipe makes a provider-only root)");
    let m = t.model();
    v.check("the scripted model played exactly A's turns, none past them", m.served() == per_run && m.overrun() == 0, format!("served {} of {per_run}", m.served()));
    Ok(())
}

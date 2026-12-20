//! cli_ssh/single_lead: one lead, its workspace split across this host and a clean box (A: the
//! lead laid as a record file; B, fantastic's `ai` recipe, is gone: base#1165). Here it fixes adder.py and pushes; on
//! the box (ssh through its host exec) it clones, pulls, fixes muler.py, commits and pushes; then
//! the folds.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::ssh::{self, BoxRun};

const TASK: &str = "Fix the failing test: adder.py here, muler.py in your workspace on the box; push both.";

fantastic_team_e2e::probe!("single_lead", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    if let Some(why) = ssh::why_not() {
        return Err(format!("SKIP: {why}").into());
    }
    let per_run = t.model().turn_count() / 2;
    let mut b = BoxRun::start(t, "box_a", true).await?;
    let (lead, before) = scenarios::single_by_hand(t, v, "create_agent_run", vec![folds::window()]).await?;
    b.publish(t)?;
    b.bind(t, &folds::ROW_NAMES)?;
    let at = folds::at_of(&t.model().script());
    folds::widened(t, v, &lead).await;
    let ok = ssh::hand(t, &lead, TASK, Some(at + 3), 240.0).await;
    v.check("A: the first message played the work and the large reply, up to its `done`", ok, format!("served {} of {}", t.model().served(), at + 3));
    let found = folds::bind_rows(t, v, &lead, "A: ").await;
    let ok = ssh::hand(t, &lead, folds::MORE, Some(per_run), 240.0).await;
    v.check("A: it played every turn of its part", ok, format!("served {} of {per_run}", t.model().served()));
    scenarios::single_end(t, v, "A", &before).await;
    folds::check(t, v, "A: ", at, &found, &lead).await;
    folds::check_ledger(t, v, "A: ", &lead).await;
    let runs = ssh::box_replies(t, "main");
    let last5 = &runs[runs.len().saturating_sub(5)..];
    v.check(
        "A: the box workspace's runs came back over ssh (pull, fix, test, commit, push: exit 0)",
        last5.len() == 5 && last5.iter().all(|r| r.contains("\"exit_code\":0")),
        format!("{:?}", last5.iter().map(|r| cut(r, 200)).collect::<Vec<_>>()),
    );
    v.check("A: the box clone's last commit is the lead's fix, made there over ssh", b.box_head() == "Fix mul", b.box_head());
    b.end(t, v, "A: ", true, true).await;
    t.team_mut().stop().await;
    b.removed(v, "A: ");
    println!("  B: none: fantastic's `ai` recipe is gone (base#1165)");
    let m = t.model();
    v.check("the scripted model played exactly A's turns, none past them", m.served() == per_run && m.overrun() == 0, format!("served {} of {per_run}", m.served()));
    Ok(())
}

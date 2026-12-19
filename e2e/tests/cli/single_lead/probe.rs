//! single_lead: one lead solves the fixture, started two ways.
//!
//! A: the lead laid as a record file (fixed id `lead`) before the first start of `--headless`.
//! B: fantastic's recipe (`--headless ai anthropic …`, the root AI `ai`) waits for fantastic#518:
//! the recipe still makes a provider as the root chat, and a provider holds no conversation now.
//! The script plays twice in a row (the first half for A, the second for B).
//!
//! THE FOLDS (team #323): after the commit the lead makes a thought and prints a large reply
//! (message 1 ends with `done`); between the messages the probe finds the two rows in the lead's
//! history and gives their ids to the plug; message 2 recalls both. `folds::check` reads the
//! request bodies (fantastic #868): the large reply and the thought only as their anchors from
//! their first send, each recall reply whole and never refolded.

use fantastic_team_e2e::prelude::*;

const TASK: &str = "Fix the failing test in the repo and commit the fix.";

fantastic_team_e2e::probe!("single_lead", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let per_run = t.model().turn_count() / 2;
    let at = folds::at_of(&t.model().script());
    let (lead, before) = scenarios::single_by_hand(t, v, "create_agent_run", vec![folds::window()]).await?;
    folds::widened(t, v, &lead).await;
    let ok = cli::hand_over(t, TASK, 120.0, Some(&lead), Some(at + 3)).await;
    v.check("A: the first message played the fix and the large reply, up to its `done`", ok, format!("served {} of {}", t.model().served(), at + 3));
    let found = folds::bind_rows(t, v, &lead, "A: ").await;
    let ok = cli::hand_over(t, folds::MORE, 120.0, Some(&lead), Some(per_run)).await;
    v.check("A: it played every turn", ok, format!("served {}", t.model().served()));
    scenarios::single_end(t, v, "A", &before).await;
    folds::check(t, v, "A: ", at, &found, &lead).await;
    folds::check_ledger(t, v, "A: ", &lead).await;
    t.team_mut().stop().await;
    println!("  B: skipped until fantastic#518 (the recipe makes a provider-only root)");
    let m = t.model();
    v.check("the scripted model played exactly A's turns, none past them", m.served() == per_run && m.overrun() == 0, format!("served {} of {per_run}", m.served()));
    Ok(())
}

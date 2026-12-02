//! gpu_cli_ssh/single_lead: `cli_ssh/single_lead` on a real model (A only; B waits for
//! fantastic#518): told in plain words where the box is and what the wiring is, the lead fixes
//! adder.py here and muler.py in its remote workspace through the bridge. Run by hand.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::ssh::{self, BoxRun};

fantastic_team_e2e::probe!("single_lead", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    if let Some(why) = ssh::why_not() {
        return Err(format!("SKIP: {why}").into());
    }
    let mut b = BoxRun::start(t, "box_a", true).await?;
    let (lead, before) = scenarios::single_by_hand(t, v, "create_agent_run").await?;
    b.publish(t)?;
    b.install_work(t).await?;
    let text = format!("{}{}{}", ssh::wiring(t, &b, &[]).await?, gpu::ssh_task("single_lead"), gpu::END);
    let mut w = gpu::play_text(t, v, &lead, &text, "A: ").await;
    gpu::lead_on_default(t, v, "A: ", false).await;
    scenarios::single_end(t, v, "A", &before).await;
    b.end(t, v, &[], "A: ", true, &[], true).await;
    gpu::report(t, Some(&mut w)).await;
    t.team_mut().stop().await;
    b.removed(v, "A: ");
    println!("  B: skipped until fantastic#518 (the recipe makes a provider-only root)");
    Ok(())
}

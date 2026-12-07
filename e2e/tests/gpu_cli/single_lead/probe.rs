//! gpu_cli/single_lead: `cli/single_lead` on a real model (no script): the lead finds the bugs,
//! fixes them and commits. A only (B waits for fantastic#518). Run by hand: `BACKEND=… `.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("single_lead", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let (lead, before) = scenarios::single_by_hand(t, v, "create_agent_run", Vec::new()).await?;
    let mut w = gpu::play(t, v, &lead, "single_lead", "A: ").await;
    gpu::lead_on_default(t, v, "A: ", false).await;
    scenarios::single_end(t, v, "A", &before).await;
    gpu::report(t, Some(&mut w)).await;
    t.team_mut().stop().await;
    println!("  B: skipped until fantastic#518 (the recipe makes a provider-only root)");
    gpu::check_key_not_on_disk(t, v);
    Ok(())
}

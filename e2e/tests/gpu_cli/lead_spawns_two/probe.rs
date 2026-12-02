//! gpu_cli/lead_spawns_two: `cli/lead_spawns_two` on a real model. Run by hand.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("lead_spawns_two", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let before = scenarios::spawn_two_start(t, v).await?;
    let mut w = gpu::play(t, v, LEAD, "lead_spawns_two", "").await;
    gpu::check_ins_ran(t, v, "").await;
    gpu::lead_on_default(t, v, "", false).await;
    gpu::workers_on_model(t, v, "");
    // at least the two workers: a lead may replace a stuck one (its check-ins); none is left
    let spawns = scenarios::spawns_of(t);
    v.check("the lead spawned at least its 2 workers", spawns.len() >= 2, format!("{spawns:?}"));
    scenarios::spawn_two_end(t, v, &before).await;
    gpu::check_key_not_on_disk(t, v);
    gpu::report(t, Some(&mut w)).await;
    Ok(())
}

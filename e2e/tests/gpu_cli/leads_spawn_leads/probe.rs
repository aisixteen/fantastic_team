//! gpu_cli/leads_spawn_leads: `cli/leads_spawn_leads` on a real model. Run by hand.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("leads_spawn_leads", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let before = scenarios::spawn_leads_start(t, v).await?;
    let mut w = gpu::play(t, v, LEAD, "leads_spawn_leads", "").await;
    gpu::check_ins_ran(t, v, "").await;
    gpu::lead_on_default(t, v, "", false).await;
    gpu::workers_on_model(t, v, "");
    scenarios::spawn_leads_end(t, v, &before).await;
    gpu::check_key_not_on_disk(t, v);
    gpu::report(t, Some(&mut w)).await;
    Ok(())
}

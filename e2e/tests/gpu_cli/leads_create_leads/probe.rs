//! gpu_cli/leads_create_leads: `cli/leads_create_leads` on a real model. Run by hand.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("leads_create_leads", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let before = scenarios::create_leads_start(t, v).await?;
    let mut w = gpu::play(t, v, LEAD, "leads_create_leads", "").await;
    gpu::no_schedule_left(t, v, "").await;
    gpu::lead_on_default(t, v, "").await;
    gpu::workers_on_model(t, v, "").await;
    // at least a sub-lead and two workers: a lead may replace one that cannot work; none is left
    let creates = scenarios::creates_of(t);
    v.check("at least 3 creates: a sub-lead and 2 workers", creates.len() >= 3, format!("{creates:?}"));
    scenarios::create_leads_end(t, v, &before).await;
    gpu::check_key_not_on_disk(t, v);
    gpu::report(t, Some(&mut w)).await;
    Ok(())
}

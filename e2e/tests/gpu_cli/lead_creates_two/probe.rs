//! gpu_cli/lead_creates_two: `cli/lead_creates_two` on a real model. Run by hand.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("lead_creates_two", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let before = scenarios::create_two_start(t, v).await?;
    let mut w = gpu::play(t, v, LEAD, "lead_creates_two", "").await;
    gpu::no_schedule_left(t, v, "").await;
    gpu::lead_on_default(t, v, "").await;
    gpu::workers_on_model(t, v, "").await;
    // at least the two workers: a lead may replace a stuck one (its check-ins); none is left
    let creates = scenarios::creates_of(t);
    v.check("the lead created at least its 2 workers", creates.len() >= 2, format!("{creates:?}"));
    scenarios::create_two_end(t, v, &before).await;
    gpu::check_key_not_on_disk(t, v);
    gpu::report(t, Some(&mut w)).await;
    Ok(())
}

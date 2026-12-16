//! gpu_cli/checkins_busy_stuck: `cli/checkins_busy_stuck` on a real model, around its outcome:
//! the verdicts (a slow sub-lead left alone, an idle one stopped) need scripted timing and are
//! not asserted. Run by hand.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("checkins_busy_stuck", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let before = scenarios::busy_stuck_start(t, v).await?;
    let mut w = gpu::play(t, v, LEAD, "checkins_busy_stuck", "").await;
    gpu::check_ins_ran(t, v, "").await;
    gpu::lead_on_default(t, v, "").await;
    gpu::workers_on_model(t, v, "").await;
    let (ok, why) = cli::solved(t, &t.repo);
    v.check("solved (the test passes on HEAD, the fix is committed)", ok, why);
    let creates = scenarios::creates_of(t);
    v.check("the lead created at least one sub-lead", !creates.is_empty(), format!("{creates:?}"));
    scenarios::created_cleaned_up(t, v, &before).await;
    let stops: Vec<String> = team::log_calls(&t.team().log()).into_iter().filter(|(_, verb)| verb == "stop").map(|(a, _)| a).collect();
    println!("  report: the lead stopped {stops:?}");
    gpu::check_key_not_on_disk(t, v);
    gpu::report(t, Some(&mut w)).await;
    Ok(())
}

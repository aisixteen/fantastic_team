//! A SIGTERM, the notice a spot host gives before it is taken (team #450), with a worker pass in
//! flight: exit 0 within the window, the state folder's lock gone, `memory.db` with no WAL left,
//! and a cold start from the same folder rehydrates every agent.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("spot_notice_sigterm", body);

/// The window the stop is given: [`fantastic_team_e2e::team::Team::stop`] kills the team when it
/// has not exited 30 s after the SIGTERM.
const WINDOW_S: f64 = 30.0;

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t, Boot { cards: true }).await?;
    let played = cli::hand_over(t, "Start a worker.", 120.0, None, Some(2)).await;
    let workers = t.team().runs_on(&["worker"]).await;
    v.check("the lead started one worker", played && workers.len() == 1, format!("{workers:?}"));
    let Some(w1) = workers.first().cloned() else {
        return Ok(());
    };
    let mut b = Map::new();
    b.insert("w1".into(), json!(w1));
    t.model().bind(&["w1"], b)?;
    let upto = t.model().served() + 2;
    let played = cli::hand_over(t, "Hand the greeting task to the worker.", 120.0, None, Some(upto)).await;
    v.check("the lead handed the worker its task", played, format!("served {}", t.model().served()));
    let m = t.model().clone();
    let working = m.until(|m| m.request_lanes().iter().any(|l| l == "w1") && m.in_flight() > 0, 60.0).await;
    v.check("the worker's pass on the task is in flight", working, format!("lanes {:?} · in flight {}", m.request_lanes(), m.in_flight()));
    let agents = cli::ids(t.team()).await;
    let lead_rows = cli::history_rows(t.team(), LEAD).await.len();
    let state = t.team().state();
    let lock = state.join("lock.yaml");
    v.check("the running team holds the state folder's lock", lock.is_file(), lock.display().to_string());

    let at = fantastic_team_e2e::now();
    let code = t.team_mut().stop().await;
    let took = fantastic_team_e2e::now() - at;
    v.check(format!("the SIGTERM ended the team with exit 0 within {WINDOW_S:.0} s"), code == Some(0) && took < WINDOW_S, format!("exit {code:?} after {took:.1} s"));
    v.check("the state folder's lock is gone", !lock.exists(), lock.display().to_string());
    let wal = state.join("memory.db-wal");
    let wal_bytes = std::fs::metadata(&wal).map_or(0, |m| m.len());
    v.check("memory.db has no WAL left (none, or one with no frames)", wal_bytes == 0, format!("{} · {wal_bytes} bytes", wal.display()));
    v.check("memory.db is there", state.join("memory.db").is_file(), "");

    t.team_mut().start_headless().await?;
    let back = cli::ids(t.team()).await;
    let lost: Vec<&String> = agents.keys().filter(|i| back.get(*i) != agents.get(*i)).collect();
    v.check("the cold start rehydrated every agent, each on its own bundle", lost.is_empty() && back.len() == agents.len(), format!("lost or changed {lost:?} · {} then {}", agents.len(), back.len()));
    let rows = cli::history_rows(t.team(), LEAD).await.len();
    v.check("the lead's history came back whole", rows >= lead_rows && lead_rows > 0, format!("{lead_rows} then {rows}"));
    t.team_mut().stop().await;
    Ok(())
}

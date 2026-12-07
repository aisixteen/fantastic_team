//! Quiet mode: a lead with an idle member and work queued gets a short heartbeat every third
//! quiet beat.

use fantastic_team_e2e::prelude::*;

const HEARTBEAT: &str = "heartbeat: 2 idle, 1 queued";

fantastic_team_e2e::probe!("quiet_heartbeat", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t, Boot { cards: true }).await?;
    let made = cli::spawn_project_lead(t).await?;
    let pl = made["id"].as_str().unwrap_or("").to_string();
    v.check("the registry spawned the project_lead", !pl.is_empty(), made.to_string());
    if pl.is_empty() {
        return Ok(());
    }
    let upto = t.model().served() + 3;
    let played = cli::hand_over(t, "Start two workers.", 120.0, Some(&pl), Some(upto)).await;
    v.check("the scripted lead spawned its two workers", played, format!("served {}", t.model().served()));
    let fleet = t.team().result("bundles", json!({"type": "fleet"})).await;
    let workers: Vec<String> = fleet["bundles"]["worker"].as_array().cloned().unwrap_or_default().iter().filter_map(|w| w["id"].as_str().map(str::to_string)).collect();
    v.check("the registry's fleet lists two workers", workers.len() == 2, format!("{workers:?}"));
    let added = t.team().send("tasks", json!({"type": "add", "id": "queued-1", "source": "gh:acme/widgets#1"})).await;
    v.check("one task waits in the task registry", added["status"] == "completed" && added["result"]["status"] == "waiting", added.to_string());
    let m = t.model().clone();
    let any_beat = |m: &fantastic_team_e2e::scripted::Scripted| m.raw_bodies().iter().chain(m.notice_bodies().iter()).any(|b| b.contains("heartbeat:"));
    v.check("no heartbeat was sent before the cadence was set", !any_beat(&m), "");
    let r = t.team().send("cadencer", json!({"type": "set", "cadence": 1})).await;
    v.check("the operator sets the cadence to 1s", r["status"] == "completed", r.to_string());
    let needle = workers.first().map_or_else(|| "idle".to_string(), |w| format!("{w}: idle"));
    let first = cli::wait_model_body(&m, &needle, 30.0, true).await;
    v.check("the first beat sent a regular digest (both workers idle)", first.as_ref().is_some_and(|f| workers.iter().all(|w| f.contains(&format!("{w}: idle")))), "");
    v.check("the regular digest is not a heartbeat", !any_beat(&m), "");
    let beat = cli::wait_model_body(&m, HEARTBEAT, 30.0, true).await;
    v.check("a heartbeat with the idle and queued counts reached the lead", beat.is_some(), "");
    let st = t.team().result("cadencer", json!({"type": "status"})).await;
    v.check("it came only after three quiet beats: four ticks at least", st["ticks"].as_u64().unwrap_or(0) >= 4, st.to_string());
    v.check("two digests so far: the regular one and the heartbeat", st["digests_sent"].as_u64().unwrap_or(0) >= 2, st.to_string());
    v.check("no delivery failed", st["delivery_errors"] == 0, st.to_string());
    t.team_mut().stop().await;
    Ok(())
}

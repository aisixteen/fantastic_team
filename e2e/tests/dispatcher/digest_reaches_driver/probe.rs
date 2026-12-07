//! The cadencer's own timer sends the spawned tree's lead a digest: it arrives as a model request.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("digest_reaches_driver", body);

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
    let r = t.team().send("cadencer", json!({"type": "set", "cadence": 2})).await;
    v.check("the operator sets the cadence to 2s", r["status"] == "completed" && r["result"]["cadence"] == 2, r.to_string());
    let needle = workers.first().map_or_else(|| "idle".to_string(), |w| format!("{w}: idle"));
    let body = cli::wait_model_body(t.model(), &needle, 30.0, true).await;
    v.check("the lead's model got a request holding the digest", body.is_some(), "");
    let body = body.unwrap_or_default();
    v.check("the digest names both spawned workers as idle", workers.iter().all(|w| body.contains(&format!("{w}: idle"))), "");
    let load = body.find("load: busy");
    v.check(
        "the digest ends with the load line",
        body.contains("load: busy 0 idle 2") && workers.iter().all(|w| body.find(&format!("{w}: idle")).is_none_or(|i| load.is_some_and(|l| i < l))),
        "",
    );
    let st = t.team().result("cadencer", json!({"type": "status"})).await;
    v.check("the timer ticked by itself", st["ticks"].as_u64().unwrap_or(0) >= 1, st.to_string());
    v.check("a digest was counted as sent", st["digests_sent"].as_u64().unwrap_or(0) >= 1, st.to_string());
    v.check("no delivery failed", st["delivery_errors"] == 0, st.to_string());
    v.check("the digest volume is metered", st["digest_bytes_per_hour"].as_f64().unwrap_or(0.0) > 0.0, st.to_string());
    let calls = log_calls(&t.team().log());
    v.check("the probe never sent a tick", !calls.iter().any(|(a, b)| a == "cadencer" && b == "tick"), "");
    t.team_mut().stop().await;
    Ok(())
}

//! The cadencer's own timer sends the created tree's lead a digest: it arrives as a model request.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("digest_reaches_driver", body);

/// #193: the state of each agent of the tree comes from the tasks it holds in the registry. One
/// worker gets a paused task, the other a done one: the lead reads it so in its digest, and the
/// registry lists both with their source and holder.
async fn states_from_tasks(t: &TeamCtx, v: &mut V, workers: &[String]) {
    for (w, state) in workers.iter().zip(["paused", "done"]) {
        let add = json!({"type": "add", "id": format!("task_{state}"), "source": format!("spec:{state}"), "holder": w, "status": state});
        let added = t.team().send("tasks", add).await;
        v.check(format!("a worker holds a {state} task"), added["status"] == "completed" && added["result"]["status"] == state, added.to_string());
        let line = format!("{w}: {state} ");
        let shown = cli::wait_model_body(t.model(), &line, 30.0, true).await;
        v.check(format!("the digest shows the worker as {state}"), shown.is_some(), line);
    }
    let load = "load: busy 0 idle 0 · held 0 done 1 blocked 0 queued 0";
    let counted = cli::wait_model_body(t.model(), load, 30.0, true).await;
    v.check("the digest's load counts neither worker as busy or idle, and the done task", counted.is_some(), load);
    let list = t.team().result("tasks", json!({"type": "list"})).await;
    let rows = list["tasks"].as_array().cloned().unwrap_or_default();
    let listed = workers.iter().zip(["paused", "done"]).all(|(w, s)| rows.iter().any(|r| r["holder"] == w.as_str() && r["status"] == s && r["source"] == format!("spec:{s}").as_str()));
    v.check("the registry lists both tasks with source, holder and status", rows.len() == 2 && listed, cut(&list.to_string(), 600));
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t).await?;
    let made = cli::create_project_lead(t).await?;
    let pl = made["id"].as_str().unwrap_or("").to_string();
    v.check("the registry created the project_lead", !pl.is_empty(), made.to_string());
    if pl.is_empty() {
        return Ok(());
    }
    let upto = t.model().served() + 3;
    let played = cli::hand_over(t, "Start two workers.", 120.0, Some(&pl), Some(upto)).await;
    v.check("the scripted lead created its two workers", played, format!("served {}", t.model().served()));
    let workers = t.team().runs_on(&["worker"]).await;
    v.check("the root's reflect lists two workers", workers.len() == 2, format!("{workers:?}"));
    let r = t.team().send("cadencer", json!({"type": "set", "cadence": 2})).await;
    v.check("the operator sets the cadence to 2s", r["status"] == "completed" && r["result"]["cadence"] == 2, r.to_string());
    let needle = workers.first().map_or_else(|| "idle".to_string(), |w| format!("{w}: idle"));
    let body = cli::wait_model_body(t.model(), &needle, 30.0, true).await;
    v.check("the lead's model got a request holding the digest", body.is_some(), "");
    let body = body.unwrap_or_default();
    v.check("the digest names both created workers as idle", workers.iter().all(|w| body.contains(&format!("{w}: idle"))), "");
    let load = body.find("load: busy");
    v.check(
        "the digest ends with the load line",
        body.contains("load: busy 0 idle 2") && workers.iter().all(|w| body.find(&format!("{w}: idle")).is_none_or(|i| load.is_some_and(|l| i < l))),
        "",
    );
    states_from_tasks(t, v, &workers).await;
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

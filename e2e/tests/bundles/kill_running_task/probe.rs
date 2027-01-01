//! A kill -9 with a task running (team #450): the task row is intact, `pull` makes no duplicate,
//! and the first beat after the restart wakes the worker that holds it (no lease in the registry:
//! the lead tracks its tasks, the cadencer wakes an idle holder after a restart).

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("kill_running_task", body);

const TASK: &str = "acme/widgets#1";

/// The registry's rows (`list`).
async fn rows(t: &TeamCtx) -> Vec<Value> {
    t.team().result("tasks", json!({"type": "list"})).await["tasks"].as_array().cloned().unwrap_or_default()
}

/// Whether what the kill must not lose is on disk: the cadencer's cadence (a `set` persists it in
/// its record, written behind the reply) and the worker's record.
fn on_disk(t: &TeamCtx, worker: &str) -> bool {
    let disk = t.team().disk_records();
    disk.get("cadencer").is_some_and(|c| c["cadence"] == 2) && disk.contains_key(worker)
}

/// The requests whose newest message holds `wake`, oldest first.
fn woken(m: &fantastic_team_e2e::scripted::Scripted, wake: &str) -> Vec<String> {
    let newest = |b: &str| serde_json::from_str::<Value>(b).ok().and_then(|q| q["messages"].as_array().and_then(|a| a.last().map(Value::to_string))).unwrap_or_default();
    m.woken_bodies().into_iter().filter(|b| newest(b).contains(wake)).collect()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t).await?;
    let pulled = t.team().send("tasks", json!({"type": "pull"})).await;
    v.check("the registry took the issue", pulled["result"]["created"] == json!([TASK]), pulled.to_string());
    let played = cli::hand_over(t, "Start a worker.", 120.0, None, Some(2)).await;
    let workers = t.team().runs_on(&["worker"]).await;
    v.check("the lead started one worker", played && workers.len() == 1, format!("{workers:?}"));
    let Some(w1) = workers.first().cloned() else {
        return Ok(());
    };
    let mut b = Map::new();
    b.insert("w1".into(), json!(w1));
    t.model().bind(&["w1"], b)?;
    let set = t.team().send("cadencer", json!({"type": "set", "cadence": 2})).await;
    v.check("the operator sets the cadence to 2s", set["result"]["cadence"] == 2, set.to_string());
    let upto = t.model().served() + 4;
    let played = cli::hand_over(t, "Hand acme/widgets#1 to the worker.", 120.0, None, Some(upto)).await;
    v.check("the lead took the task for the worker, set it running and handed it out", played, format!("served {}", t.model().served()));
    let m = t.model().clone();
    let working = m.until(|m| m.request_lanes().iter().any(|l| l == "w1") && m.in_flight() > 0, 60.0).await;
    v.check("the worker's pass on the task is in flight", working, format!("lanes {:?} · in flight {}", m.request_lanes(), m.in_flight()));
    let before = rows(t).await;
    let row = before.iter().find(|r| r["id"] == TASK).cloned().unwrap_or_default();
    v.check("before the kill the task is running, held by the worker", row["status"] == "running" && row["holder"] == w1.as_str(), row.to_string());
    let state = t.team().state();
    let landed = fantastic_e2e::fswatch::until(&state, || on_disk(t, &w1), 60.0).await;
    v.check("the cadencer's cadence and the worker's record are on disk before the kill", landed, format!("{:?}", t.team().disk_records().get("cadencer").map(|c| c["cadence"].clone())));
    let code = t.team_mut().kill().await;
    v.check("the team was killed (SIGKILL, no drain)", code == Some(-9), format!("{code:?}"));
    // a beat may have woken the worker already, before the lead's words reached it: only a wake
    // that comes after the kill counts below
    // as a line of the beat's own message: the worker's first request after a restart quotes an
    // older wake in the list of its rows
    let wake = format!("\\nwake: you hold {TASK}, continue");
    let earlier = woken(&m, &wake).len();

    t.team_mut().start_headless().await?;
    let after = rows(t).await;
    let again = after.iter().find(|r| r["id"] == TASK).cloned().unwrap_or_default();
    v.check("after the restart the registry holds the one task", after.len() == 1, format!("{after:?}"));
    v.check(
        "the row is intact: same holder, same status, same history",
        again["holder"] == row["holder"] && again["status"] == row["status"] && again["history"] == row["history"],
        format!("{row} vs {again}"),
    );
    let pulled = t.team().send("tasks", json!({"type": "pull"})).await;
    let skipped = pulled["result"]["skipped"].to_string();
    v.check("a pull after the restart creates nothing and skips the task", pulled["result"]["created"] == json!([]) && skipped.contains(TASK), pulled.to_string());
    v.check("the registry still holds the one task", rows(t).await.len() == 1, "");
    v.check("the worker came back from its record", t.team().runs_on(&["worker"]).await == vec![w1.clone()], "");
    m.until(|m| woken(m, &wake).len() > earlier, 60.0).await;
    let woke = woken(&m, &wake).into_iter().skip(earlier).find(|b| b.contains(&format!("You are `{w1}`"))).unwrap_or_default();
    v.check("the first beat after the restart woke the worker that holds the task", !woke.is_empty(), cut(&tail(&woke, 400), 400));
    let st = t.team().result("cadencer", json!({"type": "status"})).await;
    v.check("the cadencer's timer came back from its record (cadence 2, it ticks by itself)", st["settings"]["cadence"] == 2 && st["ticks"].as_u64().unwrap_or(0) >= 1, st.to_string());
    v.check("no request ran past the script", m.overrun() == 0, format!("overrun {}", m.overrun()));
    t.team_mut().stop().await;
    Ok(())
}

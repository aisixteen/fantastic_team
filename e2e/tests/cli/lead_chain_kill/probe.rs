//! A kill -9 during a worker's task (team #450): after the restart the lead gets the `[restart]`
//! notice, and its tree and the cadencer's timer come back from their records.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("lead_chain_kill", body);

/// How many requests the plug took from `lane`.
fn taken(m: &fantastic_team_e2e::scripted::Scripted, lane: &str) -> usize {
    m.request_lanes().iter().filter(|l| *l == lane).count()
}

/// The newest message of a request body (its content as JSON text). The lead's card names the
/// `[restart]` note itself (its "After a restart or a refused key" section), so every request of
/// the lead holds the word in its system text: only the newest message tells the notice.
fn newest(body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or_default();
    v["messages"].as_array().and_then(|x| x.last()).map(|x| x["content"].to_string()).unwrap_or_default()
}

/// Whether the cadencer's cadence (a `set` persists it in its record, written behind the reply)
/// and the worker's record are on disk.
fn on_disk(t: &TeamCtx, worker: &str) -> bool {
    let disk = t.team().disk_records();
    disk.get("cadencer").is_some_and(|c| c["cadence"] == 2) && disk.contains_key(worker)
}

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
    let set = t.team().send("cadencer", json!({"type": "set", "cadence": 2})).await;
    v.check("the operator sets the cadence to 2s", set["result"]["cadence"] == 2, set.to_string());
    let tree_before = cli::tree(t.team()).await;
    let sent = t.team().send(LEAD, json!({"type": "send", "client_id": "cli", "text": "Hand the greeting task to the worker."})).await;
    v.check("the lead was handed the task", sent["status"] == "completed", sent.to_string());
    // the chain in flight: the lead handed the worker its task, and its own pass waits on a slow
    // call it made (`worker_exec run`); the worker's pass on the task waits on the model
    let m = t.model().clone();
    let running = format!("{EXEC} call run by {LEAD}");
    let team_log = || t.team().log();
    let chain = m.until(|m| taken(m, "main") >= 4 && taken(m, "w1") >= 1 && m.in_flight() >= 1, 90.0).await;
    // the kernel says the call as it goes out: a file event resumes the wait
    let out = fantastic_e2e::fswatch::until(&t.team().state(), || team_log().contains(&running), 30.0).await;
    v.check("the chain is in flight: the lead's slow call is out and the worker's pass waits on the model", chain && out, format!("main {} · w1 {} · in flight {} · call out {out}", taken(&m, "main"), taken(&m, "w1"), m.in_flight()));
    let state = t.team().state();
    let landed = fantastic_e2e::fswatch::until(&state, || on_disk(t, &w1), 60.0).await;
    v.check("the cadencer's cadence and the worker's record are on disk before the kill", landed, format!("{:?}", t.team().disk_records().get("cadencer").map(|c| c["cadence"].clone())));
    // THE CALL'S ROW IS WRITTEN BEHIND ITS LINE IN THE LOG (team #501): what a restart reads is the
    // row, so a kill between the two leaves a call the notice cannot name
    let kernel_db = state.join("kernel_memory.db");
    let stored = fantastic_e2e::fswatch::until(&state, || scenarios::call_stored(&kernel_db, LEAD, EXEC, "run"), 60.0).await;
    v.check("the lead's slow call is in the kernel's store before the kill", stored, kernel_db.display().to_string());
    let code = t.team_mut().kill().await;
    v.check("the team was killed (SIGKILL, no drain)", code == Some(-9), format!("{code:?}"));

    t.team_mut().start_headless().await?;
    let lead_notice = |m: &fantastic_team_e2e::scripted::Scripted| {
        // the notice takes no scripted turn: the plug answers it outside the script
        let mut all = m.notice_bodies();
        all.extend(m.raw_bodies());
        all.into_iter().find(|b| b.contains("You are `lead`") && newest(b).contains("[restart]"))
    };
    m.until(|m| lead_notice(m).is_some(), 60.0).await;
    let said = newest(&lead_notice(&m).unwrap_or_default());
    v.check("after the restart the lead's model gets the [restart] notice", said.contains("[restart]"), cut(&said, 600));
    v.check("the notice names the lead's cut call to worker_exec", said.contains("worker_exec") && said.contains("run"), cut(&said, 600));
    let tree_after = cli::tree(t.team()).await;
    let shape = |tr: &std::collections::BTreeMap<String, (String, String)>| {
        [LEAD, "cadencer", w1.as_str()].iter().map(|i| (i.to_string(), tr.get(*i).cloned())).collect::<Vec<_>>()
    };
    v.check("the lead's tree came back from its records: the worker and the cadencer under the lead", shape(&tree_before) == shape(&tree_after) && tree_after.get(&w1).is_some_and(|(_, p)| p == LEAD), format!("{:?} vs {:?}", shape(&tree_before), shape(&tree_after)));
    v.check("every agent came back", tree_before.keys().all(|k| tree_after.contains_key(k)), format!("missing {:?}", tree_before.keys().filter(|k| !tree_after.contains_key(*k)).collect::<Vec<_>>()));
    let ticked = {
        let end = fantastic_team_e2e::now() + 20.0;
        let mut st = Value::Null;
        // no event for a beat reaches the harness: the cadencer's status on a 1 s grain
        while fantastic_team_e2e::now() < end {
            st = t.team().result("cadencer", json!({"type": "status"})).await;
            if st["ticks"].as_u64().unwrap_or(0) >= 1 {
                break;
            }
            fantastic_team_e2e::sleep(1.0).await;
        }
        st
    };
    v.check("the cadencer's timer came back from its record: cadence 2, it ticks by itself", ticked["settings"]["cadence"] == 2 && ticked["ticks"].as_u64().unwrap_or(0) >= 1, ticked.to_string());
    let calls = log_calls(&t.team().log());
    v.check("the probe never sent a tick", !calls.iter().any(|(a, b)| a == "cadencer" && b == "tick"), "");
    v.check("the notice took no scripted turn (answered outside the script)", m.notice_bodies().iter().any(|b| newest(b).contains("[restart]")), "");
    v.check("the scripted model played every turn, none past the end", m.consumed() && m.overrun() == 0, format!("served {} of {} · overrun {}", m.served(), m.turn_count(), m.overrun()));
    t.team_mut().stop().await;
    Ok(())
}

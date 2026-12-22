//! A driver the cadencer asks whether all is completed sends its worker, which still holds its
//! task, the rulebook reply and escalates the case one level up.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("rulebook_reply_and_escalation", body);

/// The question every beat asks a lead that runs no pass.
const CHECK: &str = "Check: is everything that was pending completed";

/// The newest user message of a request body, as text.
fn newest_user(raw: &str) -> String {
    let body: Value = serde_json::from_str(raw).unwrap_or_default();
    let last = body["messages"].as_array().and_then(|m| m.iter().rev().find(|m| m["role"] == "user")).cloned().unwrap_or_default();
    match &last["content"] {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(|b| b["text"].as_str().unwrap_or("")).collect::<Vec<_>>().join("\n\n"),
        _ => String::new(),
    }
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t, Boot { cards: true }).await?;
    let made = cli::create_project_lead(t).await?;
    let pl = made["id"].as_str().unwrap_or("").to_string();
    v.check("the registry created the project_lead", !pl.is_empty(), made.to_string());
    if pl.is_empty() {
        return Ok(());
    }
    let upto = t.model().served() + 3;
    let played = cli::hand_over(t, "[lane:pl] Start one worker and put it on the half_done task.", 120.0, Some(&pl), Some(upto)).await;
    v.check("the scripted driver started its worker and gave it a task", played, format!("served {}", t.model().served()));
    let workers = t.team().runs_on(&["worker"]).await;
    let w = workers.first().cloned().unwrap_or_default();
    v.check("the root's reflect lists the worker", !w.is_empty(), format!("{workers:?}"));
    let agents = t.team().agents().await;
    v.check("the driver's parent is the lead", agents.get(&pl).is_some_and(|a| a["parent_id"] == LEAD), cut(&agents.get(&pl).cloned().unwrap_or_default().to_string(), 300));
    let r = t.team().send("cadencer", json!({"type": "set", "cadence": 2, "quiet": false})).await;
    v.check("the operator sets the cadence to 2s and quiet off", r["status"] == "completed" && r["result"]["cadence"] == 2, r.to_string());

    let m = t.model().clone();
    let held = format!("{w}: busy · half_done");
    let digest = cli::wait_model_body(&m, CHECK, 60.0, false).await.unwrap_or_default();
    let shown = newest_user(&digest);
    v.check("the driver's model was served the digest: its worker on half_done, and the question", shown.contains(&held) && shown.contains(CHECK) && shown.contains("load: busy"), cut(&shown, 400));
    v.check("the digest went to the driver", digest.contains(&format!("You are `{pl}`")), "");

    let finish = cli::wait_model_body(&m, "Finish your task half_done", 60.0, false).await.unwrap_or_default();
    v.check(
        "the worker's model got the rulebook reply from the driver",
        finish.contains(&format!("You are `{w}`")) && newest_user(&finish).contains(&format!("[from {pl} ")),
        cut(&newest_user(&finish), 300),
    );
    let escalated = cli::wait_model_body(&m, "escalate:", 60.0, false).await;
    let ok = cli::wait_served(t, 60.0, None).await;
    let up: Vec<String> = m.raw_bodies().into_iter().filter(|b| newest_user(b).contains("escalate:")).collect();
    v.check(
        "the escalation reached the lead, one level up, from the driver",
        escalated.is_some() && up.iter().any(|b| b.contains(&format!("You are `{LEAD}`")) && newest_user(b).contains(&format!("[from {pl} "))),
        format!("{} request(s) hold it", up.len()),
    );
    v.check("the escalation reached no other agent", up.iter().all(|b| b.contains(&format!("You are `{LEAD}`"))), "");
    v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let lanes = m.request_lanes();
    v.check("every lane asked the model", ["main", "pl", "w1"].iter().all(|l| lanes.iter().any(|x| x == l)), format!("{lanes:?}"));

    let st = t.team().result("cadencer", json!({"type": "status"})).await;
    v.check("a digest was counted as sent", st["digests_sent"].as_u64().unwrap_or(0) >= 1, st.to_string());
    v.check("no delivery failed", st["delivery_errors"] == 0, st.to_string());
    let calls = log_calls(&t.team().log());
    v.check("the probe never sent a tick", !calls.iter().any(|(a, b)| a == "cadencer" && b == "tick"), "");
    t.team_mut().stop().await;
    Ok(())
}

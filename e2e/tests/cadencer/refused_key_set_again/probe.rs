//! A refused key, then the key set again on the running team: every agent, a lone lead
//! included, resumes (team #450).

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("refused_key_set_again", body);

/// The provider's key store (`cli::add_provider`: an env ref on the run's model key).
const KEYS: &str = "provider_keys";

/// A key the plug takes once the old one is refused, built from pieces.
fn fresh_key(tag: &str) -> String {
    ["sk-", "ant-", tag, "-", &fantastic_e2e::fixtures::token_hex(20)].concat()
}

/// Whether a request body is `agent`'s.
fn of(body: &str, agent: &str) -> bool {
    body.contains(&format!("You are `{agent}`"))
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t, Boot { cards: true }).await?;
    // THE TEAM, while the key is taken: a project lead with a worker on a task, and a second
    // project lead with no member, only its own scheduler (a tool) under it, on a task of its own
    let made = cli::create_project_lead(t).await?;
    let pl = made["id"].as_str().unwrap_or("").to_string();
    v.check("the registry created the project_lead", !pl.is_empty(), made.to_string());
    if pl.is_empty() {
        return Ok(());
    }
    let upto = t.model().served() + 3;
    let played = cli::hand_over(t, "[lane:pl] Start one worker and put it on the half_done task.", 120.0, Some(&pl), Some(upto)).await;
    v.check("the project lead started its worker and gave it a task", played, format!("served {}", t.model().served()));
    let w = t.team().runs_on(&["worker"]).await.into_iter().next().unwrap_or_default();
    v.check("the root's reflect lists the worker", !w.is_empty(), "");
    let upto = t.model().served() + 2;
    let played = cli::hand_over(t, "Start a second project lead.", 120.0, None, Some(upto)).await;
    let lone = t.team().runs_on(&["project_lead"]).await.into_iter().find(|id| *id != pl).unwrap_or_default();
    v.check("the lead started a second project lead", played && !lone.is_empty(), format!("served {}", t.model().served()));
    if w.is_empty() || lone.is_empty() {
        return Ok(());
    }
    let sched = team::create(t.team(), json!({"id": "lone_checkins", "parent_id": lone, "handler_module": "scheduler.tools"})).await;
    v.check("the second project lead has a tool under it and no member", sched.is_ok(), format!("{sched:?}"));
    let added = t.team().send("tasks", json!({"type": "add", "id": "lone_task", "source": "spec:lone_task", "holder": lone, "status": "running"})).await;
    v.check("the second project lead holds lone_task", added["status"] == "completed" && added["result"]["status"] == "running", added.to_string());

    // THE KEY IS REFUSED: the plug takes only a key the team does not have yet
    let m = t.model().clone();
    let served = m.served();
    let bad = fresh_key("e2e-bad");
    let good = fresh_key("e2e-good");
    m.accept_only(Some(&good));
    for (agent, text) in [(&lone, "[lane:lone] You hold lone_task: work on it."), (&w, "[lane:w1] You hold half_done: work on it.")] {
        let r = t.team().send(agent, json!({"type": "send", "client_id": "cli", "text": text})).await;
        v.check(format!("the operator's message reached {agent}"), r["status"] == "completed", r.to_string());
    }
    let both = m.until(|m| { let r = m.refused(); r.iter().any(|b| of(b, &lone)) && r.iter().any(|b| of(b, &w)) }, 60.0).await;
    v.check("the lone lead's pass and the worker's pass were refused for the key", both, format!("{} refused", m.refused().len()));
    let r = t.team().send("cadencer", json!({"type": "set", "cadence": 1, "stall_after": 0})).await;
    v.check("the operator sets the cadence to 1s and stall_after to 0", r["status"] == "completed", r.to_string());
    let wakes = |m: &fantastic_team_e2e::scripted::Scripted| m.refused().iter().filter(|b| of(b, &lone) && b.contains("wake: you hold lone_task")).count();
    let stalls = |m: &fantastic_team_e2e::scripted::Scripted| m.refused().iter().filter(|b| of(b, &pl) && b.contains("STALLED")).count();
    let tried = m.until(|m| wakes(m) >= 2 && stalls(m) >= 1, 60.0).await;
    v.check(
        "while the key is refused the cadencer keeps waking the lone lead and showing the stall to the project lead",
        tried,
        format!("{} wakes, {} stalled digests refused", wakes(&m), stalls(&m)),
    );
    v.check("no turn was played while the key was refused", m.served() == served, format!("served {} then {}", served, m.served()));

    // THE KEY IS SET AGAIN, on the running team, with the existing verbs. The store names an
    // environment variable, which takes no `set`: the ref moves to a store, then `set`.
    let host = t.plug.host();
    let rf = format!("model/{host}");
    let rec = t.team().agents().await.get(KEYS).cloned().unwrap_or_default();
    v.check("the provider's key store names an environment variable", rec["backend"] == "env", cut(&rec.to_string(), 300));
    let no = t.team().send(KEYS, json!({"type": "set", "ref": rf, "fields": {"api_key": good}})).await;
    v.check("an env store takes no set", no["status"] != "completed" || no["result"].get("error").is_some(), cut(&no.to_string(), 300));
    let file = t.run_dir.join("keys").join(format!("{KEYS}.yaml"));
    let moved = team::update(t.team(), KEYS, obj(json!({"backend": "file", "file": file.display().to_string(), "refs": {rf.clone(): {"host": host}}}))).await;
    v.check("the ref moves to a store (update_agent)", moved.is_ok(), format!("{moved:?}"));
    // a key kept in the store, still a refused one: the next pass reads it and is refused
    let before = m.refused().len();
    let set = t.team().result(KEYS, json!({"type": "set", "ref": rf, "fields": {"api_key": bad}})).await;
    v.check("a refused key is set in the store", set["stored"] == true, set.to_string());
    let read = m.until(|m| m.refused().len() > before, 30.0).await;
    v.check("the team reads the key from the store at its next request (still refused)", read && m.served() == served, format!("{} refused", m.refused().len()));
    // the key kept in the store is set again: every agent resumes, with no restart and no message
    let set = t.team().result(KEYS, json!({"type": "set", "ref": rf, "fields": {"api_key": good}})).await;
    v.check("the good key is set again in the store", set["stored"] == true, set.to_string());
    let from = m.keys().len();
    let ok = cli::wait_served(t, 90.0, None).await;
    v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let bodies = m.raw_bodies();
    let lanes = m.request_lanes();
    let played = |lane: &str, agent: &str| lanes.iter().zip(bodies.iter()).skip(served).any(|(l, b)| l == lane && of(b, agent));
    v.check("the lone lead resumed on its wake", played("lone", &lone), "");
    v.check("the project lead resumed on its digest and sent the worker on", played("pl", &pl), "");
    let cont = bodies.iter().skip(served).any(|b| of(b, &w) && b.contains("Your task half_done was cut"));
    v.check("the worker resumed on its lead's message", played("w1", &w) && cont, "");
    let keys = m.keys();
    v.check(
        "every request played after the key was set again carried that key",
        keys.len() > from && keys[from..].iter().all(|k| k.as_deref() == Some(good.as_str())),
        format!("{} request(s)", keys.len().saturating_sub(from)),
    );
    let st = t.team().result("cadencer", json!({"type": "status"})).await;
    v.check("no delivery failed", st["delivery_errors"] == 0, st.to_string());
    t.team_mut().stop().await;
    Ok(())
}

fn obj(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

//! Quiet mode: a lead with an idle member and work queued gets a short heartbeat every third
//! quiet beat. A member that works on an inquiry is busy in what the cadencer tells its lead, never
//! idle (#115).

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::scripted::{newest, Scripted};

const HEARTBEAT: &str = "heartbeat: 2 idle, 1 queued";

/// The sub-lead the project lead asks.
const ASKED: &str = "sub_docs";

fantastic_team_e2e::probe!("quiet_heartbeat", body);

/// The newest message of each of `agent`'s model requests that holds `needle` there, the notices
/// answered outside the script last.
fn told(m: &Scripted, agent: &str, needle: &str) -> Vec<String> {
    let mine = format!("You are `{agent}`");
    m.raw_bodies().iter().chain(m.notice_bodies().iter()).filter(|b| b.contains(&mine)).map(|b| newest(b)).filter(|n| n.contains(needle)).collect()
}

/// #115: the project lead starts a sub-lead, which holds no task, and asks it something (`inquiry`).
/// While the inquiry is open the sub-lead is busy in the cadencer's text.
async fn asked_member(t: &TeamCtx, v: &mut V, pl: &str) {
    let m = t.model().clone();
    let upto = m.served() + 3;
    let played = cli::hand_over(t, "Start a sub-lead and ask it how the docs stand.", 60.0, Some(pl), Some(upto)).await;
    v.check("the project lead started a sub-lead and its inquiry reached that one's model", played && m.request_lanes().iter().any(|l| l == "sub"), format!("served {}", m.served()));
    let st = t.team().result(ASKED, json!({"type": "status"})).await;
    v.check("the inquiry is open: the sub-lead has not answered its lead", st["inquiry_from"] == json!([pl]), cut(&st.to_string(), 300));
    let busy = format!("{ASKED}: busy");
    m.until(|m| !told(m, pl, &busy).is_empty(), 30.0).await;
    let line = told(&m, pl, &format!("{ASKED}: ")).last().cloned().unwrap_or_default();
    v.check("the digest shows the sub-lead as busy, not as idle", line.contains(&busy) && !line.contains(&format!("{ASKED}: idle")), cut(&line, 400));
    v.check("the digest's load counts it among the busy", line.contains("load: busy 1 idle 2"), cut(&line, 400));
    let before = told(&m, pl, "heartbeat:").len();
    m.until(|m| told(m, pl, "heartbeat:").len() > before, 30.0).await;
    let beat = told(&m, pl, "heartbeat:").into_iter().nth(before).unwrap_or_default();
    v.check("the next heartbeat counts the two workers as idle, not the sub-lead", beat.contains(HEARTBEAT), cut(&beat, 400));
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
    asked_member(t, v, &pl).await;
    v.check("the scripted model played every turn, none past the end", m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    t.team_mut().stop().await;
    Ok(())
}

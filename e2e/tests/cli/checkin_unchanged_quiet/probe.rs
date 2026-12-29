//! cli/checkin_unchanged_quiet (#415): two check-ins in a row with nothing changed between them
//! give the person one status message, not two. The check-in text carries the owner's sentence.
//! The check-in is scheduled with the card's condition (#482): it reaches the lead while the task
//! registry lists a running task and stops when none runs.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::scripted;

const TASK: &str = "Say how the team stands, then keep checking in.";
const SENTENCE: &str = "[check-in agents] check your agents. If the status is unchanged since your last check-in, answer \"unchanged\" and make no call.";
const ANSWER: &str = "Status: task received";
const CHECK_IN_ONE: &str = "Status: check-in one";
/// The turns up to the end of the pass that set the one running task done (the worker's among them).
const TO_THE_LAST_TASK: usize = 11;

fantastic_team_e2e::probe!("checkin_unchanged_quiet", body);

/// The model requests whose newest message holds a check-in, the ones answered outside the script
/// among them.
fn check_ins(m: &scripted::Scripted) -> usize {
    let holds = |raw: &str| {
        let body: Value = serde_json::from_str(raw).unwrap_or_default();
        body["messages"].as_array().and_then(|a| a.last()).is_some_and(|last| scripted::blocks(last).iter().any(|b| scripted::is_check_in(b)))
    };
    m.raw_bodies().iter().filter(|b| holds(b)).count() + m.outside().iter().filter(|(_, b)| holds(b)).count()
}

/// Wait until the lead's scheduler ticked `n` times more; whether it did. No event: a tick whose
/// condition says no publishes nothing, so its own count of ticks (`list`) is read.
async fn ticked(t: &TeamCtx, n: u64) -> bool {
    let end = fantastic_team_e2e::now() + 60.0;
    let mut from = None;
    loop {
        let r = t.team().send("lead_checkins", json!({"type": "list"})).await;
        if let Some(runs) = r["result"]["schedules"][0]["run_count"].as_u64() {
            if runs >= *from.get_or_insert(runs) + n {
                return true;
            }
        }
        if fantastic_team_e2e::now() > end {
            return false;
        }
        fantastic_team_e2e::sleep(0.2).await;
    }
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::start(t, Start { bundles: cli::create_bundles("lead_creates_two"), ..Start::default() }).await?;
    t.team().send(LEAD, json!({"type": "send", "client_id": "cli", "text": TASK})).await;
    let m = t.model().clone();
    let ok = cli::wait_served(t, 150.0, Some(TO_THE_LAST_TASK)).await;
    v.check("while its worker's task ran the lead got its check-ins", ok && check_ins(&m) >= 3, format!("served {}, {} check-ins", m.served(), check_ins(&m)));
    // #482: no task runs. A tick that read the registry before the task was done may still land: two
    // ticks pass first, then three more bring nothing
    let listed = t.team().result("tasks", json!({"type": "list", "status": "running"})).await;
    v.check("the registry lists no running task", listed["tasks"].as_array().is_some_and(Vec::is_empty), listed.to_string());
    let over = ticked(t, 2).await;
    let before = check_ins(&m);
    let quiet = ticked(t, 3).await;
    cli::settle(t, 0.8, 3.0).await;
    v.check("three ticks with no running task: no check-in reached the lead's model", over && quiet && check_ins(&m) == before, format!("ticked {over} {quiet}, {before} then {}", check_ins(&m)));
    // a task runs again: so does the check-in, which plays the lead's last turns
    let told = cli::hand_over(t, "Another task starts now: keep checking in.", 60.0, None, Some(TO_THE_LAST_TASK + 1)).await;
    let added = t.team().send("tasks", json!({"type": "add", "id": "watched_next", "source": "spec:watched_next", "holder": LEAD, "status": "running"})).await;
    v.check("a second task runs", told && added["result"]["status"] == "running", added.to_string());
    let ok = cli::wait_served(t, 60.0, None).await;
    v.check("with a task running again a check-in reached the lead", check_ins(&m) > before, format!("{before} then {}", check_ins(&m)));
    v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let carried = m
        .raw_bodies()
        .iter()
        .filter_map(|b| serde_json::from_str::<Value>(b).ok())
        .flat_map(|b| b["messages"].as_array().cloned().unwrap_or_default())
        .filter(|msg| msg["role"] == "user")
        .flat_map(|msg| scripted::blocks(&msg))
        .any(|b| scripted::is_check_in(&b) && b.contains(SENTENCE));
    v.check("the check-in the lead received carries the owner's sentence exactly", carried, SENTENCE.to_string());
    let rows = cli::history_rows(t.team(), LEAD).await;
    let head_of = |r: &Value| r["head"].as_str().unwrap_or_default().to_string();
    let said = |p: &str| rows.iter().filter(|r| r["role"] == "assistant" && head_of(r).starts_with(p)).count();
    let all: Vec<String> = rows.iter().filter(|r| r["role"] == "assistant").map(|r| cut(&head_of(r), 60)).collect();
    v.check("the person got the task's status", said(ANSWER) == 1, format!("{all:?}"));
    v.check("the person got exactly one check-in status (the second check-in answered \"unchanged\")", said(CHECK_IN_ONE) == 1, format!("{all:?}"));
    v.check("no other status followed: two statuses in all", said("Status") == 2, format!("{all:?}"));
    cli::check_ins_played(t, v, &["main"]).await;
    Ok(())
}

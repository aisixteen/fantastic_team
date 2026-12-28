//! cli/checkin_unchanged_quiet (#415): two check-ins in a row with nothing changed between them
//! give the person one status message, not two. The check-in text carries the owner's sentence.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::scripted;

const TASK: &str = "Say how the team stands, then keep checking in.";
const SENTENCE: &str = "[check-in agents] check your agents. If the status is unchanged since your last check-in, answer \"unchanged\" and make no call.";
const ANSWER: &str = "Status: task received";
const CHECK_IN_ONE: &str = "Status: check-in one";

fantastic_team_e2e::probe!("checkin_unchanged_quiet", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::start(t, Start { bundles: cli::create_bundles("lead_creates_two"), ..Start::default() }).await?;
    t.team().send(LEAD, json!({"type": "send", "client_id": "cli", "text": TASK})).await;
    let ok = cli::wait_served(t, 150.0, None).await;
    let m = t.model().clone();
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

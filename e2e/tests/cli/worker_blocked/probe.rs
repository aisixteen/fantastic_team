//! worker_blocked (#402): a worker whose tool is missing reports `blocked:` to the lead in its
//! first pass after the failure, and the lead relays the line to the person who sent its first
//! message (the line heads its answer's text, above its calls). Lanes keep the one scripted plug
//! in order: w1 fails and reports, then the lead's relay turn (`after`).

use fantastic_team_e2e::prelude::*;
use regex::Regex;

const TASK: &str = "Build the page bundle: have a worker do it.";
const BLOCKED: &str = "blocked: esbuild-e2e-absent is not installed — the worker's sandbox has no esbuild-e2e-absent and no Go to build it — esbuild-e2e-absent on the sandbox PATH";

/// The start of [`BLOCKED`] a history row's `head` keeps.
const BLOCKED_HEAD: &str = "blocked: esbuild-e2e-absent is not installed — the worker's sandbox";

fantastic_team_e2e::probe!("worker_blocked", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let before = scenarios::create_two_start(t, v).await?;
    t.team().send(LEAD, json!({"type": "send", "client_id": "cli", "text": TASK})).await;
    cli::wait_served(t, 120.0, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let creates = scenarios::creates_of(t);
    v.check("the lead created 1 worker", creates.len() == 1, format!("{creates:?}"));
    // the worker's own requests: the first starts its task, the second reads the failed command
    let w1: Vec<String> = m.raw_bodies().into_iter().zip(m.request_lanes()).filter(|(_, l)| l == "w1").map(|(b, _)| b).collect();
    let missing = Regex::new(r#"exit_code\\?"\s*:\s*127"#)?;
    let failed_at = w1.iter().position(|b| missing.is_match(b));
    v.check("the worker's command failed as a missing tool (exit code 127)", failed_at.is_some(), format!("{} worker requests", w1.len()));
    v.check(
        "the worker reported in its first pass after the failure (two requests: the task, the failure)",
        failed_at == Some(1) && w1.len() == 2,
        format!("failure read in request {failed_at:?} of {}", w1.len()),
    );
    cli::reports_reached(t, v, &[BLOCKED], "main");
    let rows = cli::history_rows(t.team(), LEAD).await;
    // a history row's `head` is the start of its text: the answer the person reads opens with the line
    let head_of = |r: &Value| r["head"].as_str().unwrap_or_default().to_string();
    let relayed = rows.iter().any(|r| r["role"] == "assistant" && head_of(r).starts_with(BLOCKED_HEAD));
    let relay_rows: Vec<String> = rows.iter().filter(|r| r["role"] == "assistant").map(|r| cut(&head_of(r), 80)).collect();
    v.check("the lead relayed the blocked line to the person: its answer's text starts with it", relayed, format!("{relay_rows:?}"));
    let tree = cli::tree(t.team()).await;
    v.check("the blocked worker is deleted", !creates.iter().any(|s| tree.contains_key(s)), format!("{creates:?}"));
    scenarios::created_cleaned_up(t, v, &before).await;
    Ok(())
}

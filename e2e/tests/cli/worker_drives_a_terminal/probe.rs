//! A worker drives a terminal job through its own exec: start on a pty, write, output, stop.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("worker_drives_a_terminal", body);

/// The newest message of a request alone: the request holds the system text and the whole
/// conversation too, whose words are not this reply's.
fn newest(raw: &str) -> String {
    let b: Value = serde_json::from_str(raw).unwrap_or_default();
    b["messages"].as_array().and_then(|a| a.last()).map(|x| x.to_string().replace('\\', "")).unwrap_or_default()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t).await?;
    let played = cli::hand_over(t, "Drive a terminal, then do what the script says", 120.0, None, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn", played && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let bodies = m.raw_bodies();
    // the request after a call carries its reply in its newest message; the one after the last
    // `status` the job list
    let after = |k: usize| bodies.get(k).map(|b| newest(b)).unwrap_or_default();
    v.check("the pty job started", after(1).contains("\"pty\":true"), "");
    v.check("`write` was accepted", after(2).contains("written"), "");
    // the echo runs asynchronously: `output` is read twice and the second request holds both replies
    v.check("`output` shows what the shell printed (TERM-22)", after(5).contains("TERM-22"), "");
    // the job's end message and the reply to `stop` come in either order: the reply is in one of the
    // requests after the call
    v.check("`stop` killed the job", (6..bodies.len()).any(|k| after(k).contains("\"killed\":1")), "");
    let last = bodies.last().map(|b| newest(b)).unwrap_or_default();
    v.check("the job no longer runs in `status` (listed as stopping or stopped)", (last.contains("\"status\":\"stopped\"") || last.contains("\"status\":\"stopping\"")) && !last.contains("\"status\":\"running\""), last.chars().take(300).collect::<String>());
    t.team_mut().stop().await;
    Ok(())
}

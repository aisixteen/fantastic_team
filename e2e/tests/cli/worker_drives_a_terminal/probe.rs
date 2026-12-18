//! A worker drives a terminal job through its own exec: start on a pty, write, output, stop.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("worker_drives_a_terminal", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t, Boot::default()).await?;
    let played = cli::hand_over(t, "Drive a terminal, then do what the script says", 120.0, None, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn", played && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let bodies: Vec<String> = m.raw_bodies().iter().map(|b| b.replace('\\', "")).collect();
    // the request after `output` carries its reply; the one after the last `status` the job list
    let after = |k: usize| bodies.get(k).cloned().unwrap_or_default();
    v.check("the pty job started", after(1).contains("\"pty\":true"), "");
    v.check("`write` was accepted", after(2).contains("written"), "");
    // the echo runs asynchronously: `output` is read twice and the second request holds both replies
    v.check("`output` shows what the shell printed (TERM-22)", after(5).contains("TERM-22"), "");
    v.check("`stop` killed the job", after(6).contains("killed"), "");
    // the last reply alone (the request holds the whole conversation, the earlier `status` too)
    let last = m.raw_bodies().last().and_then(|b| serde_json::from_str::<Value>(b).ok()).and_then(|b| b["messages"].as_array().and_then(|a| a.last().cloned())).map(|x| x.to_string().replace('\\', "")).unwrap_or_default();
    v.check("the job no longer runs in `status` (listed as stopping or stopped)", (last.contains("\"status\":\"stopped\"") || last.contains("\"status\":\"stopping\"")) && !last.contains("\"status\":\"running\""), last.chars().take(300).collect::<String>());
    t.team_mut().stop().await;
    Ok(())
}

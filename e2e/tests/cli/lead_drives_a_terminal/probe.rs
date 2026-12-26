//! A lead's terminal (team #540): the scripted lead makes it through the registry on the shipped
//! rules with the call its card shows, drives its shell, and finds it again after a restart.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("lead_drives_a_terminal", body);

/// The script turns before the restart.
const BEFORE: usize = 7;

/// The newest message of a request alone: the request holds the system text and the whole
/// conversation too, whose words are not this reply's.
fn newest(raw: &str) -> String {
    let b: Value = serde_json::from_str(raw).unwrap_or_default();
    b["messages"].as_array().and_then(|a| a.last()).map(|x| x.to_string().replace('\\', "")).unwrap_or_default()
}

/// The registry's reply heads and call replies in a request's messages that carry an `error`.
fn refusals(raw: &str) -> Vec<String> {
    let b: Value = serde_json::from_str(raw).unwrap_or_default();
    b["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["role"] == "user")
        .map(|m| m["content"].to_string().replace('\\', ""))
        .filter(|s| s.contains("\"error\":") || s.contains("create error]"))
        .collect()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let env = vec![
        // the shell a person's team inherits, and a variable only the team's own start names
        ("SHELL".to_string(), "/bin/sh".to_string()),
        ("E2E_TERMINAL_MARK".to_string(), "inherited".to_string()),
    ];
    cli::start(t, Start { registry: true, env, ..Start::default() }).await?;
    let before = cli::tree(t.team()).await;
    let played = cli::hand_over(t, "Open a terminal and do what the script says.", 120.0, None, Some(BEFORE)).await;
    let m = t.model().clone();
    v.check("the lead played its first part", played && m.served() == BEFORE, format!("served {} of {BEFORE}", m.served()));
    let made: Vec<(String, (String, String))> = cli::tree(t.team()).await.into_iter().filter(|(id, _)| !before.contains_key(id)).collect();
    let one = made.len() == 1 && made[0].1 .0 == "exec_bridge.tools" && made[0].1 .1 == LEAD;
    v.check("the lead made one agent: a terminal under itself", one, format!("{made:?}"));
    let Some((id, _)) = made.first().cloned() else {
        return Ok(());
    };
    let work = t.work.join("work");
    let rec = t.team().agents().await.get(&id).cloned().unwrap_or_default();
    let set = rec["cwd"] == "work" && rec["inherit_env"] == json!(["*"]) && rec["shell"] == "login";
    v.check("its record names the work folder, the whole environment and the login shell", set, cut(&rec.to_string(), 400));

    let bodies = m.raw_bodies();
    let after = |k: usize| bodies.get(k).map(|b| newest(b)).unwrap_or_default();
    v.check("the create's end reached the lead before it called the terminal", after(1).contains("[bundles create done]") && after(1).contains(&id), cut(&after(1), 400));
    v.check("the shell started on a terminal with no command named", after(2).contains("\"pty\":true"), cut(&after(2), 400));
    v.check("`write` was accepted", after(3).contains("written"), cut(&after(3), 300));
    // the shell runs beside the lead: `tail` is read twice
    let folder = work.canonicalize().unwrap_or(work);
    let want = format!("SUM-42 inherited in {}", folder.display());
    v.check("the lead reads what its command printed: the inherited variable, in the work folder", [4, 5].iter().any(|k| after(*k).contains(&want)), format!("want {want}: {}", cut(&after(5), 900)));
    let ended = after(6);
    v.check("a command typed with `; exit` wakes the lead at its end, with its last lines", ended.contains("[exec job") && ended.contains("ended]") && ended.contains("LAST-42"), cut(&ended, 900));

    cli::settle(t, 1.0, 15.0).await;
    t.team_mut().stop().await;
    t.team_mut().start_headless().await?;
    let again = cli::tree(t.team()).await;
    v.check("after a restart the terminal is still there, under the lead", again.get(&id) == Some(&made[0].1), format!("{:?}", again.get(&id)));
    let played = cli::hand_over(t, "Use the terminal again, then remove it.", 120.0, None, None).await;
    v.check("the scripted model played every turn, none past the end", played && m.consumed() && m.overrun() == 0, format!("served {} of {} · overrun {}", m.served(), m.turn_count(), m.overrun()));
    let bodies = m.raw_bodies();
    let after = |k: usize| bodies.get(k).map(|b| newest(b)).unwrap_or_default();
    v.check("it starts a shell again: the lead reads its output", [BEFORE + 3, BEFORE + 4].iter().any(|k| after(*k).contains("AGAIN-43")), cut(&after(BEFORE + 4), 900));
    v.check("`stop` ended the shell, and its end reached the lead", after(BEFORE + 5).contains("ended]"), cut(&after(BEFORE + 5), 600));
    let left = cli::tree(t.team()).await;
    v.check("the lead deleted the terminal, and nothing else changed", left == before, format!("{:?}", left.keys().filter(|k| !before.contains_key(*k)).collect::<Vec<_>>()));
    let refused: Vec<String> = bodies.last().map(|b| refusals(b)).unwrap_or_default();
    v.check("no call of the lead's was refused", refused.is_empty(), cut(&refused.join("\n"), 900));
    t.team_mut().stop().await;
    Ok(())
}

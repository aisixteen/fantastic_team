//! lead_creates_program_agent: the lead makes a program agent (`py_agent.tools`) through the
//! registry, live: from the shipped starter (calls `hello`), then from code it wrote into that
//! folder (`echo`); the page sees each make, and the delete of the first, on the registry's stream as it happens.

use fantastic_e2e::ws;
use fantastic_team_e2e::prelude::*;
use regex::Regex;

const TASK: &str = "Make a program agent from the python starter, call it, then make one from your own code and call it.";
const BUNDLE: &str = "py_agent.tools";

fantastic_team_e2e::probe!("lead_creates_program_agent", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let port = fantastic_e2e::host::free_port()?;
    cli::start(t, Start { args: Some(cli::webui_args(port)), setup: Some("setup".into()), ..Start::default() }).await?;
    // the page's view of the registry: its own stream, through the web host
    // the port the team serves (the start picks another when this one was taken, #325)
    let page = ws::collect(t.team().port.unwrap_or(port), "bundles");
    let ok = cli::hand_over(t, TASK, 120.0, Some(LEAD), None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let bodies = m.raw_bodies();
    let all = bodies.join("\n");
    // the registry's answers the lead read: every make's end
    let ends: Vec<String> = Regex::new(r"\[(?:bundles create (?:done|error)\] \{|reply to \d+ · bundles create)[^\n]{0,300}")?
        .find_iter(&all)
        .map(|x| cut(x.as_str(), 300))
        .collect();
    let made: Vec<String> = Regex::new(r#"\[bundles create done\] \{[^\n]{0,40}?\\?"id\\?":\s*\\?"(\w+)"#)?
        .captures_iter(&all)
        .map(|c| c[1].to_string())
        .fold(Vec::new(), |mut a, s| {
            if !a.contains(&s) {
                a.push(s);
            }
            a
        });
    v.check("the registry made two program agents for the lead (starter, own code)", made.len() == 2, format!("made {made:?}; ends {ends:?}"));
    let hello = Regex::new(r#"greeting\\?"\s*:\s*\\?"hello, e2e"#)?;
    v.check("the starter's `hello` answered the lead", hello.is_match(&all), format!("{} requests", bodies.len()));
    let echo = Regex::new(r#"\\?"echo\\?"\s*:\s*\\?"e2e-echo-7"#)?;
    v.check("the lead's own program answered `echo` (its code, written by the lead)", echo.is_match(&all), format!("{} requests", bodies.len()));
    // the second agent is live under the lead, a py_agent on the folder, with no line handed out
    let agents = t.team().agents().await;
    let tree = cli::tree(t.team()).await;
    let second = made.get(1).cloned().unwrap_or_default();
    let rec = agents.get(&second).cloned().unwrap_or(Value::Null);
    v.check(
        "the program agent sits under the lead, a py_agent with the lead's verbs and folder",
        tree.get(&second).is_some_and(|(_, p)| p == LEAD) && rec["handler_module"] == BUNDLE && rec["verbs"].get("echo").is_some(),
        format!("{second}: {}", cut(&rec.to_string(), 300)),
    );
    let can_empty = rec["can"].as_object().is_none_or(Map::is_empty);
    v.check("the registry handed the program agent no line (`can` empty)", can_empty, format!("can {}", rec["can"]));
    // the two agents it goes through, made in the same call, below it (fantastic #1325)
    let (exec, files) = (format!("{second}_exec"), format!("{second}_files"));
    let below = |id: &String, kind: &str| tree.get(id).is_some_and(|(_, p)| *p == second) && agents.get(id).is_some_and(|a| a["handler_module"] == kind);
    v.check(
        "its exec agent and its file agent sit below it; the exec agent's one line is `result` on it",
        below(&exec, "exec_bridge.tools") && below(&files, "file_bridge.tools") && agents[&exec]["can"] == json!({second.as_str(): {"call": ["result"]}}),
        format!("{exec}: {}", cut(&agents.get(&exec).cloned().unwrap_or(Value::Null).to_string(), 300)),
    );
    let first = made.first().cloned().unwrap_or_default();
    let left: Vec<&String> = tree.keys().filter(|id| !first.is_empty() && id.starts_with(&first)).collect();
    v.check("the starter agent the lead deleted is gone, its two agents with it", !first.is_empty() && left.is_empty(), format!("{first}: {left:?}"));
    // THE PAGE, LIVE: the registry's stream carried each make's end and each new agent
    let events = page.snapshot();
    let done_for = |id: &str| events.iter().any(|e| e["type"] == "agent_done" && e["status"] == "done" && e["result"]["id"] == id);
    let added = |id: &str| events.iter().any(|e| e["type"] == "fleet_changed" && e["change"] == "added" && e["agent"] == id && e["bundle"] == BUNDLE);
    let kinds: Vec<String> = events.iter().map(|e| format!("{}:{}", e["type"].as_str().unwrap_or("?"), e["change"].as_str().or(e["status"].as_str()).unwrap_or(""))).collect();
    v.check("the page saw each make end `done` on the registry's stream", made.len() == 2 && made.iter().all(|i| done_for(i)), format!("events {kinds:?}"));
    v.check("the page saw each new program agent added to the fleet", made.len() == 2 && made.iter().all(|i| added(i)), format!("events {kinds:?}"));
    // #474: a tool agent the rules hand lines to leaves the fleet as an agent on a card does: one event
    // for the starter the lead deleted, after the one of its make, and none for the agent still there
    let changes = |id: &str| -> Vec<String> {
        let mine = events.iter().filter(|e| e["type"] == "fleet_changed" && e["agent"] == id);
        mine.map(|e| format!("{} {}", e["change"].as_str().unwrap_or("?"), e["bundle"].as_str().unwrap_or("?"))).collect()
    };
    let (came, went) = (format!("added {BUNDLE}"), format!("removed {BUNDLE}"));
    v.check("the page saw the deleted program agent leave the fleet, once, after it was added", changes(&first) == [came.clone(), went], format!("{:?}", changes(&first)));
    v.check("the program agent still there was only added", changes(&second) == [came], format!("{:?}", changes(&second)));
    Ok(())
}

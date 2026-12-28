//! worker_wrong_calls_get_hints: each wrong call a worker made on the live box comes back
//! with its fix in the refusal it reads next; its corrected report reaches the lead.

use fantastic_team_e2e::prelude::*;

const TASK: &str = "Have a worker check the box and report.";

fantastic_team_e2e::probe!("worker_wrong_calls_get_hints", body);

/// The worker's request bodies, in order.
fn lane(t: &TeamCtx, name: &str) -> Vec<String> {
    let m = t.model();
    m.raw_bodies().into_iter().zip(m.request_lanes()).filter(|(_, l)| l == name).map(|(b, _)| b).collect()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let before = scenarios::create_two_start(t, v).await?;
    let ok = cli::hand_over(t, TASK, 150.0, Some(LEAD), None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let w = lane(t, "w1");
    // request k (1-based) reads the answer to the worker's turn k
    // the reply the worker reads last: from the last reply head on (never its prompt)
    let read = |k: usize| {
        let b: Value = serde_json::from_str(&w.get(k).cloned().unwrap_or_default()).unwrap_or(Value::Null);
        let last = b["messages"].as_array().and_then(|m| m.last()).cloned().unwrap_or(Value::Null);
        match &last["content"] {
            Value::String(s) => s.clone(),
            Value::Array(a) => a.iter().filter_map(|x| x["text"].as_str()).collect::<Vec<_>>().join("\n"),
            _ => String::new(),
        }
    };
    let tail_of = |k: usize| cut(&read(k).chars().rev().take(900).collect::<String>().chars().rev().collect::<String>(), 900);
    let has = |k: usize, all: &[&str]| all.iter().all(|n| read(k).contains(n));
    v.check("`message` to the lead: refused, naming the verb the lead answers (`send`)", has(1, &["unknown verb 'message'", "lead answers: send", "unhandled"]), tail_of(1));
    // the JSON call form reads the call and leaves the stray `}` (the live refusal was the xml
    // form's, which names the `}` to remove): the call ran, once
    v.check("a stray `}` after a JSON call: the call still ran", has(2, &["worker_exec run", "\"exit_code\":0"]) && !has(2, &["your own call was wrong"]), tail_of(2));
    v.check("`run` with `timeout`: refused, naming the args `run` takes", has(3, &["unknown argument 'timeout'", "bad_arg", "run takes"]), tail_of(3));
    v.check("`run` with a shell line as `command`: it ran", has(4, &["worker_exec run", "\"exit_code\":0", "LINE-OK"]) && !has(4, &["your own call was wrong"]), tail_of(4));
    v.check("`tail` past its cap: refused, naming the cap (500)", has(5, &["bad_arg", "<= 500"]), tail_of(5));
    // a call cut before its end is no call that ran: it is asked again inside the pass, and the
    // call written next runs
    v.check("a broken call: reported as malformed, nothing of it ran", has(6, &["[malformed call — nothing ran]"]) && !has(6, &["\"exit_code\""]), tail_of(6));
    v.check("the call written after the report ran", has(7, &["worker_exec run", "\"exit_code\":0", "ASKED-AGAIN-OK"]), tail_of(7));
    cli::reports_reached(t, v, &["done: HINTS-OK every wrong call was refused with its fix"], "main");
    scenarios::created_cleaned_up(t, v, &before).await;
    Ok(())
}

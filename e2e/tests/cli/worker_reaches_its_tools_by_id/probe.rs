//! worker_reaches_its_tools_by_id (team #508, #509): a fresh worker on the stock card reads its
//! exec and file bridge by the ids its `can` holds, reaches both by those ids; a report in
//! another form sent with its `done` is refused and the refusal wakes it at once; its report in
//! the form its card shows reaches the lead in one call. It waits for a command by starting it
//! and ending its pass: the job's end wakes it (#399).

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::scripted::newest;

fantastic_team_e2e::probe!("worker_reaches_its_tools_by_id", body);

const TASK: &str = "Have a worker run a command, write a note and report.";
const REPORT: &str = "done T1: TOOLS-OK the exec ran and note.txt is written";

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::start(t, Start::default()).await?;
    let ok = cli::hand_over(t, TASK, 150.0, Some(LEAD), None).await;
    let m = t.model().clone();
    v.check(
        "the scripted model played every turn, none past the end",
        ok && m.consumed(),
        format!("served {} of {}", m.served(), m.turn_count()),
    );
    let lane = |name: &str| -> Vec<String> {
        m.raw_bodies()
            .into_iter()
            .zip(m.request_lanes())
            .filter(|(_, l)| l == name)
            .map(|(b, _)| b)
            .collect()
    };
    let w = lane("w1");
    // the system block: one text, or text blocks (a cached part apart)
    let system = w
        .first()
        .and_then(|b| serde_json::from_str::<Value>(b).ok())
        .map(|b| match &b["system"] {
            Value::String(s) => s.clone(),
            Value::Array(a) => a
                .iter()
                .filter_map(|x| x["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::new(),
        })
        .unwrap_or_default();
    v.check(
        "the worker's directive names its exec and its file bridge by id, in its list and in its calls",
        system.contains("- `worker_exec`, the worker's exec") && system.contains("`worker_files`, the worker's file bridge") && system.contains("`send` `worker_exec` the verb `start`"),
        cut(&system, 400),
    );
    // the card alone (the base block names `bundles` as a `reflect` argument)
    let card = system
        .find("# The worker directive")
        .map_or(system.as_str(), |at| &system[at..]);
    let others: Vec<&str> = ["bundles", "tasks", "github", "kernel_state"]
        .into_iter()
        .filter(|id| card.contains(&format!("`{id}`")) || card.contains(&format!("→ {id}:")))
        .collect();
    v.check(
        "the worker's directive names no agent it holds no line on",
        others.is_empty(),
        format!("{others:?}"),
    );
    v.check(
        "the worker's directive shows its report as a whole call",
        ["with the verb `send` and your report as `text`:", "PARENT", "done TASK: RESULT"].iter().all(|s| system.contains(s)),
        cut(&system, 300),
    );
    // every request the worker made, the ones answered outside the script too (a late reply wake)
    let all: Vec<String> = w
        .iter()
        .cloned()
        .chain(m.outside().into_iter().map(|(_, b)| b))
        .collect();
    let ran = all
        .iter()
        .any(|b| b.contains("worker_exec run") && b.contains("\\\"exit_code\\\":0"));
    v.check(
        "the worker's exec answered its `run` by id (exit code 0)",
        ran,
        format!("{} worker requests", all.len()),
    );
    // #399: it started a command and ended its pass; what it reads next is the job's end
    let ended = w.get(2).map(|b| newest(b)).unwrap_or_default();
    v.check(
        "the end of the command the worker started woke it, with what the command printed",
        ended.contains("[exec job ") && ended.contains(" ended]") && ended.contains("WAITED-42"),
        cut(&ended, 400),
    );
    let asked: Vec<(String, String)> = log_calls(&t.team().log())
        .into_iter()
        .filter(|(a, b)| a == "worker_exec" && ["status", "tail", "output"].contains(&b.as_str()))
        .collect();
    v.check(
        "nobody asked the exec how the command stands meanwhile",
        asked.is_empty(),
        format!("{asked:?}"),
    );
    let note = std::fs::read_to_string(t.work.join("work").join("note.txt")).unwrap_or_default();
    v.check(
        "the worker's file bridge wrote note.txt by id",
        note == "TOOLS-OK",
        note,
    );
    let unknown = all
        .iter()
        .any(|b| b.contains("unknown_agent") || b.contains("no agent '"));
    v.check(
        "no call of the worker named an agent it does not reach",
        !unknown,
        "",
    );
    // a report in another form, sent with the `done` that ends the pass: its refusal wakes the
    // worker at once, and the worker's next pass reads it
    let woke = w
        .last()
        .is_some_and(|b| b.contains("unknown verb 'message'") && b.contains("lead answers: send"));
    v.check(
        "a refused report sent with the `done` woke the worker at once, with the form to use",
        woke,
        cut(&w.last().cloned().unwrap_or_default(), 300),
    );
    v.check(
        "the refused report never reached the lead",
        !lane("main").iter().any(|b| b.contains("WRONG-FORM")),
        "",
    );
    let mains = lane("main");
    let reads = mains.iter().filter(|b| b.contains(REPORT)).count();
    v.check(
        "the report in the documented form reached the lead in one call",
        reads >= 1 && w.iter().filter(|b| b.contains(REPORT)).count() <= 1,
        format!("the lead read it in {reads} request(s)"),
    );
    cli::reports_reached(t, v, &[REPORT], "main");
    t.team_mut().stop().await;
    Ok(())
}

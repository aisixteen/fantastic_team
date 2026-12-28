//! Work with no repository, killed in the middle (team #499): the team is killed with SIGKILL
//! while a worker's pass on its part is in flight, and started again from its folder.
//!
//! The work is three entries of `tasks` (the whole, held by the lead, and a part per file), so
//! it comes back with the folder. The first beat after the restart wakes the lead and the worker
//! that hold a task; the lead's wake comes in one message with the cadencer's check. The lead
//! holds its ledger against `tasks`, the worker does its part again from the file, and the work
//! ends as it would have: each task `done` once, no part added twice, the files changed.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::scripted::{digest_holds, Scripted};

fantastic_team_e2e::probe!("context_on_disk_restart", body);

const TASK: &str = "notes-review";
const SOURCE: &str = "folder notes: review it and name a source for each note";
const CHECK: &str = "Check: is everything that was pending completed, by you and by your workers?";
const WAKE: &str = "wake: you hold notes-review, continue";
const BUSY: &str = "w_a: busy · notes-review/a";
const A: &str = "# Boiling\n\nWater boils at 100 C at sea level.\n\nSource: a physics handbook.\n";
const B: &str = "# Light\n\nLight takes about eight minutes from the Sun to the Earth.\n\nSource: an astronomy handbook.\n";

/// The registry's rows (`list`), each as (id, status, holder).
async fn rows(t: &TeamCtx) -> Vec<(String, String, String)> {
    let list = t.team().result("tasks", json!({"type": "list"})).await;
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    list["tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| (text(&r["id"]), text(&r["status"]), text(&r["holder"])))
        .collect()
}

/// The requests whose newest message is a digest holding `text`: the ones that played a turn and
/// the ones answered outside the script (a digest may come in one pass with a call's reply).
fn told(m: &Scripted, text: &str) -> usize {
    let outside = m.outside().into_iter().map(|(_, b)| b);
    m.raw_bodies()
        .into_iter()
        .chain(outside)
        .filter(|b| digest_holds(b, text))
        .count()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t).await?;
    // the person's part: the lead's model, the folder with its two files, a short cadence
    let model = t.vars.get("model_name").cloned().unwrap_or_default();
    team::update(
        t.team(),
        LEAD,
        fantastic_team_e2e::setup::lead_fields(&model),
    )
    .await?;
    let notes = t.run_dir.join("work").join("notes");
    std::fs::create_dir_all(&notes)?;
    std::fs::write(
        notes.join("a.md"),
        "# Boiling\n\nWater boils at 90 C at sea level.\n",
    )?;
    std::fs::write(
        notes.join("b.md"),
        "# Light\n\nLight takes about eight minutes from the Sun to the Earth.\n",
    )?;
    let set = t
        .team()
        .send("cadencer", json!({"type": "set", "cadence": 2}))
        .await;
    v.check(
        "the person sets the cadence to 2s",
        set["result"]["cadence"] == 2,
        set.to_string(),
    );
    // the first beat of this start goes by before the work comes: it is the one that wakes
    let mut ticked = false;
    for _ in 0..40 {
        let st = t.team().result("cadencer", json!({"type": "status"})).await;
        ticked = st["ticks"].as_u64().unwrap_or(0) >= 1;
        if ticked {
            break;
        }
        fantastic_team_e2e::sleep(0.5).await;
    }
    v.check("the cadencer beat once before the work came", ticked, "");
    let played = cli::hand_over(
        t,
        "Review the folder `notes` and improve it: correct what is wrong, and name a source for each note. There is no repository.",
        120.0,
        None,
        Some(9),
    )
    .await;
    let m = t.model().clone();
    v.check(
        "the lead recorded the work, started two workers and handed the first part out",
        played,
        format!("served {}", m.served()),
    );
    let working = m
        .until(
            |m| m.request_lanes().iter().any(|l| l == "wa") && m.in_flight() > 0,
            60.0,
        )
        .await;
    v.check(
        "the worker's pass on its part is in flight",
        working,
        format!("in flight {}", m.in_flight()),
    );
    // a digest told the lead its worker is on the part, and two more beats went by: the
    // cadencer's row of that tree is in the store
    let shown = m.until(|m| told(m, BUSY) >= 1, 60.0).await;
    let checks = told(&m, CHECK);
    let stored = m.until(|m| told(m, CHECK) >= checks + 2, 60.0).await;
    v.check(
        "the lead was told its worker holds the part, and asked the check after it",
        shown && stored,
        "",
    );
    let before = rows(t).await;
    let want = vec![
        (TASK.to_string(), "running".to_string(), LEAD.to_string()),
        (
            "notes-review/a".to_string(),
            "running".to_string(),
            "w_a".to_string(),
        ),
        (
            "notes-review/b".to_string(),
            "waiting".to_string(),
            String::new(),
        ),
    ];
    v.check(
        "before the kill: the task and part a are running, part b waits",
        before == want,
        format!("{before:?}"),
    );
    let state = t.team().state();
    let on_disk = |t: &TeamCtx| {
        let disk = t.team().disk_records();
        disk.get("cadencer").is_some_and(|c| c["cadence"] == 2)
            && disk.contains_key("w_a")
            && disk.contains_key("w_b")
    };
    let landed = fantastic_e2e::fswatch::until(&state, || on_disk(t), 60.0).await;
    v.check(
        "the cadence and both workers' records are on disk before the kill",
        landed,
        "",
    );
    let code = t.team_mut().kill().await;
    v.check(
        "the team was killed (SIGKILL, no drain)",
        code == Some(-9),
        format!("{code:?}"),
    );

    t.team_mut().start_headless().await?;
    let after = rows(t).await;
    v.check(
        "after the restart the three entries are there as they were",
        after == want,
        format!("{after:?}"),
    );
    let done = cli::wait_served(t, 150.0, None).await;
    v.check(
        "the scripted model played every turn, none past the end",
        done && m.consumed(),
        format!("served {} of {}", m.served(), m.turn_count()),
    );
    let woke = m
        .raw_bodies()
        .iter()
        .any(|b| digest_holds(b, WAKE) && digest_holds(b, CHECK));
    v.check(
        "the lead's wake after the restart came in one message with the check",
        woke,
        "",
    );
    let again = m
        .raw_bodies()
        .iter()
        .zip(m.request_lanes())
        .any(|(b, l)| l == "wa" && digest_holds(b, "wake: you hold notes-review/a, continue"));
    v.check(
        "the first beat after the restart woke the worker that holds part a",
        again,
        "",
    );
    let end = t.team().result("tasks", json!({"type": "list"})).await;
    let end = end["tasks"].as_array().cloned().unwrap_or_default();
    let ended = |id: &str, by: &str| {
        end.iter().filter(|r| r["id"] == id).count() == 1
            && end
                .iter()
                .any(|r| r["id"] == id && r["status"] == "done" && r["report"]["from"] == by)
    };
    v.check(
        "each task ended done once, and no part was added twice",
        end.len() == 3
            && ended(TASK, LEAD)
            && ended("notes-review/a", "w_a")
            && ended("notes-review/b", "w_b"),
        format!("{end:?}"),
    );
    let whole = t
        .team()
        .result("tasks", json!({"type": "get", "id": TASK}))
        .await;
    v.check(
        "the task kept the person's line as its source",
        whole["source"] == SOURCE,
        whole.to_string(),
    );
    let read = |f: &str| std::fs::read_to_string(notes.join(f)).unwrap_or_default();
    v.check(
        "the files hold the result",
        read("a.md") == A && read("b.md") == B,
        format!("{} / {}", read("a.md"), read("b.md")),
    );
    let workers = t.team().runs_on(&["worker"]).await;
    v.check(
        "no worker is left",
        workers.is_empty(),
        format!("{workers:?}"),
    );
    t.team_mut().stop().await;
    Ok(())
}

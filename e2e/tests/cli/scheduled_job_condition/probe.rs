//! cli/scheduled_job_condition (team #447): a scheduled job set up with the README's four calls.
//! While its command prints nothing the job ticks and the model server gets no request. Once it
//! prints, the lead gets one message and follows it: `pause` on the job's scheduler, the task
//! running, the work (here: the command that makes the condition go away), the report, the
//! task done, `resume`. The check that runs at the resume prints nothing, so no second message
//! comes.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("scheduled_job_condition", body);

const JOB: &str = "scheduler_coverage";
const TEXT: &str = "[job coverage] Unit coverage is below 95%. First call `pause` on `scheduler_coverage`. Set the task `scheduler_coverage` running. Do the work. Then `report` the result on the task, set it `done`, and call `resume` on `scheduler_coverage` as your very last call.";

/// The job's schedule as `list` shows it.
async fn schedule(t: &TeamCtx) -> Value {
    let r = t.team().send(JOB, json!({"type": "list"})).await;
    r["result"]["schedules"][0].clone()
}

/// Wait until the job ticked `n` more times than `from`; the count then.
async fn ticked(t: &TeamCtx, from: u64, n: u64) -> u64 {
    let end = fantastic_team_e2e::now() + 30.0;
    loop {
        let runs = schedule(t).await["run_count"].as_u64().unwrap_or(0);
        if runs >= from + n || fantastic_team_e2e::now() > end {
            return runs;
        }
        // NO EVENT: a tick whose check says no publishes nothing; `list` is read on this grain
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::start(t, Start::default()).await?;
    // THE SETUP, as the README has it: the scheduler with its two lines, the task, the schedule
    let made = team::create(
        t.team(),
        json!({"id": JOB, "parent_id": LEAD, "handler_module": "scheduler.tools",
            "can": {(LEAD): {"call": ["send"]}, "worker_exec": {"call": ["run"]}}}),
    )
    .await;
    v.check("the command line makes the job's scheduler under the lead, with its two lines", made.is_ok(), format!("{made:?}"));
    let added = t.team().send("tasks", json!({"type": "add", "id": JOB, "source": "schedule:scheduler_coverage", "holder": LEAD, "status": "done"})).await;
    v.check("the job's task is added, done", added["result"]["status"] == "done", cut(&added.to_string(), 300));
    // the check prints one line while the file `flag` is in the worker exec's folder (the fixture repo)
    let check = json!({"target": "worker_exec", "payload": {"type": "run", "command": "/bin/sh", "args": ["-c", "test -f flag && echo below; true"]}});
    let sched = t
        .team()
        .send(JOB, json!({"type": "schedule", "target": LEAD, "interval_seconds": 2, "only_if": check,
            "payload": {"type": "send", "client_id": JOB, "text": TEXT}}))
        .await;
    v.check("the schedule is made", sched["result"]["schedule_id"].is_string(), cut(&sched.to_string(), 300));

    // NOTHING PRINTED: the job ticks, no fire, no request at the model server
    let m = t.model().clone();
    let quiet = ticked(t, 0, 3).await;
    let fires = t.team().send(JOB, json!({"type": "history"})).await;
    v.check(
        "three ticks whose command printed nothing: no fire, no failed check, no request at the model server",
        quiet >= 3 && fires["result"]["count"] == 0 && m.raw_bodies().is_empty(),
        format!("ticks {quiet}, history {}, requests {}", cut(&fires["result"].to_string(), 200), m.raw_bodies().len()),
    );

    // IT PRINTS: one message, and the lead's run
    std::fs::write(t.repo.join("flag"), "")?;
    let ok = cli::wait_served(t, 150.0, None).await;
    v.check("the scripted lead played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    // the check at the resume, and one more: the command prints nothing again
    let after = ticked(t, schedule(t).await["run_count"].as_u64().unwrap_or(0), 2).await;
    cli::settle(t, 0.8, 3.0).await;
    let rows = cli::history_rows(t.team(), LEAD).await;
    let got = rows.iter().filter(|r| r["role"] == "user" && r["head"].as_str().unwrap_or_default().contains("[job coverage]")).count();
    let fires = t.team().send(JOB, json!({"type": "history"})).await;
    v.check(
        "exactly one job message reached the lead, and the scheduler recorded exactly one fire",
        got == 1 && fires["result"]["count"] == 1 && m.served() == m.turn_count(),
        format!("messages {got}, fires {}, ticks {after}, served {}", fires["result"]["count"], m.served()),
    );
    let rec = t.team().send(JOB, json!({"type": "reflect"})).await;
    v.check("the job's scheduler is resumed at the end of the run", rec["result"]["paused"] == false, cut(&rec["result"].to_string(), 300));
    v.check("the work was done: the condition is gone", !t.repo.join("flag").exists(), "");
    let task = t.team().send("tasks", json!({"type": "get", "id": JOB})).await;
    let entry = task["result"].to_string();
    v.check(
        "the task holds the last run: done again, its report kept",
        entry.contains("JOB-RAN") && entry.contains("\"status\":\"done\""),
        cut(&entry, 600),
    );
    Ok(())
}

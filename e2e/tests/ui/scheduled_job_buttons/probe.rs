//! ui/scheduled_job_buttons (team #447): the person sees a scheduled job in the team page and
//! pauses, resumes and deletes it there. The page runs as its own leg, on the shipped lines alone.

use fantastic_e2e::ui::Ui;
use fantastic_team_e2e::page::{self, Browser, PAGE};
use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("scheduled_job_buttons", body);

const JOB: &str = "scheduler_coverage";
/// A job row of the scheduler's view, and the rows of the view.
const ROW: &str = ".ro-view.scheduler .body > .line";

/// The job's schedules as the scheduler's `list` has them.
async fn listed(t: &TeamCtx) -> Vec<Value> {
    let r = t.team().send(JOB, json!({"type": "list"})).await;
    r["result"]["schedules"].as_array().cloned().unwrap_or_default()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let port = fantastic_e2e::host::free_port()?;
    cli::start(t, Start { args: Some(cli::webui_args(port)), ..Start::default() }).await?;
    // the port the team serves (the start picks another when this one was taken, #325)
    let port = t.team().port.unwrap_or(port);
    if !page::wait_http(port, PAGE, 30.0).await {
        return Err(format!("the page is not served\n{}", tail(&t.team().log(), 800)).into());
    }
    // a job that never fires here: once an hour
    let made = team::create(
        t.team(),
        json!({"id": JOB, "parent_id": LEAD, "handler_module": "scheduler.tools", "can": {(LEAD): {"call": ["send"]}}}),
    )
    .await;
    let sched = t
        .team()
        .send(JOB, json!({"type": "schedule", "target": LEAD, "interval_seconds": 3600,
            "payload": {"type": "send", "client_id": JOB, "text": "[job coverage] run"}}))
        .await;
    v.check("the job's scheduler and its schedule are made from the command line", made.is_ok() && sched["result"]["schedule_id"].is_string(), cut(&sched.to_string(), 300));

    let b = Browser::open(&t.run_dir, port, 1400, 900).await?;
    let ui = &Ui::new(&b.page);
    let opened = page::open_agent(ui, JOB).await?;
    v.check("the job's scheduler is in the page's agent list, and a click on it opens it", opened, format!("{:?}", ui.agents_list().rows().await?));
    let (shown, row) = page::text_until(ui, JOB, ROW, 30.0, |t| t.contains("lead · send") && t.contains("every 3600s")).await?;
    v.check("its view lists the job: the page may read the schedules", shown, row.clone());
    v.check("the job's row has Pause and Delete", row.contains("Pause") && row.contains("Delete") && !row.contains("Resume"), row);

    let pressed = page::click(ui, JOB, ".act-pause", "").await?;
    let (marked, row) = page::text_until(ui, JOB, ROW, 20.0, |t| t.contains("PAUSED") && t.contains("Resume")).await?;
    let paused = listed(t).await.iter().any(|s| s["paused"] == true);
    v.check("Pause: the row says PAUSED and offers Resume; the schedule is paused", pressed && marked && paused, row);

    let pressed = page::click(ui, JOB, ".act-resume", "").await?;
    let (cleared, row) = page::text_until(ui, JOB, ROW, 20.0, |t| !t.contains("PAUSED") && t.contains("Pause")).await?;
    let paused = listed(t).await.iter().any(|s| s["paused"] == true);
    v.check("Resume: PAUSED is gone and the schedule runs again", pressed && cleared && !paused, row);

    let pressed = page::click(ui, JOB, ".act-delete", "").await?;
    let (asked, row) = page::text_until(ui, JOB, ROW, 20.0, |t| t.contains("Delete this schedule?")).await?;
    let kept = listed(t).await.len() == 1;
    v.check("Delete asks in the row and removes nothing yet", pressed && asked && kept, row);
    let pressed = page::click(ui, JOB, ".act-yes", "").await?;
    let (gone, rows) = page::text_until(ui, JOB, ".ro-view.scheduler .body", 20.0, |t| t.contains("nothing scheduled")).await?;
    v.check("Yes: the job is gone from the view and from the scheduler", pressed && gone && listed(t).await.is_empty(), rows);

    let errs = b.errors();
    v.check("the page logged no error", errs.is_empty(), errs.join("\n"));
    b.close().await;
    Ok(())
}

//! ui/tasks_view_counts_and_detail (#377, twin of #351's Python UI test): the task registry's view,
//! opened from the agent list, counts the registry's tasks per state, its filters change the rows, a
//! click on a task shows its detail, and a task added outside the page shows without a reload.

use fantastic_e2e::ui::Ui;
use fantastic_team_e2e::page::{self, Browser, PAGE};
use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("tasks_view_counts_and_detail", body);

/// The registry's id in the shipped team.
const TASKS: &str = "tasks";

/// The seeded tasks: (id, state, holder).
fn seeded() -> Vec<(String, &'static str, Value)> {
    let mut v = vec![
        ("t01".to_string(), "waiting", Value::Null),
        ("t02".to_string(), "waiting", json!("lead")),
        ("t03".to_string(), "running", json!("lead")),
        ("t04".to_string(), "running", json!({"subtree": "lead"})),
        ("t05".to_string(), "blocked", json!("github")),
        ("t06".to_string(), "failed", json!("lead")),
        ("t07".to_string(), "paused", Value::Null),
    ];
    for i in 8..13 {
        v.push((format!("t{i:02}"), "done", json!("github")));
    }
    v
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let port = fantastic_e2e::host::free_port()?;
    cli::start(t, Start { args: Some(cli::webui_args(port)), ..Start::default() }).await?;
    // the port the team serves (the start picks another when this one was taken, #325)
    let port = t.team().port.unwrap_or(port);
    if !page::wait_http(port, PAGE, 30.0).await {
        return Err(format!("the page is not served\n{}", tail(&t.team().log(), 800)).into());
    }
    let tasks = seeded();
    let mut added = 0;
    for (id, state, holder) in &tasks {
        let mut p = json!({"type": "add", "id": id, "source": format!("gh:o/r#{}", &id[1..]), "status": state});
        if !holder.is_null() {
            p["holder"] = holder.clone();
        }
        if id == "t03" {
            p["versions"] = json!([{"repo": "o/r", "branch": "fix-3", "commit": "0123456789abcdef"}]);
        }
        let r = t.team().send(TASKS, p).await;
        if r["result"]["id"] == json!(id) {
            added += 1;
        }
    }
    v.check("the twelve tasks are added through the registry's own verb", added == tasks.len(), format!("{added} of {}", tasks.len()));

    let b = Browser::open(&t.run_dir, port, 1440, 900).await?;
    let ui = &Ui::new(&b.page);
    let opened = page::open_agent(ui, TASKS).await?;
    v.check("a click on the task registry in the agent list selects it", opened, "");
    let (ok, sub) = page::text_until(ui, TASKS, "#sub", 30.0, |s| s == "12 tasks · 2 held · 1 blocked").await?;
    v.check("the view's head line counts the registry's tasks: 12 tasks · 2 held · 1 blocked", ok, sub);

    // the counts
    let k = page::text(ui, TASKS, "#k-tasks").await?;
    let ks = page::text(ui, TASKS, "#k-tasks-s").await?;
    v.check("the key figure is the number of tasks, with held, waiting and blocked under it", k == "12" && ks == "2 held · 2 waiting · 1 blocked", format!("{k} / {ks}"));
    let kh = page::text(ui, TASKS, "#k-holders").await?;
    let khs = page::text(ui, TASKS, "#k-holders-s").await?;
    v.check("the holders are counted from the tasks: 2 agents and 1 subtree", kh == "3" && khs == "2 agents · 1 subtree", format!("{kh} / {khs}"));
    let mut legend = page::texts(ui, TASKS, "#status-in .leg > span").await?;
    legend.sort();
    let want = ["1 blocked", "1 failed", "1 paused", "2 running", "2 waiting", "5 done"];
    v.check("the status legend equals the seeded tasks per state, failed and paused included", legend == want, format!("{legend:?}"));

    // the rows: the done group folds behind "2 more done"
    let rows = page::texts(ui, TASKS, "#tbl button.tr > span:first-child").await?;
    let more = page::texts(ui, TASKS, "#tbl button.more").await?;
    v.check("ten rows are drawn, the last two done tasks behind \"2 more done\"", rows.len() == 10 && more == ["2 more done"], format!("{rows:?} {more:?}"));
    page::click(ui, TASKS, "#tbl button.more", "more done").await?;
    let all = ui.until(10.0, || async { Ok(page::texts(ui, TASKS, "#tbl button.tr").await?.len() == 12) }).await?;
    v.check("a click on \"2 more done\" shows all twelve", all, "");
    // the time worked, on the running tasks alone: held since the seed's `add`, some minutes at most
    let timed = page::texts(ui, TASKS, "#tbl button.tr:has(.time) > span:first-child").await?;
    let times = page::texts(ui, TASKS, "#tbl button.tr .time").await?;
    let minutes = times.iter().all(|s| s == "under 1 min" || s.strip_suffix(" min").is_some_and(|n| n.parse::<u32>().is_ok()));
    v.check("each running task, and no other, shows how long it has been worked on", timed == ["t03", "t04"] && times.len() == 2 && minutes, format!("{timed:?} {times:?}"));

    // the filters
    page::set_value(ui, TASKS, "#f-status", "running").await?;
    let running = ui.until(10.0, || async { Ok(page::texts(ui, TASKS, "#tbl button.tr > span:first-child").await? == ["t03", "t04"]) }).await?;
    v.check("the status filter alone keeps the running tasks", running, format!("{:?}", page::texts(ui, TASKS, "#tbl button.tr > span:first-child").await?));
    page::set_value(ui, TASKS, "#f-holder", "s:lead").await?;
    let both = ui.until(10.0, || async { Ok(page::texts(ui, TASKS, "#tbl button.tr > span:first-child").await? == ["t04"]) }).await?;
    v.check("the status and holder filters together keep the running task of subtree lead", both, "");
    page::set_value(ui, TASKS, "#f-status", "").await?;
    page::set_value(ui, TASKS, "#f-holder", "").await?;
    let cleared = ui.until(10.0, || async { Ok(page::texts(ui, TASKS, "#tbl button.tr").await?.len() == 12) }).await?;
    v.check("the cleared filters show every task again", cleared, "");
    // each filter as a person picks it, on the parts the view declares (the semantic driver): the first row says what the table keeps
    page::choose(ui, TASKS, "filter.status", "failed").await?;
    let failed = ui.until(10.0, || async { Ok(first_row(ui).await? == "t06") }).await?;
    v.check("filter.status: failed picked in the status filter keeps the failed task, t06, first", failed, first_row(ui).await?);
    page::choose(ui, TASKS, "filter.status", "").await?;
    page::choose(ui, TASKS, "filter.holder", "s:lead").await?;
    let held = ui.until(10.0, || async { Ok(first_row(ui).await? == "t04") }).await?;
    v.check("filter.holder: subtree lead picked in the holder filter keeps its task, t04, first", held, first_row(ui).await?);
    page::choose(ui, TASKS, "filter.holder", "").await?;
    let any = ui.until(10.0, || async { Ok(first_row(ui).await? == "t05") }).await?;
    v.check("filter.status, filter.holder: both back on any, the blocked task t05 is first again", any, first_row(ui).await?);

    // a task's detail
    page::click(ui, TASKS, "#tbl button.tr", "t03").await?;
    let (ok, id) = page::text_until(ui, TASKS, "#d-id", 15.0, |s| s == "t03").await?;
    let source = page::text(ui, TASKS, "#d-source").await?;
    let holder = page::text(ui, TASKS, "#d-holder").await?;
    let version = page::texts(ui, TASKS, "#d-vt .vt:not(.th) span").await?;
    v.check("a click on t03 shows its detail: tracker, holder and version", ok && source == "gh:o/r#03" && holder == "lead" && version == ["o/r", "fix-3", "0123456789ab"], format!("{id} {source} {holder} {version:?}"));
    page::click(ui, TASKS, "#tbl button.tr", "t04").await?;
    let (ok, _) = page::text_until(ui, TASKS, "#d-holder", 15.0, |s| s == "subtree lead").await?;
    v.check("another task's detail replaces it: t04 held by subtree lead", ok, "");

    // a task added outside the page shows without a reload
    let r = t.team().send(TASKS, json!({"type": "add", "id": "t13", "source": "gh:o/r#13"})).await;
    let (ok, sub) = page::text_until(ui, TASKS, "#sub", 15.0, |s| s.starts_with("13 tasks")).await?;
    v.check("a task added outside the page shows in the counts without a reload", ok, format!("{sub}; {}", r["status"]));

    let errs = b.errors();
    v.check("the page logged no error", errs.is_empty(), errs.join("\n"));
    b.close().await;
    Ok(())
}

/// The id of the first task row the view's table shows (its `task.id` part; `""` when there is none).
async fn first_row(ui: &Ui<'_>) -> Result<String> {
    Ok(ui.cell(TASKS).part("task.id").text().await?.unwrap_or_default())
}

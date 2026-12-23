//! web/lead_shows_files_and_gives_rights: what the person asks the lead for, the lead does itself
//! while everything runs: it sets the folder the open page's file list shows, and it gives an
//! agent it started a right that agent missed. The team's binary on its shipped setup and rights,
//! a real Chrome, a scripted lead. Every wait is a state of the page or an event of the plug.

use fantastic_e2e::ui::Ui;
use fantastic_team_e2e::page::{self, Browser, PAGE};
use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("lead_shows_files_and_gives_rights", body);

/// The script's placeholders filled once the agent is there.
const LATER: [&str; 2] = ["w1", "w1_can"];
const EXEC: &str = "worker_exec";

/// The request bodies of `lane`, oldest first.
fn asked(t: &TeamCtx, lane: &str) -> Vec<String> {
    let m = t.model();
    m.raw_bodies()
        .into_iter()
        .zip(m.request_lanes())
        .filter(|(_, l)| l == lane)
        .map(|(b, _)| b)
        .collect()
}

/// The file list shows `there` and not `gone`, within 15 s.
async fn lists(ui: &Ui<'_>, there: &[&str], gone: &str) -> Result<bool> {
    let files = ui.files();
    Ok(ui
        .until(15.0, || async {
            let rows = files.rows().await?;
            Ok(
                there.iter().all(|w| rows.iter().any(|r| r == w))
                    && !rows.iter().any(|r| r == gone),
            )
        })
        .await?)
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let all = t.run_dir.join("all");
    let project = all.join("project");
    std::fs::create_dir_all(&project)?;
    std::fs::write(project.join("plan.md"), "# The plan\n")?;
    let port = fantastic_e2e::host::free_port()?;
    cli::start(
        t,
        Start {
            args: Some(cli::webui_args(port)),
            registry: true,
            sub: Some("all/team".into()),
            ..Start::default()
        },
    )
    .await?;

    // a folder outside the work folder: refused at the write, with what the person does
    cli::hand_over(t, "Show me the project folder.", 60.0, None, Some(2)).await;
    let told = asked(t, "main").last().cloned().unwrap_or_default();
    v.check(
        "a folder outside the work folder is refused to the lead, with how the person widens the work folder",
        told.contains("is outside") && told.contains("--workdir"),
        tail(&told, 900),
    );

    // the person starts the same team once on the folder that holds both
    let mut args = t.team().args.clone();
    for (flag, dir) in [
        ("--workdir", all.clone()),
        ("--statedir", t.work.join(".fantastic")),
    ] {
        args.extend([flag.to_string(), dir.display().to_string()]);
    }
    t.team_mut().stop().await;
    t.team_mut().start(&args).await?;
    let port = t.team().port.unwrap_or(port);
    if !page::wait_http(port, PAGE, 30.0).await {
        return Err(format!("the page is not served\n{}", tail(&t.team().log(), 800)).into());
    }
    let b = Browser::open(&t.run_dir, port, 1400, 900).await?;
    let out = checks(t, &Ui::new(&b.page), &project, v).await;
    let errs = b.errors();
    v.check("the page logged no error", errs.is_empty(), errs.join("\n"));
    b.close().await;
    t.team_mut().stop().await;
    out
}

async fn checks(t: &TeamCtx, ui: &Ui<'_>, project: &std::path::Path, v: &mut V) -> Result<()> {
    let list = ui.agents_list();
    ui.until(30.0, || async { list.row(LEAD).present().await })
        .await?;
    list.set_files(true).await?;
    let wide = lists(ui, &["project", "team"], "plan.md").await?;
    v.check(
        "started on the wider work folder, the file list shows it: the project beside the team",
        wide,
        format!("{:?}", ui.files().rows().await?),
    );
    cli::hand_over(t, "Show me the project folder.", 60.0, None, Some(4)).await;
    v.check(
        "the lead has it show the project: the open page follows, with no reload",
        lists(ui, &["plan.md"], "team").await?,
        format!("{:?}", ui.files().rows().await?),
    );
    std::fs::write(project.join("late.md"), "x")?;
    v.check(
        "a file made there is listed, with no reload",
        lists(ui, &["plan.md", "late.md"], "team").await?,
        format!("{:?}", ui.files().rows().await?),
    );

    // an agent whose bundle gives it no exec: refused, it tells the lead, which reads its lines
    cli::hand_over(t, "Have an agent run a command.", 90.0, None, Some(10)).await;
    let agents = t.team().agents().await;
    let Some((w, rec)) = agents
        .iter()
        .find(|(_, a)| a["handler_module"] == "issue_writer")
    else {
        return Err(format!("no agent was made: {:?}", agents.keys().collect::<Vec<_>>()).into());
    };
    let refused = asked(t, "w1").get(1).cloned().unwrap_or_default();
    v.check(
        "the agent it started holds no line on the exec: its command is refused, naming that",
        rec["can"].get(EXEC).is_none()
            && (refused.contains("holds no call") || refused.contains("no agent '")),
        tail(&refused, 700),
    );
    let read = asked(t, "main").last().cloned().unwrap_or_default();
    v.check(
        "the lead reads the agent's lines in its reflect",
        read.contains("$parent") && read.contains("prompt_file"),
        tail(&read, 900),
    );

    // the lead writes them back with the new one, and tells the agent
    let mut can = rec["can"].clone();
    can[EXEC] = json!({"call": ["run"]});
    let mut vars = Map::new();
    vars.insert("w1".into(), json!(w));
    vars.insert("w1_can".into(), can.clone());
    t.model().bind(&LATER, vars)?;
    let ok = cli::hand_over(t, "Give it that right.", 90.0, None, None).await;
    let m = t.model();
    v.check(
        "the scripted model played every turn, none past the end",
        ok && m.consumed(),
        format!("served {} of {}", m.served(), m.turn_count()),
    );
    let now = t.team().agents().await;
    v.check(
        "the agent holds every line it had, and the new one",
        now.get(w).is_some_and(|a| a["can"] == can),
        now.get(w).map(|a| a["can"].to_string()).unwrap_or_default(),
    );
    let ran = asked(t, "w1").last().cloned().unwrap_or_default();
    v.check(
        "told so, its next command runs, with no restart",
        ran.contains("RIGHT-OK\\\\n") || ran.contains("\\\"exit_code\\\":0"),
        tail(&ran, 700),
    );
    cli::reports_reached(t, v, &["done T1: the command ran"], "main");
    Ok(())
}

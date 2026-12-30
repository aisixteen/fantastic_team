//! ui/seeded_page_opens_agents (#377, twin of #351's Python UI test): what a person sees on the
//! product's own seed, with no record written by a test. The agent list holds the seeded agents and a
//! click on each opens that agent's own view.

use fantastic_e2e::ui::Ui;
use fantastic_team_e2e::page::{self, Browser, PAGE};
use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;

fantastic_team_e2e::probe!("seeded_page_opens_agents", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let folder = t.run_dir.join("team");
    std::fs::create_dir_all(&folder)?;
    t.work = folder.clone();
    let keys = t.fake_keys()?;
    let mut team = Team::new(&t.binary, &folder, &[("E2E_MODEL_KEY".into(), keys.model_key.clone()), ("SHELL".into(), "/bin/sh".into())]);
    let port = fantastic_e2e::host::free_port()?;
    // the first run seeds the folder and serves the page on that same start
    team.start(&cli::webui_args(port)).await?;
    // the port the team serves (the start picks another when this one was taken, #325)
    let port = team.port.unwrap_or(port);
    t.team = Some(team);
    let served = page::wait_http(port, PAGE, 30.0).await;
    v.check("the first start seeds the folder and serves the page on --port", served, tail(&t.team().log(), 600));
    if !served {
        return Ok(());
    }
    let b = Browser::open(&t.run_dir, port, 1440, 900).await?;
    let ui = &Ui::new(&b.page);

    let seeded = [LEAD, "tasks", "github", "bundles"];
    ui.agents_list().set_full(true).await?;
    let listed = ui
        .until(30.0, || async {
            for id in seeded {
                if !ui.agents_list().row(id).present().await? {
                    return Ok(false);
                }
            }
            Ok(true)
        })
        .await?;
    v.check("the agent list holds the seeded lead, task registry, connector and bundles registry", listed, format!("{:?}", ui.agents_list().rows().await?));

    // the lead: its chat, with a composer, titled with its name
    let opened = page::open_agent(ui, LEAD).await?;
    let chat = ui.chat_of(LEAD);
    let drawn = opened && chat.wait_drawn(30.0).await?;
    v.check("a click on the lead opens its chat view", drawn, "");
    let rows = chat.rows_until(15.0, |r| r["name"].as_str().is_some_and(|n| !n.is_empty())).await?;
    v.check("the chat is titled with the lead's name", rows["name"].as_str().is_some_and(|n| !n.is_empty()), rows["name"].to_string());

    // the task registry: no task yet
    let opened = page::open_agent(ui, "tasks").await?;
    let (k, kt) = page::text_until(ui, "tasks", "#k-tasks", 30.0, |s| s == "0").await?;
    let (n, nt) = page::text_until(ui, "tasks", "#note", 15.0, |s| s == "no tasks yet").await?;
    v.check("a click on the task registry opens its view: no task yet", opened && k && n, format!("{kt} / {nt}"));

    // the connector: its auth mode (the seed holds no credential)
    let opened = page::open_agent(ui, "github").await?;
    let (ok, auth) = page::text_until(ui, "github", "section[aria-label=\"Identity\"] .sh .pill", 30.0, |s| s == "auth: local").await?;
    v.check("a click on the connector opens its view with its auth mode (local)", opened && ok, auth);

    // the bundles registry: the shipped bundles
    let opened = page::open_agent(ui, "bundles").await?;
    let want = ["lead", "project_lead", "worker"];
    let kinds = ui
        .until(30.0, || async {
            let k = page::texts(ui, "bundles", "button[aria-label^=\"kind \"] b").await?;
            Ok(want.iter().all(|w| k.iter().any(|x| x == w)))
        })
        .await?;
    v.check("a click on the bundles registry opens its view listing the shipped bundles", opened && kinds, format!("{:?}", page::texts(ui, "bundles", "button[aria-label^=\"kind \"] b").await?));

    // the two shipped exec agents: stopped until the person presses start, then a shell that takes
    // what they type
    for exec in [EXEC, "exec"] {
        let opened = page::open_agent(ui, exec).await?;
        let term = &ui.terminal(exec);
        let start = &term.part("terminal-start");
        let stopped = opened && ui.until(30.0, || async { start.shown().await }).await?;
        v.check(format!("{exec} opens stopped, with its start button"), stopped, "");
        if !stopped {
            continue;
        }
        start.click().await?;
        let prompt = ui.until(30.0, || async { Ok(!start.shown().await? && term.text(None).await?.is_some_and(|x| !x.trim().is_empty())) }).await?;
        v.check(format!("{exec}: start opens its shell"), prompt, term.text(None).await?.unwrap_or_default().trim());
        if !prompt {
            continue;
        }
        term.type_line("echo SHELL-$((60+6))").await?;
        let ran = ui.until(30.0, || async { Ok(term.text(None).await?.is_some_and(|x| x.contains("SHELL-66"))) }).await?;
        v.check(format!("{exec}: what the person types runs, and its answer shows"), ran, term.text(None).await?.unwrap_or_default().trim());
    }

    let errs = b.errors();
    v.check("the page logged no error", errs.is_empty(), errs.join("\n"));
    b.close().await;
    t.team_mut().stop().await;
    Ok(())
}

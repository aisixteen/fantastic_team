//! web/lead_create_shows_in_chat (fantastic_team#462): a click test in the team page, the way base's
//! click e2e does it (base `fantastic-e2e`'s UI layer, nothing added to base). The person opens the
//! lead from the agent list and writes to it in its chat; the scripted lead creates a worker through
//! `bundles` (turn 1) and ends its pass once the create's end is in (turn 2). The chat shows the create
//! call, its `running` ack and the later `[bundles create done]` message; the new worker is a row in
//! the agent list. Every wait is a state of the page (a DOM fact) or a plug event, never a beat.

use fantastic_e2e::ui::Ui;
use fantastic_team_e2e::page::{self, Browser, PAGE};
use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("lead_create_shows_in_chat", body);

/// What the person writes to the lead.
const TASK: &str = "Start one worker through bundles; give it no task yet.";

/// The end message the registry sends the asker once the created agent runs.
const END: &str = "[bundles create done]";

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let port = fantastic_e2e::host::free_port()?;
    cli::start(t, Start { args: Some(cli::webui_args(port)), registry: true, ..Start::default() }).await?;
    // the port the team serves (the start picks another when this one was taken, #325)
    let port = t.team().port.unwrap_or(port);
    let served = page::wait_http(port, PAGE, 30.0).await;
    v.check("the team serves the base canvas page on --port", served, tail(&t.team().log(), 600));
    if !served {
        return Ok(());
    }
    let before = cli::tree(t.team()).await;
    let b = Browser::open(&t.run_dir, port, 1400, 900).await?;
    let ui = &Ui::new(&b.page);

    // the person opens the lead from the agent list: its chat draws on the right
    let opened = page::open_agent(ui, LEAD).await?;
    v.check("a click on the lead in the agent list selects it", opened, "");
    let chat = ui.chat_of(LEAD);
    let drawn = chat.wait_drawn(30.0).await?;
    v.check("the lead's chat draws on the right", drawn, "");
    if !drawn {
        b.close().await;
        return Ok(());
    }
    chat.say(TASK).await?;
    let played = cli::wait_served(t, 120.0, None).await;
    let m = t.model().clone();
    v.check("the scripted lead played its create and its done, none past the end", played && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));

    // the chat's tool row: the `bundles` `create` call
    // a run of tool calls is titled by its verbs (`create, done`); its calls, opened, show the target
    let is_create = |g: &Value| g["verbs"].as_str().is_some_and(|s| s.split(", ").any(|v| v == "create"));
    let rows = chat.rows_until(30.0, |r| r["tools"].as_array().is_some_and(|a| a.iter().any(is_create))).await?;
    let tool = rows["tools"].as_array().is_some_and(|a| a.iter().any(is_create));
    chat.open_tools().await?;
    let opened = ui.cell(LEAD).text().await?.unwrap_or_default();
    v.check("the chat's tool row shows the bundles create call", tool && opened.contains("bundles"), rows["tools"].to_string());

    // the created worker: its id is the one the create's end named
    let created = scenarios::creates_of(t);
    v.check("exactly one agent was made, by bundles create", created.len() == 1, format!("{created:?}"));
    let id = created.first().cloned().unwrap_or_default();
    let seen = ui
        .until(30.0, || async { Ok(chat.sequence().await?.iter().any(|(_, x)| x.contains(END))) })
        .await?;
    let bubbles = chat.sequence().await?;
    let shown: Vec<String> = bubbles.iter().map(|(r, x)| format!("{r}: {}", cut(x, 300))).collect();
    let compact = |x: &str| x.split_whitespace().collect::<String>();
    // the ack is the create call's reply, drawn in its opened tool row
    let all = compact(&ui.cell(LEAD).text().await?.unwrap_or_default());
    let ack = all.contains(&format!("\"id\":\"{id}\"")) && all.contains("\"bundle\":\"worker\"") && all.contains("\"status\":\"running\"");
    v.check("the create's reply row shows its ack {id, bundle: worker, status: running}", !id.is_empty() && ack, cut(&all, 1500));
    let end = bubbles.iter().any(|(_, x)| x.contains(END) && x.contains(&id) && ["\"bundle\"", "\"provider\"", "\"model\""].iter().all(|k| x.contains(k)));
    v.check("a later row from bundles shows `[bundles create done] {id, bundle, provider, model}`", seen && end, shown.join("\n"));

    // the new worker is a row in the agent list
    let row = !id.is_empty() && ui.until(30.0, || async { ui.agents_list().row(&id).present().await }).await?;
    v.check("the new worker is a row in the agent list", row, id.clone());

    // a worker created with no task asks the model nothing: every request is the lead's lane
    let lanes = m.request_lanes();
    v.check("the worker, created with no task, made no model request", lanes.iter().all(|l| l == "main"), format!("{lanes:?}"));
    let after = cli::tree(t.team()).await;
    v.check("the tree after holds what was there before, plus the worker", after.contains_key(&id) && before.keys().all(|k| after.contains_key(k)), format!("{:?}", after.keys().collect::<Vec<_>>()));

    let errs = b.errors();
    v.check("the page logged no error", errs.is_empty(), errs.join("\n"));
    b.close().await;
    Ok(())
}

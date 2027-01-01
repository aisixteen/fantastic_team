//! web/lead_rewind_keeps_the_team (fantastic#1355): a click test in the team page. The lead has made a
//! worker through `bundles`; the person presses "back to here" on the chat's first message, which the lead's setup
//! wrote at the first start, and confirms. The page's leg holds `stop` and `context_fold` on the lead: the conversation goes back in
//! place, so the chat shows what it showed before the person wrote and one line for the rows set aside, and the lead keeps its
//! id, its worker and its tools. Every wait is a state of the page (a DOM fact) or a plug event.

use fantastic_e2e::ui::Ui;
use fantastic_team_e2e::page::{self, Browser, PAGE};
use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("lead_rewind_keeps_the_team", body);

/// What the person writes to the lead.
const TASK: &str = "Start one worker through bundles; give it no task yet.";

/// The end message the registry sends the asker once the created agent runs.
const END: &str = "[bundles create done]";

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let port = fantastic_e2e::host::free_port()?;
    cli::start(t, Start { args: Some(cli::webui_args(port)), ..Start::default() }).await?;
    // the port the team serves (the start picks another when this one was taken, #325)
    let port = t.team().port.unwrap_or(port);
    let served = page::wait_http(port, PAGE, 30.0).await;
    v.check("the team serves the base canvas page on --port", served, tail(&t.team().log(), 600));
    if !served {
        return Ok(());
    }
    let b = Browser::open(&t.run_dir, port, 1400, 900).await?;
    let ui = &Ui::new(&b.page);
    let opened = page::open_agent(ui, LEAD).await?;
    let chat = ui.chat_of(LEAD);
    let drawn = opened && chat.wait_drawn(30.0).await?;
    v.check("the lead's chat draws", drawn, "");
    if !drawn {
        b.close().await;
        return Ok(());
    }

    let first = chat.sequence().await?;
    v.check("the chat holds what its setup said", !first.is_empty(), format!("{first:?}"));

    // the lead makes its worker; the create's end is in the chat
    chat.say(TASK).await?;
    let played = cli::wait_served(t, 120.0, None).await;
    let m = t.model().clone();
    v.check("the scripted lead played its create and its done", played && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let created = scenarios::creates_of(t);
    let id = created.first().cloned().unwrap_or_default();
    let ended = ui.until(30.0, || async { Ok(chat.sequence().await?.iter().any(|(_, x)| x.contains(END))) }).await?;
    v.check("one worker was made and its end message is in the chat", created.len() == 1 && ended, format!("{created:?}"));
    let before = cli::tree(t.team()).await;

    // back to the first message: asked first, then confirmed
    chat.part("rewind")?.click().await?;
    let asked = ui.until(10.0, || async { chat.part("rewind-ask")?.shown().await }).await?;
    v.check("\"back to here\" on the message asks before it goes back", asked, "");
    if !asked {
        b.close().await;
        return Ok(());
    }
    chat.part("rewind-yes")?.click().await?;
    let line = chat.part("aside-line")?;
    let short = ui
        .until(30.0, || async { Ok(chat.sequence().await? == first && line.text().await?.is_some_and(|l| l.ends_with(" set aside · show"))) })
        .await?;
    let shown: Vec<String> = chat.sequence().await?.iter().map(|(r, x)| format!("{r}: {}", cut(x, 200))).collect();
    v.check("the chat shows what it showed before the person wrote and one line for the rows set aside", short, format!("{}\n{:?}", shown.join("\n"), line.text().await?));

    // a press on the line shows what was set aside: the create's end among it
    line.click().await?;
    let aside = chat.part("aside-rows")?;
    let read = ui.until(15.0, || async { Ok(aside.shown().await? && aside.text().await?.is_some_and(|x| x.contains(END))) }).await?;
    v.check("a press on the line shows the rows set aside", read, cut(&aside.text().await?.unwrap_or_default(), 600));

    // the same lead, with its worker under it: the list and the tree hold what they held
    let row = !id.is_empty() && ui.agents_list().row(&id).present().await? && ui.agents_list().row(LEAD).present().await?;
    v.check("the lead and its worker are still rows in the agent list", row, id.clone());
    let after = cli::tree(t.team()).await;
    v.check("the tree holds exactly the agents it held, each where it was", before == after, format!("{:?}", after.keys().collect::<Vec<_>>()));
    // nothing asked the model: the fold's text was given
    v.check("the rewind made no model request", m.served() == m.turn_count(), format!("served {} of {}", m.served(), m.turn_count()));

    let errs = b.errors();
    v.check("the page logged no error", errs.is_empty(), errs.join("\n"));
    b.close().await;
    Ok(())
}

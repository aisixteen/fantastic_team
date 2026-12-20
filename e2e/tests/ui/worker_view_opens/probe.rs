//! ui/worker_view_opens (#377, twin of the Python worker-view test): a worker the lead made opens in
//! its own chat from the agent list (base's chat renderer), and what the person writes there reaches
//! that worker only.

use fantastic_e2e::ui::Ui;
use fantastic_team_e2e::page::{self, Browser, PAGE};
use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("worker_view_opens", body);

const ASK: &str = "[lane:w1] Say hello.";
const ANSWER: &str = "hello from w1";

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let port = fantastic_e2e::host::free_port()?;
    cli::start(t, Start { args: Some(cli::webui_args(port)), registry: true, ..Start::default() }).await?;
    // the port the team serves (the start picks another when this one was taken, #325)
    let port = t.team().port.unwrap_or(port);
    if !page::wait_http(port, PAGE, 30.0).await {
        return Err(format!("the page is not served\n{}", tail(&t.team().log(), 800)).into());
    }
    let tree = cli::tree(t.team()).await;
    let made = ["w1", "w2"].iter().all(|w| tree.get(*w).is_some_and(|(_, p)| p == LEAD));
    v.check("the lead made w1 and w2 under itself", made, format!("{:?}", tree.keys().collect::<Vec<_>>()));
    let before = t.model().request_lanes().len();

    let b = Browser::open(&t.run_dir, port, 1400, 900).await?;
    let ui = &Ui::new(&b.page);
    let opened = page::open_agent(ui, "w1").await?;
    let chat = ui.chat_of("w1");
    let drawn = opened && chat.wait_drawn(30.0).await?;
    v.check("a click on w1 in the agent list opens its chat", drawn, "");
    if !drawn {
        b.close().await;
        return Ok(());
    }
    let rows = chat.rows_until(15.0, |r| r["name"].as_str().is_some_and(|n| n.contains("w1"))).await?;
    v.check("the chat is titled with the worker's name", rows["name"].as_str().is_some_and(|n| n.contains("w1")), rows["name"].to_string());

    chat.say(ASK).await?;
    let m = t.model().clone();
    let played = cli::wait_served(t, 60.0, None).await;
    v.check("the worker's turn is played, none past the end", played && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let lanes: Vec<String> = m.request_lanes().into_iter().skip(before).collect();
    v.check("what the person wrote reached w1 only (one request, on w1's lane)", lanes == ["w1"], format!("{lanes:?}"));
    let shown = ui
        .until(30.0, || async { Ok(chat.sequence().await?.iter().any(|(r, x)| r == "assistant" && x.contains(ANSWER))) })
        .await?;
    v.check("w1's answer shows in w1's chat", shown, format!("{:?}", chat.sequence().await?));

    // the other worker's chat does not show it
    let opened = page::open_agent(ui, "w2").await?;
    let other = ui.chat_of("w2");
    let drawn2 = opened && other.wait_drawn(30.0).await?;
    let seq = other.sequence().await?;
    v.check("w2's chat opens and does not show w1's exchange", drawn2 && !seq.iter().any(|(_, x)| x.contains(ANSWER) || x.contains("Say hello")), format!("{seq:?}"));

    let errs = b.errors();
    v.check("the page logged no error", errs.is_empty(), errs.join("\n"));
    b.close().await;
    Ok(())
}

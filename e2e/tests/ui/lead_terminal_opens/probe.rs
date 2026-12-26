//! ui/lead_terminal_opens (team #540): the person sees the terminal a lead made in the team page and
//! types into it. The page runs as its own leg, on the shipped lines alone.

use fantastic_e2e::ui::Ui;
use fantastic_team_e2e::page::{self, Browser, PAGE};
use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("lead_terminal_opens", body);

/// The script turns that make the terminal and type the lead's command.
const MADE: usize = 4;

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let port = fantastic_e2e::host::free_port()?;
    let env = vec![("SHELL".to_string(), "/bin/sh".to_string())];
    cli::start(t, Start { args: Some(cli::webui_args(port)), registry: true, env, ..Start::default() }).await?;
    // the port the team serves (the start picks another when this one was taken, #325)
    let port = t.team().port.unwrap_or(port);
    if !page::wait_http(port, PAGE, 30.0).await {
        return Err(format!("the page is not served\n{}", tail(&t.team().log(), 800)).into());
    }
    let b = Browser::open(&t.run_dir, port, 1400, 900).await?;
    let ui = &Ui::new(&b.page);

    // the page is open while the lead makes it: the list follows the kernel
    let played = cli::hand_over(t, "Open a terminal and run your command there.", 120.0, None, Some(MADE)).await;
    let made: Vec<(String, (String, String))> = cli::tree(t.team()).await.into_iter().filter(|(_, (b, p))| b == "exec_bridge.tools" && p == LEAD).filter(|(id, _)| id != EXEC).collect();
    v.check("the lead made one terminal under itself", played && made.len() == 1, format!("{made:?}"));
    let Some((id, _)) = made.first().cloned() else {
        b.close().await;
        return Ok(());
    };
    let opened = page::open_agent(ui, &id).await?;
    v.check("the terminal is in the page's agent list, and a click on it opens it", opened, format!("{:?}", ui.agents_list().rows().await?));
    // the list draws a child's row further in than its parent's
    const INDENT: &str = "(e) => parseFloat(e.style.paddingLeft) || 0";
    let lead_at = ui.agents_list().row(LEAD).eval(INDENT).await?.as_f64().unwrap_or(-1.0);
    let its = ui.agents_list().row(&id).eval(INDENT).await?.as_f64().unwrap_or(-1.0);
    v.check("its row sits under the lead's", lead_at >= 0.0 && its > lead_at, format!("indent: lead {lead_at} · terminal {its}"));

    let term = ui.terminal(&id);
    let shows = |want: &'static str| {
        let term = ui.terminal(&id);
        async move { ui.until(30.0, || async { Ok(term.text(None).await?.is_some_and(|x| x.contains(want))) }).await }
    };
    let command = shows("echo LEAD-$((40+2))").await?;
    let output = shows("LEAD-42").await?;
    v.check("it shows the lead's command and its output", command && output, cut(&term.text(None).await?.unwrap_or_default(), 600));

    // the person types: the echo and what the shell answers show in the same terminal
    term.type_line("echo PERSON-$((50+5))").await?;
    let answered = shows("PERSON-55").await?;
    v.check("what the person types there runs in the lead's shell", answered, cut(&term.text(None).await?.unwrap_or_default(), 600));

    // one shell, two hands: the lead reads what the person did
    let played = cli::hand_over(t, "What does the terminal show now?", 60.0, None, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", played && m.consumed() && m.overrun() == 0, format!("served {} of {}", m.served(), m.turn_count()));
    let read = m.raw_bodies().last().map(|b| b.contains("PERSON-55")).unwrap_or_default();
    v.check("the lead reads the person's command and its output from the same shell", read, "");

    let errs = b.errors();
    v.check("the page logged no error", errs.is_empty(), errs.join("\n"));
    b.close().await;
    Ok(())
}

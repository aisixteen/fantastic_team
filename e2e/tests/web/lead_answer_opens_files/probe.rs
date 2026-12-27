//! web/lead_answer_opens_files (fantastic #1374): the files the lead's answer names open from its chat
//! on the team page: the team's binary on its shipped setup and rights, a real Chrome, real files. The
//! lead's chat is no cell of the canvas: the page shows it as a guest, and the file beside it. The
//! scripted lead says the paths and ends its work. Every wait is a state of the page or a plug event.

use fantastic_e2e::capture::png;
use fantastic_e2e::ui::{js, Ui};
use fantastic_team_e2e::page::{self, Browser, PAGE};
use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("lead_answer_opens_files", body);

/// What the person writes to the lead.
const TASK: &str = "What did you make?";
/// A 1x1 PNG.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

/// What the page shows: the Open buttons, the card, the lead's chat, and the opened file's preview.
const STATE: &str = r#"(() => {
  const q = (s) => opt(() => all([s])) ?? [];
  const vis = (e) => seen(e) === '';
  const dlg = q('[data-part="dialog"]').filter(vis)[0] ?? null;
  const back = q('[data-part="preview.back"]').filter(vis);
  const root = back.length ? back[0].getRootNode() : null;
  const img = root ? root.querySelector('.pv-img img') : null;
  return {
    opens: q('[data-part="file-open"]').map((b) => [b.textContent, b.dataset.path]),
    card: q('[data-part="files-file"]').map((b) => b.dataset.path),
    drawn: q('[data-part="files-thumb"]').filter((i) => i.complete && i.naturalWidth > 0).length,
    chat: dlg ? box(dlg) : null,
    file: root ? {pos: root.querySelector('[data-part="preview.pos"]')?.textContent ?? '', name: root.querySelector('.pv-name')?.textContent ?? '', img: !!img && img.naturalWidth > 0, box: box(back[0].closest('.preview-view') ?? back[0])} : null,
  };
})()"#;

/// [`STATE`] once `ok` holds of it within 30 s, else as it is then.
async fn shows(ui: &Ui<'_>, ok: impl Fn(&Value) -> bool) -> Result<Value> {
    let read = || async { js::answer("the page's files", ui.page().js(&js::wrap(STATE)).await?) };
    ui.until(30.0, || async { Ok(ok(&read().await?)) }).await?;
    read().await
}

/// A click on the first drawn element of part `part`, where a click lands on it.
async fn click(ui: &Ui<'_>, part: &str) -> Result<()> {
    let body = format!("(() => {{ const e = all(['[data-part=\"{part}\"]']).filter((x) => seen(x) === '')[0]; if (!e) throw new Error('no drawn {part}'); hit(e); e.click(); return true; }})()");
    js::answer(&format!("click {part}"), ui.page().js(&js::wrap(&body)).await?).map(|_| ())
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let port = fantastic_e2e::host::free_port()?;
    cli::start(t, Start { args: Some(cli::webui_args(port)), ..Start::default() }).await?;
    // the files the lead will name, in the team's work folder
    for d in ["plots", "docs"] {
        std::fs::create_dir_all(t.work.join(d))?;
    }
    std::fs::write(t.work.join("plots/loss.png"), png::base64(PNG)?)?;
    std::fs::write(t.work.join("docs/plan.md"), "# The plan\n\nstep **one**\n")?;
    // the port the team serves (the start picks another when this one was taken, #325)
    let port = t.team().port.unwrap_or(port);
    if !page::wait_http(port, PAGE, 30.0).await {
        return Err(format!("the page is not served\n{}", tail(&t.team().log(), 800)).into());
    }
    let b = Browser::open(&t.run_dir, port, 1400, 900).await?;
    let ui = &Ui::new(&b.page);
    let chat = ui.chat_of(LEAD);
    if !(page::open_agent(ui, LEAD).await? && chat.wait_drawn(30.0).await?) {
        b.close().await;
        return Err("the lead's chat never drew".into());
    }
    chat.say(TASK).await?;
    let played = cli::wait_served(t, 120.0, None).await;
    let m = t.model().clone();
    v.check("the scripted lead said the paths and ended its work, none past the end", played && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));

    // the finished answer: a button at each path, the card with the picture
    let got = shows(ui, |s| s["opens"].as_array().is_some_and(|o| o.len() == 2) && s["drawn"] == json!(1)).await?;
    let paths = json!(["plots/loss.png", "docs/plan.md"]);
    v.check(
        "the answer has an Open button at each path and a card of the two files, the picture small",
        got["opens"] == json!([["Open", "plots/loss.png"], ["Open", "docs/plan.md"]]) && got["card"] == paths && got["drawn"] == json!(1),
        got.to_string(),
    );
    let alone = got["chat"]["w"].as_f64().unwrap_or(0.0);

    // the picture beside the lead's chat
    click(ui, "file-open").await?;
    let open = shows(ui, |s| s["file"]["img"] == json!(true)).await?;
    let (cw, cx, fx) = (open["chat"]["w"].as_f64().unwrap_or(0.0), open["chat"]["x"].as_f64().unwrap_or(0.0), open["file"]["box"]["x"].as_f64().unwrap_or(-1.0));
    v.check(
        "a click on Open shows the picture beside the lead's chat, the first of the two",
        open["file"]["img"] == json!(true) && open["file"]["pos"] == json!("1 of 2") && alone > 0.0 && cw < alone * 0.6 && fx >= cx + cw - 2.0,
        open.to_string(),
    );

    // Back
    click(ui, "preview.back").await?;
    let back = shows(ui, |s| s["file"].is_null()).await?;
    v.check(
        "Back in the preview shows the lead's chat alone again",
        back["file"].is_null() && (back["chat"]["w"].as_f64().unwrap_or(0.0) - alone).abs() <= 2.0 && ui.state().await?.frames == [LEAD.to_string()],
        back.to_string(),
    );

    let errs = b.errors();
    v.check("the page logged no error", errs.is_empty(), errs.join("\n"));
    b.close().await;
    Ok(())
}

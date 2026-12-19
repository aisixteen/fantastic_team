//! ui/tool_views_real_data (#377, twin of #351's Python UI test): the tool agents' views, opened from
//! the agent list, show their own agent's real data, and their controls act on that agent.

use fantastic_e2e::ui::Ui;
use fantastic_team_e2e::page::{self, Browser, PAGE};
use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("tool_views_real_data", body);

const CAD: &str = "cadencer";
const GH: &str = "github";
const REG: &str = "bundles";

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let port = fantastic_e2e::host::free_port()?;
    cli::start(t, Start { args: Some(cli::webui_args(port)), ..Start::default() }).await?;
    // the port the team serves (the start picks another when this one was taken, #325)
    let port = t.team().port.unwrap_or(port);
    if !page::wait_http(port, PAGE, 30.0).await {
        return Err(format!("the page is not served\n{}", tail(&t.team().log(), 800)).into());
    }
    // a lead makes its cadencer under itself: the CLI leg makes it there, with its settings
    let made = team::create(
        t.team(),
        json!({"id": CAD, "parent_id": LEAD, "handler_module": "team_cadencer.tools",
               "enabled": true, "cadence": 60, "stall_after": 300, "quiet": false, "off": ["m_ads"]}),
    )
    .await;
    v.check("the cadencer is made under the lead, with its settings", made.is_ok(), format!("{made:?}"));
    let set = team::update(t.team(), GH, json!({"repos": ["o/widgets"], "api_url": "http://127.0.0.1:9/"}).as_object().cloned().unwrap_or_default()).await;
    v.check("the connector's allowlist and api url are set", set.is_ok(), format!("{set:?}"));

    let b = Browser::open(&t.run_dir, port, 1440, 900).await?;
    let ui = &Ui::new(&b.page);

    // ---- the cadencer ----
    let opened = page::open_agent(ui, CAD).await?;
    let (on, state) = page::text_until(ui, CAD, "#state", 30.0, |s| s == "on").await?;
    v.check("a click on the cadencer opens its view: its switch reads on, as its record says", opened && on, state);
    let cadence = page::value(ui, CAD, "input[aria-label=\"cadence\"]").await?;
    let stall = page::value(ui, CAD, "input[aria-label=\"stall after\"]").await?;
    v.check("it shows the record's cadence (60 s) and stall threshold (300 s)", cadence.as_deref() == Some("60") && stall.as_deref() == Some("300"), format!("{cadence:?} {stall:?}"));
    let switches = page::texts(ui, CAD, "button[role=switch]").await?;
    let quiet_off = quiet_checked(ui).await? == Some("false".into());
    v.check("its two switches are drawn, quiet off as the record says", switches.len() == 2 && quiet_off, format!("{switches:?}"));
    let off = page::texts(ui, CAD, "button[aria-label^=\"switch digests on for \"]").await?;
    v.check("it lists the lead whose digests the record switches off (m_ads)", off == ["m_ads ×"], format!("{off:?}"));
    let stalled = page::texts(ui, CAD, ".leg > span").await?;
    v.check("its load legend names the stalled count, from the cadencer's own status", stalled.iter().any(|s| s.ends_with("stalled")), format!("{stalled:?}"));

    page::click(ui, CAD, "button[role=switch]", "Quiet").await?;
    let q = ui.until(15.0, || async { Ok(quiet_checked(ui).await? == Some("true".into())) }).await?;
    v.check("a click on Quiet sets it on the cadencer: the redrawn switch reads on", q, "");
    page::click(ui, CAD, "button[aria-label^=\"switch digests on for \"]", "m_ads").await?;
    let gone = ui.until(15.0, || async { Ok(page::texts(ui, CAD, "button[aria-label^=\"switch digests on for \"]").await?.is_empty()) }).await?;
    v.check("a click on 'm_ads ×' switches m_ads's digests back on in the cadencer", gone, "");
    // the field is marked first: the cadencer's answer redraws the view, a new field holding 45
    const FIELD: &str = "input[aria-label=\"cadence\"]";
    page::mark(ui, CAD, FIELD).await?;
    page::set_value(ui, CAD, FIELD, "45").await?;
    let typed = ui
        .until(15.0, || async { Ok(page::attr(ui, CAD, FIELD, "data-e2e-old").await?.is_none() && page::value(ui, CAD, FIELD).await?.as_deref() == Some("45")) })
        .await?;
    v.check("a typed cadence sets it on the cadencer: the redrawn field reads 45", typed, "");

    // ---- the GitHub connector ----
    let opened = page::open_agent(ui, GH).await?;
    let (ok, auth) = page::text_until(ui, GH, "#auth", 30.0, |s| s == "auth: local").await?;
    v.check("a click on the connector opens its view with its auth mode (local, no credential)", opened && ok, auth);
    let kv = page::texts(ui, GH, "dl.kv dd").await?;
    v.check("it shows the record's allowlist and api url", kv.iter().any(|s| s == "o/widgets") && kv.iter().any(|s| s == "http://127.0.0.1:9"), format!("{kv:?}"));
    page::set_value(ui, GH, "input[aria-label=\"repo\"]", "o/widgets").await?;
    page::set_value(ui, GH, "input[aria-label=\"pull request number\"]", "7").await?;
    page::click(ui, GH, "button.btn", "Look up").await?;
    let answered = ui.until(15.0, || async { Ok(!page::texts(ui, GH, ".two .col:last-child dl.kv, .two .col:last-child .err").await?.is_empty()) }).await?;
    v.check("a pull request looked up in the view gets the connector's answer", answered, format!("{:?}", page::texts(ui, GH, ".two .col:last-child").await?));
    let newest = ui
        .until(15.0, || async {
            let rows = page::texts(ui, GH, ".tbl .tr:not(.th) span:first-child").await?;
            Ok(rows.first().map(String::as_str) == Some("pr_status"))
        })
        .await?;
    v.check("the lookup shows as the newest of the connector's recent calls, without a reload", newest, format!("{:?}", page::texts(ui, GH, ".tbl .tr:not(.th)").await?));

    // ---- the bundles registry ----
    let opened = page::open_agent(ui, REG).await?;
    let want = ["lead", "project_lead", "worker"];
    let kinds = ui
        .until(30.0, || async {
            let k = page::texts(ui, REG, "button[aria-label^=\"kind \"] b").await?;
            Ok(want.iter().all(|w| k.iter().any(|x| x == w)))
        })
        .await?;
    v.check("a click on the bundles registry opens its view: the kinds it lists", opened && kinds, format!("{:?}", page::texts(ui, REG, "button[aria-label^=\"kind \"] b").await?));
    page::click(ui, REG, "button[aria-label=\"kind worker\"]", "").await?;
    let picked = ui
        .until(15.0, || async {
            let heads = page::texts(ui, REG, ".two .col:last-child h2").await?;
            let pre = page::text(ui, REG, ".two .col:last-child pre").await?;
            Ok(heads.first().map(String::as_str) == Some("worker") && !pre.is_empty())
        })
        .await?;
    v.check("a picked kind shows its purpose and directive", picked, format!("{:?}", page::texts(ui, REG, ".two .col:last-child h2").await?));

    let errs = b.errors();
    v.check("the page logged no error", errs.is_empty(), errs.join("\n"));
    b.close().await;
    Ok(())
}

/// The Quiet switch's `aria-checked`.
async fn quiet_checked(ui: &Ui<'_>) -> Result<Option<String>> {
    let v = ui
        .cell(CAD)
        .body()
        .eval("(b) => { const all = (n, out) => { const r = n.shadowRoot || n; r.querySelectorAll('button[role=switch]').forEach((e) => out.push(e)); r.querySelectorAll('*').forEach((e) => { if (e.shadowRoot) all(e, out); }); return out; }; const e = all(b, []).find((x) => (x.textContent || '').includes('Quiet')); return e ? e.getAttribute('aria-checked') : null; }")
        .await?;
    Ok(v.as_str().map(str::to_string))
}

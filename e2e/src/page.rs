//! THE TEAM PAGE IN A REAL CHROME, for the team's browser tests (`web`, `ui`): base's own canvas page
//! served by the team binary (`webui --port`), opened on the main canvas, and a few reads of what a
//! team view drew inside its frame. Base's UI layer (`fantastic_e2e::ui`) drives the page; this only
//! starts Chrome on it and reads the team views' own markup (their ids), which base's layer does not
//! name.

use crate::Result;
use fantastic_e2e::cdp::chrome::{chrome_path, launch_argv, Chrome};
use fantastic_e2e::cdp::page::{attach, Page};
use fantastic_e2e::ui::Ui;
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

/// The page the team serves: fantastic's own canvas page.
pub const PAGE: &str = "/canvas_page/file/index.html";

/// The page answers 200 on `port` (no event: the team process serves it once its web boot settled;
/// a short try, `timeout` a guard).
pub async fn wait_http(port: u16, path: &str, timeout: f64) -> bool {
    let end = crate::now() + timeout;
    while crate::now() < end {
        if fantastic_e2e::http::request(port, "GET", path, &[], b"", Duration::from_secs(3))
            .await
            .is_ok_and(|r| r.status == 200)
        {
            return true;
        }
        crate::sleep(0.2).await;
    }
    false
}

/// A Chrome on the team page.
pub struct Browser {
    pub chrome: Chrome,
    pub page: Page,
}

impl Browser {
    /// Chrome (its profile and log under `run_dir`), `w` x `h`, on the page at `port`, open on the
    /// main canvas.
    ///
    /// # Errors
    /// No Chrome, or it did not attach.
    pub async fn open(run_dir: &Path, port: u16, w: u32, h: u32) -> Result<Self> {
        // Chrome picks its own debugging port (base#97): it writes it in its user-data dir
        let exe = chrome_path()?;
        let user_data = run_dir.join("chrome");
        let argv = launch_argv(&exe, false, w, h, &user_data, &[]);
        let mut chrome = Chrome::launch(argv, &run_dir.join("chrome.log"), &user_data)?;
        let page = attach(&mut chrome, Duration::from_secs(30)).await?;
        page.keep_ws_log();
        page.open(&format!(
            "http://127.0.0.1:{port}{PAGE}?canvas={}",
            fantastic_e2e::browser::canvas::CANVAS
        ))
        .await?;
        Ok(Browser { chrome, page })
    }

    /// The page's log lines that name an error.
    #[must_use]
    pub fn errors(&self) -> Vec<String> {
        self.page
            .logs()
            .into_iter()
            .filter(|l| l.to_lowercase().contains("error"))
            .collect()
    }

    /// Close the page, stop Chrome.
    pub async fn close(mut self) {
        self.page.close().await;
        self.chrome.stop().await;
    }
}

/// Bring agent `id`'s row into view in the agent list (the whole tree shown), click it, and wait
/// until the list highlights it; false when the row never showed.
///
/// # Errors
/// The page's.
pub async fn open_agent(ui: &Ui<'_>, id: &str) -> Result<bool> {
    ui.agents_list().set_full(true).await?;
    let found = ui
        .until(30.0, || async { ui.agents_list().row(id).present().await })
        .await?;
    if !found {
        return Ok(false);
    }
    ui.agents_list()
        .row(id)
        .eval("(e) => { e.scrollIntoView({block: 'nearest'}); return true; }")
        .await?;
    ui.agents_list().click(id).await?;
    Ok(ui
        .until(20.0, || async {
            Ok(ui.agents_list().selected().await?.as_deref() == Some(id))
        })
        .await?)
}

/// JS over `(b)`, agent `id`'s frame body: `F(sel)` is every element matching CSS `sel` inside the
/// view (its shadow roots, nested, included), `T(e)` an element's trimmed text.
fn in_view(body: &str) -> String {
    format!(
        "(b) => {{ const all = (n, sel, out) => {{ const r = n.shadowRoot || n; r.querySelectorAll(sel).forEach((e) => out.push(e)); r.querySelectorAll('*').forEach((e) => {{ if (e.shadowRoot) all(e, sel, out); }}); return out; }}; const F = (sel) => all(b, sel, []); const T = (e) => (e.textContent || '').replace(/\\s+/g, ' ').trim(); return ({body}); }}"
    )
}

/// The trimmed texts of every element matching `sel` in agent `id`'s view.
///
/// # Errors
/// The page's.
pub async fn texts(ui: &Ui<'_>, id: &str, sel: &str) -> Result<Vec<String>> {
    let v = ui
        .cell(id)
        .body()
        .eval(&in_view(&format!(
            "F({}).map(T)",
            serde_json::to_string(sel).unwrap_or_default()
        )))
        .await?;
    Ok(v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(str::to_string))
        .collect())
}

/// The first text of `sel` in agent `id`'s view (`""` when absent).
///
/// # Errors
/// The page's.
pub async fn text(ui: &Ui<'_>, id: &str, sel: &str) -> Result<String> {
    Ok(texts(ui, id, sel)
        .await?
        .into_iter()
        .next()
        .unwrap_or_default())
}

/// Until the first text of `sel` in agent `id`'s view satisfies `pred`, at most `secs`; the last
/// text read.
///
/// # Errors
/// The page's.
pub async fn text_until(
    ui: &Ui<'_>,
    id: &str,
    sel: &str,
    secs: f64,
    pred: impl Fn(&str) -> bool,
) -> Result<(bool, String)> {
    let last = std::sync::Mutex::new(String::new());
    let ok = ui
        .until(secs, || async {
            let t = text(ui, id, sel).await?;
            let hit = pred(&t);
            *last.lock().expect("lock") = t;
            Ok(hit)
        })
        .await?;
    Ok((ok, last.into_inner().expect("lock")))
}

/// An attribute of the first element matching `sel` in agent `id`'s view.
///
/// # Errors
/// The page's.
pub async fn attr(ui: &Ui<'_>, id: &str, sel: &str, name: &str) -> Result<Option<String>> {
    let v = ui
        .cell(id)
        .body()
        .eval(&in_view(&format!(
            "(F({}).map((e) => e.getAttribute({}))[0]) ?? null",
            serde_json::to_string(sel).unwrap_or_default(),
            serde_json::to_string(name).unwrap_or_default()
        )))
        .await?;
    Ok(v.as_str().map(str::to_string))
}

/// Click the first element matching `sel` in agent `id`'s view whose text holds `has` (any text when
/// empty), as the view's own control; false when there is none.
///
/// # Errors
/// The page's.
pub async fn click(ui: &Ui<'_>, id: &str, sel: &str, has: &str) -> Result<bool> {
    let v = ui
        .cell(id)
        .body()
        .eval(&in_view(&format!(
            "(() => {{ const e = F({}).find((x) => T(x).includes({})); if (!e) return false; e.scrollIntoView({{block: 'nearest'}}); e.click(); return true; }})()",
            serde_json::to_string(sel).unwrap_or_default(),
            serde_json::to_string(has).unwrap_or_default()
        )))
        .await?;
    Ok(v.as_bool() == Some(true))
}

/// Set the first `select` or `input` matching `sel` in agent `id`'s view to `value` and fire its
/// `change`, as a person picking or typing does; false when there is none.
///
/// # Errors
/// The page's.
pub async fn set_value(ui: &Ui<'_>, id: &str, sel: &str, value: &str) -> Result<bool> {
    let v: Value = ui
        .cell(id)
        .body()
        .eval(&in_view(&format!(
            "(() => {{ const e = F({})[0]; if (!e) return false; e.value = {}; e.dispatchEvent(new Event('change', {{bubbles: true}})); return true; }})()",
            serde_json::to_string(sel).unwrap_or_default(),
            serde_json::to_string(value).unwrap_or_default()
        )))
        .await?;
    Ok(v.as_bool() == Some(true))
}

/// Pick `value` in the select part `part` of agent `id`'s view (the semantic driver: a part the view
/// declares), as a person's choice reaches the view: the part takes the page's focus, the option is
/// chosen and the `input` and `change` of a choice fire, and the part then reads back `value`.
///
/// # Errors
/// The part is absent or takes no focus, it has no option `value`, or it does not read back.
pub async fn choose(ui: &Ui<'_>, id: &str, part: &str, value: &str) -> Result<()> {
    let p = ui.cell(id).part(part);
    p.focus().await?;
    let v = serde_json::to_string(value)?;
    let picked = p
        .eval(&format!(
            "(e) => {{ if (![...e.options].some((o) => o.value === {v})) return false; e.value = {v}; e.dispatchEvent(new Event('input', {{bubbles: true}})); e.dispatchEvent(new Event('change', {{bubbles: true}})); return true; }}"
        ))
        .await?;
    if picked.as_bool() != Some(true) {
        return Err(format!(
            "ui step `choose {value:?} in {id} {part}` failed: it has no such option"
        )
        .into());
    }
    let got = p.value().await?;
    if got.as_deref() != Some(value) {
        return Err(format!(
            "ui step `choose {value:?} in {id} {part}` failed: it reads back {got:?}"
        )
        .into());
    }
    Ok(())
}

/// Type `text` into the field part `part` of agent `id`'s view in place of what it holds, as a person
/// does: the field focused and its text selected, `text` typed (the driver's `type_text`, which must
/// read back), then the field left with Tab (its `change` fires as it is left; a field that still
/// holds the focus after the Tab is blurred).
///
/// # Errors
/// The part is absent or takes no focus, or the typed text does not read back.
pub async fn retype(ui: &Ui<'_>, id: &str, part: &str, text: &str) -> Result<()> {
    let p = ui.cell(id).part(part);
    p.focus().await?;
    p.eval("(e) => (e.select(), true)").await?;
    p.type_text(text).await?;
    for typ in ["rawKeyDown", "keyUp"] {
        ui.page()
            .cdp(
                "Input.dispatchKeyEvent",
                json!({"type": typ, "key": "Tab", "code": "Tab", "windowsVirtualKeyCode": 9}),
            )
            .await?;
    }
    p.eval("(e) => { if (e.getRootNode().activeElement === e) e.blur(); return true; }")
        .await?;
    Ok(())
}

/// The `value` of the first `input` or `select` matching `sel` in agent `id`'s view.
///
/// # Errors
/// The page's.
pub async fn value(ui: &Ui<'_>, id: &str, sel: &str) -> Result<Option<String>> {
    let v = ui
        .cell(id)
        .body()
        .eval(&in_view(&format!(
            "(F({}).map((e) => e.value)[0]) ?? null",
            serde_json::to_string(sel).unwrap_or_default()
        )))
        .await?;
    Ok(v.as_str().map(str::to_string))
}

/// Mark the first element matching `sel` in agent `id`'s view (`data-e2e-old`), so a later read can
/// tell the view drew it again (a redraw makes a new, unmarked element); false when there is none.
///
/// # Errors
/// The page's.
pub async fn mark(ui: &Ui<'_>, id: &str, sel: &str) -> Result<bool> {
    let v = ui
        .cell(id)
        .body()
        .eval(&in_view(&format!(
            "(() => {{ const e = F({})[0]; if (!e) return false; e.setAttribute('data-e2e-old', '1'); return true; }})()",
            serde_json::to_string(sel).unwrap_or_default()
        )))
        .await?;
    Ok(v.as_bool() == Some(true))
}

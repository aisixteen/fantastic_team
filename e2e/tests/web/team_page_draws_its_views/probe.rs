//! web/team_page_draws_its_views (fantastic_team#390): the team page IS fantastic's canvas page, served by
//! the team's own binary and opened in a real Chrome: `kernels | agents | canvas`, the `fit | col |
//! spatial` switch on fit. The team keeps no page, no layout and no list of its own.
//!
//! Every box of #390: the kernel list draws and shows the current kernel; the agent list draws the team
//! tree; on start fit shows the stock canvas first cell (the garage), highlighted in the list; a click on another
//! agent shows it on the right in fit, each of the team's four views (the task registry, the cadencer,
//! the github connector, the bundles registry) as the base renderer of its agent; each left column
//! collapses and expands and the canvas takes the freed width; the light and the dark skin both draw;
//! the page logs no error. Every wait is a state of the page (a DOM fact), never a beat.

use fantastic_e2e::browser::host_proc::Proc as HostProc;
use fantastic_e2e::cdp::chrome::{chrome_path, launch_argv, Chrome};
use fantastic_e2e::cdp::page::attach;
use fantastic_e2e::cdp::Page;
use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

fantastic_team_e2e::probe!("team_page_draws_its_views", body);

/// The page the team serves: fantastic's own canvas page.
const PAGE: &str = "/canvas_page/file/index.html";

const SIDE: &str = "document.getElementById('side')?.shadowRoot";
const PANE: &str = "document.getElementById('canvas')";
/// The strip the view switch sits in, above a fit agent.
const STRIP: f64 = 28.0;
/// JS: the ids of the frames drawn, sorted, joined.
const FRAMES: &str = "[...document.querySelectorAll('.agent-frame')].map(f=>f.dataset.id).sort().join(',')";

fn part(id: &str) -> String {
    format!("{SIDE}?.querySelector('.part[data-part=\"{id}\"]')")
}

fn list(id: &str) -> String {
    format!("{}?.querySelector('.slot')?.shadowRoot", part(id))
}

fn box_of(el: &str) -> String {
    format!("(()=>{{const e={el}; if(!e) return null; const r=e.getBoundingClientRect(); return {{x:r.left, y:r.top, w:r.width, h:r.height}}}})()")
}

fn n(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn frame(id: &str) -> String {
    format!("document.querySelector('.agent-frame[data-id=\"{id}\"]')")
}

/// A real click at the middle of the element `el` (a JS expression).
async fn click(pg: &Page, el: &str) -> Result<()> {
    // a row below the fold of its list is brought into view first
    pg.js(&format!("(()=>{{const e={el}; if (e) e.scrollIntoView({{block: 'nearest'}}); return !!e}})()")).await?;
    let b = pg.js(&box_of(el)).await?;
    pg.click_at(n(&b, "x") + n(&b, "w") / 2.0, n(&b, "y") + n(&b, "h") / 2.0).await
}

/// The wait for fit to fill the pane with frame `id` alone (less the switch's strip).
async fn fit_fills(pg: &Page, id: &str) -> Result<bool> {
    let js = format!(
        "(()=>{{const p={PANE}, f={}; if(!p||!f||{FRAMES}!=='{id}') return false; const a=p.getBoundingClientRect(), b=f.getBoundingClientRect(); return Math.abs(b.left-a.left)<1 && Math.abs(b.width-a.width)<1 && Math.abs(b.top-a.top-{STRIP})<1 && Math.abs(b.bottom-a.bottom)<1}})()",
        frame(id)
    );
    pg.until(&js, 20.0).await
}

/// The wait for the view of agent `id` to be drawn in its frame: its renderer's DOM holds some text that names it.
fn view_drawn(id: &str) -> String {
    format!(
        "(()=>{{const f={}; if(!f) return false; const t=(n)=>(n.shadowRoot?t(n.shadowRoot):'')+[...n.childNodes].map((c)=>c.nodeType===3?c.textContent:(c.nodeType===1?t(c):'')).join(' '); const s=t(f.querySelector('.frame-body')); return s.toLowerCase().includes('{id}') && s.trim().length > 20 && !/unknown_agent|no agent/i.test(s) && !f.querySelector('.frame-body')?.shadowRoot?.querySelector('.name-only')}})()",
        frame(id)
    )
}

/// A column's show/hide control clicked, then the wait for its new state and for the canvas to sit on the page's width.
async fn toggle(pg: &Page, id: &str, to: &str) -> Result<bool> {
    click(pg, &format!("{}?.querySelector('.tog')", part(id))).await?;
    pg.until(&format!("{}?.getAttribute('data-open') === '{to}'", part(id)), 10.0).await?;
    pg.until("(()=>{const c=document.getElementById('canvas'), s=document.getElementById('side'); return !!c && !!s && Math.abs(c.getBoundingClientRect().left - s.getBoundingClientRect().right) < 1})()", 10.0).await
}

async fn wait_http(port: u16, path: &str, timeout: f64) -> bool {
    let end = fantastic_team_e2e::now() + timeout;
    while fantastic_team_e2e::now() < end {
        if fantastic_e2e::http::request(port, "GET", path, &[], b"", Duration::from_secs(3)).await.is_ok_and(|r| r.status == 200) {
            return true;
        }
        fantastic_team_e2e::sleep(0.2).await;
    }
    false
}

/// The test's operator on a product-seeded folder, as the other app tests make it.
fn operator_lines(folder: &Path) -> Result<()> {
    let fleet = fantastic_team_e2e::e2e_dir().join("fleets").join("stock");
    for rel in ["agents/user/agents/web/agent.yaml", "agents/user/agents/web/agents/mcp/agent.yaml"] {
        let lines: Value = serde_yaml::from_str(&std::fs::read_to_string(fleet.join(rel))?)?;
        let path = folder.join(".fantastic").join(rel);
        let mut rec: Value = serde_yaml::from_str(&std::fs::read_to_string(&path)?)?;
        let can = rec.as_object_mut().ok_or_else(|| format!("{}: not a record", path.display()))?.entry("can").or_insert_with(|| json!({}));
        for (target, level) in lines["can"].as_object().into_iter().flatten() {
            can[target.as_str()] = level.clone();
        }
        std::fs::write(&path, serde_yaml::to_string(&rec)?)?;
    }
    Ok(())
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let folder: PathBuf = t.run_dir.join("team");
    std::fs::create_dir_all(&folder)?;
    t.work = folder.clone();
    let keys = t.fake_keys()?;
    let env: Vec<(String, String)> = vec![("E2E_MODEL_KEY".into(), keys.model_key.clone())];
    let mut team = Team::new(&t.binary, &folder, &env);
    // the first run seeds the team's agents from the blueprint
    let seed_port = fantastic_e2e::host::free_port()?;
    let log = t.run_dir.join("seed.log");
    let f = std::fs::File::create(&log)?;
    let mut cmd = tokio::process::Command::new(&t.binary);
    cmd.args(["webui", "--port", &seed_port.to_string()]).env_clear().envs(env.iter().map(|(a, b)| (a, b))).current_dir(&folder).stdin(Stdio::null()).stdout(f.try_clone()?).stderr(f);
    let mut seed = HostProc::spawn(&mut cmd)?;
    let up = wait_http(seed_port, PAGE, 30.0).await;
    v.check("a first run seeds the directory and serves the base canvas page", up, tail(&fantastic_e2e::oslayer::read_lossy(&log), 600));
    let end = fantastic_team_e2e::now() + 30.0;
    while fantastic_team_e2e::now() < end && !folder.join(team::ENDPOINT).exists() {
        fantastic_team_e2e::sleep(0.3).await;
    }
    seed.term();
    seed.wait(30.0).await;
    seed.stop().await;
    operator_lines(&folder)?;
    let port = fantastic_e2e::host::free_port()?;
    team.start(&["webui".to_string(), "--port".to_string(), port.to_string()]).await?;
    // the cadencer is made by a lead under itself (the lead directive), not seeded: made there
    // here, as the operator; the page reaches it through its line on the lead's tree
    let made = team::create(&team, json!({"id": "cadencer", "parent_id": "lead", "handler_module": "team_cadencer.tools"})).await;
    v.check("the cadencer is made", made.is_ok(), format!("{made:?}"));
    t.team = Some(team);
    if !wait_http(port, PAGE, 30.0).await {
        return Err(format!("the page is not served\n{}", tail(&t.team().log(), 800)).into());
    }
    // the team has no page of its own
    let own = fantastic_e2e::http::request(port, "GET", "/team_page/file/index.html", &[], b"", Duration::from_secs(3)).await.map(|r| r.status).unwrap_or(0);
    v.check("the team serves no page of its own (/team_page is gone)", own == 404, format!("status {own}"));
    // the real browser
    let cdp = fantastic_e2e::host::free_port()?;
    let exe = chrome_path()?;
    let argv = launch_argv(&exe, false, 1400, 900, cdp, &t.run_dir.join("chrome"), &[]);
    let mut chrome = Chrome::launch(argv, &t.run_dir.join("chrome.log"), cdp)?;
    let pg = attach(&mut chrome, Duration::from_secs(30)).await?;
    pg.keep_ws_log();
    pg.open(&format!("http://127.0.0.1:{port}{PAGE}")).await?;

    // 1: the kernel list draws and shows the current kernel
    let kernel = pg.until(&format!("!!{}?.querySelector('#strip .k.here')", list("kernels")), 30.0).await?;
    v.check("the kernel list draws and shows the current kernel", kernel, "");
    // 2: the agent list draws the team tree
    let rows = pg.until(&format!("!!{}?.querySelector('.r.a[data-id=\"lead\"]')", list("agents")), 30.0).await?;
    v.check("the agent list draws the team tree (the lead is a row)", rows, "");
    // the page is in fit, the switch beside the show/hide controls
    let fit = pg.until(&format!("{PANE}?.dataset.view === 'fit' && document.querySelector('.view-switch button[data-mode=\"fit\"]')?.getAttribute('aria-pressed') === 'true'"), 30.0).await?;
    v.check("the canvas is in fit, the switch is on it", fit, "");
    // 3: on start fit shows the stock canvas's first cell (the garage), alone on the right
    let first_fit = fit_fills(&pg, "canvas_garage").await?;
    let first_drawn = pg.until(&format!("(()=>{{const f={}; return !!f && (f.querySelector('.frame-body')?.shadowRoot?.childElementCount ?? 0) > 0}})()", frame("canvas_garage")), 30.0).await?;
    v.check("on start the canvas's first cell (the garage) is fitted on the right and drawn", first_fit && first_drawn, pg.js(FRAMES).await.map(|x| x.to_string()).unwrap_or_default());

    // the whole kernel tree, not the compact one: the team's own agents are rows then
    let full = format!("{}?.querySelector('#full')", list("agents"));
    pg.until(&format!("!!{full}"), 20.0).await?;
    click(&pg, &full).await?;
    pg.until(&format!("{full}?.getAttribute('aria-checked') === 'true'"), 10.0).await?;
    let first_sel = pg.until(&format!("{}?.querySelector('.r.a.sel')?.dataset.id === 'canvas_garage'", list("agents")), 30.0).await?;
    v.check("the list highlights the agent fit shows at start", first_sel, "");
    // 4: a click on another agent shows it on the right in fit: each of the four team views
    for (id, what) in [("tasks", "the task registry"), ("github", "the github connector"), ("bundles", "the bundles registry"), ("cadencer", "the cadencer")] {
        let row = format!("{}?.querySelector('.r.a[data-id=\"{id}\"] .main')", list("agents"));
        let found = pg.until(&format!("!!{row}"), 30.0).await?;
        v.check(format!("{what}: its row is in the agent list"), found, "");
        if !found {
            continue;
        }
        click(&pg, &row).await?;
        let fitted = fit_fills(&pg, id).await?;
        let sel = pg.until(&format!("{}?.querySelector('.r.a.sel')?.dataset.id === '{id}'", list("agents")), 20.0).await?;
        let drawn = pg.until(&view_drawn(id), 30.0).await?;
        v.check(format!("{what}: a click shows it on the right in fit, highlighted, its view drawn"), fitted && sel && drawn, pg.js(&format!("(()=>{{const f={}; if(!f) return 'no frame'; const t=(n)=>(n.shadowRoot?t(n.shadowRoot):'')+[...n.childNodes].map((c)=>c.nodeType===3?c.textContent:(c.nodeType===1&&c.tagName!=='STYLE'?t(c):'')).join(' '); return t(f.querySelector('.frame-body')).replace(/\\s+/g,' ').slice(0,300)}})()", frame(id))).await.map(|x| x.to_string()).unwrap_or_default());
    }

    // 5: each left column collapses and expands, and the canvas takes the freed width
    let pane0 = pg.js(&box_of(PANE)).await?;
    let mut ok = toggle(&pg, "kernels", "false").await? && fit_fills(&pg, "cadencer").await?;
    let pane1 = pg.js(&box_of(PANE)).await?;
    ok &= n(&pane1, "w") > n(&pane0, "w") + 10.0;
    v.check("the kernel column collapses; the canvas takes its width and the agent refits", ok, format!("{} -> {}", n(&pane0, "w"), n(&pane1, "w")));
    let mut ok = toggle(&pg, "agents", "false").await? && fit_fills(&pg, "cadencer").await?;
    let pane2 = pg.js(&box_of(PANE)).await?;
    ok &= n(&pane2, "w") > n(&pane1, "w") + 10.0;
    v.check("the agent column collapses too; the canvas takes its width and the agent refits", ok, format!("{} -> {}", n(&pane1, "w"), n(&pane2, "w")));
    let mut ok = toggle(&pg, "kernels", "true").await? && toggle(&pg, "agents", "true").await? && fit_fills(&pg, "cadencer").await?;
    ok &= (n(&pg.js(&box_of(PANE)).await?, "w") - n(&pane0, "w")).abs() <= 1.0;
    v.check("both columns expand again; the canvas gives the width back", ok, "");

    // 6: the light and the dark skin both draw (set on the canvas through the page's own socket route)
    let lum = "(c=>{const m=c.match(/[\\d.]+/g).map(Number); return (0.2126*m[0]+0.7152*m[1]+0.0722*m[2])/255})";
    for (name, light) in [("day", true), ("dark", false)] {
        // the page's own socket route, as the page's leg: the canvas's `skin`
        let set = fantastic_e2e::browser::canvas::web_call(port, "canvas_root", "canvas_root", json!({"type": "skin", "name": name}), 30.0).await.map_err(|e| e.to_string());
        let skinned = pg.until(&format!("document.documentElement.dataset.skin === '{name}'"), 20.0).await?;
        let drawn = pg.until(&format!("(()=>{{const f={}; return !!f && (f.querySelector('.frame-body')?.shadowRoot?.childElementCount ?? 0) > 0}})()", frame("cadencer")), 20.0).await?;
        let readable = pg
            .js_true(&format!(
                "(()=>{{const lum={lum}; const t=lum(getComputedStyle(document.querySelector('.view-switch button[data-mode=\"col\"]')).color); const p=lum(getComputedStyle(document.body).backgroundColor); return {}}})()",
                if light { "t < p - 0.3" } else { "t > p + 0.3" }
            ))
            .await?;
        v.check(format!("the {name} skin draws the page and the fit agent, the switch readable"), skinned && drawn && readable, format!("{set:?}"));
    }

    let errs: Vec<String> = pg.logs().into_iter().filter(|l| l.to_lowercase().contains("error")).collect();
    v.check("the page logged no error", errs.is_empty(), errs.join("\n"));
    pg.close().await;
    chrome.stop().await;
    t.team_mut().stop().await;
    Ok(())
}

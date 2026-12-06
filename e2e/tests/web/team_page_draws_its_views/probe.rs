//! web/team_page_draws_its_views: the team page, opened in a real Chrome, draws the stock sidebar on
//! the left and, for each of the four team views (the task registry, the cadencer, the github
//! connector, the bundles registry), the view of the agent picked in the tree on the right: the page
//! imports the base thin client, `team_page` answers `web_call renderer {id}`, and each view is a
//! renderer that reads its own agent through `web_call`.

use fantastic_e2e::browser::host_proc::Proc as HostProc;
use fantastic_e2e::cdp::chrome::{chrome_path, launch_argv, Chrome};
use fantastic_e2e::cdp::page::attach;
use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

fantastic_team_e2e::probe!("team_page_draws_its_views", body);

/// JS: the first element matching `sel`, looking through every shadow root of the page.
const DEEP_FN: &str = "const deep = (root, sel) => { const f = root.querySelector(sel); if (f) return f; for (const el of root.querySelectorAll('*')) { if (el.shadowRoot) { const g = deep(el.shadowRoot, sel); if (g) return g; } } return null; };";

/// JS: `body` run with `deep` in scope (an expression of its own, so a repeated poll redeclares nothing).
fn with_deep(body: &str) -> String {
    format!("(() => {{ {DEEP_FN} {body} }})()")
}

/// JS: the text of everything drawn in the right cell (its shadow roots included).
fn right_text() -> String {
    format!("(() => {{ const t = (n) => (n.shadowRoot ? t(n.shadowRoot) : '') + [...n.childNodes].map((c) => c.nodeType === 3 ? c.textContent : (c.nodeType === 1 ? (c.shadowRoot ? t(c.shadowRoot) + '' : '') + t(c) : '')).join(' '); return t(document.getElementById('body-right')); }})()")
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
    let up = wait_http(seed_port, "/team_page/file/index.html", 30.0).await;
    v.check("a first run seeds the directory and serves the page", up, tail(&fantastic_e2e::oslayer::read_lossy(&log), 600));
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
    // the cadencer is made by a lead, not seeded: made here, as the operator
    let made = team::create(&team, json!({"id": "cadencer", "parent_id": "user", "handler_module": "team_cadencer.tools"})).await;
    v.check("the cadencer is made", made.is_ok(), format!("{made:?}"));
    t.team = Some(team);
    if !wait_http(port, "/team_page/file/index.html", 30.0).await {
        return Err(format!("the page is not served\n{}", tail(&t.team().log(), 800)).into());
    }
    // the real browser
    let cdp = fantastic_e2e::host::free_port()?;
    let exe = chrome_path()?;
    let argv = launch_argv(&exe, false, 1400, 900, cdp, &t.run_dir.join("chrome"), &[]);
    let mut chrome = Chrome::launch(argv, &t.run_dir.join("chrome.log"), cdp)?;
    let pg = attach(&mut chrome, Duration::from_secs(30)).await?;
    pg.keep_ws_log();
    pg.open(&format!("http://127.0.0.1:{port}/team_page/file/index.html")).await?;
    let sidebar = with_deep("return !!deep(document.getElementById('body-left'), '[role=treeitem]');");
    let diag = pg.js(&with_deep("const ids = []; const walk = (r) => { for (const el of r.querySelectorAll('*')) { if (el.shadowRoot) { el.shadowRoot.querySelectorAll('[role=treeitem]').forEach((n) => ids.push(n.dataset.id)); walk(el.shadowRoot); } } }; walk(document.getElementById('body-left')); return ids.join(',');")).await.map(|x| x.to_string()).unwrap_or_default();
    v.check("the left cell draws the stock sidebar (agent rows)", pg.until(&sidebar, 30.0).await?, diag);
    // the whole kernel tree, not the compact one
    let full = with_deep("const b = deep(document.getElementById('body-left'), '#full'); if (!b) return false; if (b.getAttribute('aria-checked') !== 'true') b.click(); return true;");
    v.check("the Full switch turns the whole tree on", pg.until(&full, 30.0).await?, "");
    for (id, what) in [("tasks", "the task registry"), ("github", "the github connector"), ("bundles", "the bundles registry"), ("cadencer", "the cadencer")] {
        let row = with_deep(&format!("const r = deep(document.getElementById('body-left'), '[role=treeitem][data-id=\"{id}\"]'); if (!r) return false; (r.querySelector('.main') || r).click(); return true;"));
        let found = pg.until(&row, 30.0).await?;
        let seen = pg.js(&with_deep("const ids = []; const walk = (r) => { for (const el of r.querySelectorAll('*')) { if (el.shadowRoot) { el.shadowRoot.querySelectorAll('[role=treeitem]').forEach((n) => ids.push(n.dataset.id)); walk(el.shadowRoot); } } }; walk(document.getElementById('body-left')); return ids.join(',');")).await.map(|x| x.to_string()).unwrap_or_default();
        v.check(format!("{what}: its row is in the tree"), found, seen);
        if !found {
            continue;
        }
        let drawn = format!("(() => {{ const s = {}; return s.includes('{id}') && s.trim().length > 20; }})()", right_text());
        let ok = pg.until(&drawn, 30.0).await?;
        v.check(format!("{what}: the right cell draws its view"), ok, cut(&pg.js(&right_text()).await.map(|x| x.to_string()).unwrap_or_default(), 300));
    }
    let errs: Vec<String> = pg.logs().into_iter().filter(|l| l.to_lowercase().contains("error")).collect();
    v.check("the page logged no error", errs.is_empty(), errs.join("\n"));
    pg.close().await;
    chrome.stop().await;
    t.team_mut().stop().await;
    Ok(())
}

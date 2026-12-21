//! web/team_page_draws_its_views (fantastic_team#390): the team page IS fantastic's canvas page, served by
//! the team's own binary and opened in a real Chrome: `kernels | agents | canvas`, the `fit | col |
//! spatial` switch on fit. The team keeps no page, no layout and no list of its own.
//!
//! Every box of #390: the kernel list draws and shows the current kernel; the agent list draws the team
//! tree; on start fit shows the stock canvas first cell (the garage), highlighted in the list; a click on another
//! agent shows it on the right in fit, each of the team's four views (the task registry, the cadencer,
//! the github connector, the bundles registry) as the base renderer of its agent; each left column
//! collapses and expands and the canvas takes the freed width; the page opens on the team's own skin and
//! background (#490); the light and the dark skin both draw;
//! the page logs no error. Every wait is a state of the page (a DOM fact), never a beat.

use fantastic_e2e::browser::host_proc::Proc as HostProc;
use fantastic_e2e::cdp::chrome::{chrome_path, launch_argv, Chrome};
use fantastic_e2e::cdp::page::attach;
use fantastic_e2e::ui::Ui;
use fantastic_team_e2e::page::PAGE;
use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

fantastic_team_e2e::probe!("team_page_draws_its_views", body);

/// The strip the view switch sits in, above a fit agent.
const STRIP: f64 = 28.0;

/// The ids of the frames drawn, sorted, joined.
async fn frames(ui: &Ui<'_>) -> Result<String> {
    let mut f = ui.canvas().cells().await?;
    f.sort();
    Ok(f.join(","))
}

/// The wait for fit to fill the pane with frame `id` alone (less the switch's strip).
async fn fit_fills(ui: &Ui<'_>, id: &str) -> Result<bool> {
    ui.until(20.0, || async {
        if frames(ui).await? != id {
            return Ok(false);
        }
        let (Some(a), Some(b)) = (
            ui.canvas().pane().rect().await?,
            ui.cell(id).frame().rect().await?,
        ) else {
            return Ok(false);
        };
        Ok((b.x - a.x).abs() < 1.0
            && (b.w - a.w).abs() < 1.0
            && (b.y - a.y - STRIP).abs() < 1.0
            && (b.y + b.h - (a.y + a.h)).abs() < 1.0)
    })
    .await
}

/// The wait for the view of agent `id` to be drawn in its frame: its renderer's DOM holds some text that names it,
/// and no refusal (`unknown_agent`, `no agent '<id>'`; a card's own words, "you start no agent", are not one).
async fn view_drawn(ui: &Ui<'_>, id: &str) -> Result<bool> {
    let js = format!(
        "(b) => {{ const t = (n) => (n.shadowRoot ? t(n.shadowRoot) : '') + [...n.childNodes].map((c) => c.nodeType === 3 ? c.textContent : (c.nodeType === 1 ? t(c) : '')).join(' '); const s = t(b); return s.toLowerCase().includes('{id}') && s.trim().length > 20 && !/unknown_agent|no agent '/i.test(s) && !b.shadowRoot?.querySelector('.name-only'); }}"
    );
    ui.until(30.0, || async {
        Ok(ui.cell(id).body().eval(&js).await?.as_bool() == Some(true))
    })
    .await
}

/// A column's show/hide control clicked, then the wait for its new state and for the canvas to sit on the page's width.
async fn toggle(ui: &Ui<'_>, id: &str, to: bool) -> Result<bool> {
    ui.sidebar().set_shown(id, to).await?;
    ui.until(10.0, || async {
        let (Some(a), Some(c)) = (
            ui.sidebar().toggle("agents").rect().await?,
            ui.canvas().pane().rect().await?,
        ) else {
            return Ok(false);
        };
        Ok((c.x - (a.x + a.w)).abs() <= 1.0)
    })
    .await
}

/// The pane's width on the screen (NaN when absent).
async fn pane_w(ui: &Ui<'_>) -> Result<f64> {
    Ok(ui.canvas().pane().rect().await?.map_or(f64::NAN, |r| r.w))
}

async fn wait_http(port: u16, path: &str, timeout: f64) -> bool {
    let end = fantastic_team_e2e::now() + timeout;
    while fantastic_team_e2e::now() < end {
        if fantastic_e2e::http::request(port, "GET", path, &[], b"", Duration::from_secs(3))
            .await
            .is_ok_and(|r| r.status == 200)
        {
            return true;
        }
        fantastic_team_e2e::sleep(0.2).await;
    }
    false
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
    cmd.args(["webui", "--port", &seed_port.to_string()])
        .env_clear()
        .envs(team.env.iter().map(|(a, b)| (a, b)))
        .current_dir(&folder)
        .stdin(Stdio::null())
        .stdout(f.try_clone()?)
        .stderr(f);
    let mut seed = HostProc::spawn(&mut cmd)?;
    let up = wait_http(seed_port, PAGE, 30.0).await;
    v.check(
        "a first run seeds the directory and serves the base canvas page",
        up,
        tail(&fantastic_e2e::oslayer::read_lossy(&log), 600),
    );
    let end = fantastic_team_e2e::now() + 30.0;
    while fantastic_team_e2e::now() < end && !team::channel(&folder).exists() {
        fantastic_team_e2e::sleep(0.3).await;
    }
    seed.term();
    seed.wait(30.0).await;
    seed.stop().await;
    let port = fantastic_e2e::host::free_port()?;
    team.start(&["webui".to_string(), "--port".to_string(), port.to_string()])
        .await?;
    // the port the team serves (the start picks another when this one was taken, #325)
    let port = team.port.unwrap_or(port);
    // the page reaches the seeded cadencer through its line on the lead's tree
    let st = team.result("cadencer", json!({"type": "status"})).await;
    v.check(
        "the cadencer is seeded, on",
        st["settings"]["enabled"] == true,
        st.to_string(),
    );
    t.team = Some(team);
    if !wait_http(port, PAGE, 30.0).await {
        return Err(format!("the page is not served\n{}", tail(&t.team().log(), 800)).into());
    }
    // the team has no page of its own
    let own = fantastic_e2e::http::request(
        port,
        "GET",
        "/team_page/file/index.html",
        &[],
        b"",
        Duration::from_secs(3),
    )
    .await
    .map(|r| r.status)
    .unwrap_or(0);
    v.check(
        "the team serves no page of its own (/team_page is gone)",
        own == 404,
        format!("status {own}"),
    );
    // the real browser; Chrome picks its own debugging port (base#97), written in its user-data dir
    let exe = chrome_path()?;
    let user_data = t.run_dir.join("chrome");
    let argv = launch_argv(&exe, false, 1400, 900, &user_data, &[]);
    let mut chrome = Chrome::launch(argv, &t.run_dir.join("chrome.log"), &user_data)?;
    let pg = attach(&mut chrome, Duration::from_secs(30)).await?;
    pg.keep_ws_log();
    pg.open(&format!(
        "http://127.0.0.1:{port}{PAGE}?canvas={}",
        fantastic_e2e::browser::canvas::CANVAS
    ))
    .await?;

    let ui = &Ui::new(&pg);
    // 1: the kernel list draws and shows the current kernel (its row keyed `here`)
    let kernel = ui
        .until(30.0, || async {
            Ok(ui.kernels_list().rows().await?.iter().any(|k| k == "here"))
        })
        .await?;
    v.check(
        "the kernel list draws and shows the current kernel",
        kernel,
        "",
    );
    // the team's look (#490): the page opens on the blueprint's picks, the `ember` skin and the
    // `halftone` background (the background agent's pick, drawn on the page's background canvas)
    let skinned = ui
        .until(30.0, || async {
            Ok(ui.skin().await?.as_deref() == Some("ember"))
        })
        .await?;
    let bg = fantastic_e2e::browser::canvas::page_call(
        port,
        "canvas_root",
        "background",
        json!({"type": "reflect"}),
        30.0,
    )
    .await
    .map_err(|e| e.to_string());
    let picked = bg.as_ref().is_ok_and(|r| r["background"] == "halftone");
    let drawn = ui
        .until(30.0, || async {
            Ok(ui.bg_drawn().await?.as_str() == Some("drawn"))
        })
        .await?;
    v.check(
        "the page opens on the team's look: the ember skin and the halftone background, drawn",
        skinned && picked && drawn,
        format!("{bg:?}"),
    );
    // 2: the agent list draws the team tree
    let rows = ui
        .until(30.0, || async {
            ui.agents_list().row("lead").present().await
        })
        .await?;
    v.check(
        "the agent list draws the team tree (the lead is a row)",
        rows,
        "",
    );
    // the page is in fit, the switch beside the show/hide controls
    let fit = ui
        .until(30.0, || async { ui.canvas().is_mode("fit").await })
        .await?;
    v.check("the canvas is in fit, the switch is on it", fit, "");
    // 3: on start fit shows the stock canvas's first cell (the garage), alone on the right
    let first_fit = fit_fills(ui, "canvas_garage").await?;
    let first_drawn = ui
        .until(30.0, || async { ui.cell("canvas_garage").drawn().await })
        .await?;
    v.check(
        "on start the canvas's first cell (the garage) is fitted on the right and drawn",
        first_fit && first_drawn,
        frames(ui).await.unwrap_or_default(),
    );

    // the whole kernel tree, not the compact one: the team's own agents are rows then
    ui.agents_list().set_full(true).await?;
    let first_sel = ui
        .until(30.0, || async {
            Ok(ui.agents_list().selected().await?.as_deref() == Some("canvas_garage"))
        })
        .await?;
    v.check(
        "the list highlights the agent fit shows at start",
        first_sel,
        "",
    );
    // 4: a click on another agent shows it on the right in fit: each of the four team views
    for (id, what) in [
        ("tasks", "the task registry"),
        ("github", "the github connector"),
        ("bundles", "the bundles registry"),
        ("cadencer", "the cadencer"),
    ] {
        let found = ui
            .until(30.0, || async { ui.agents_list().row(id).present().await })
            .await?;
        v.check(format!("{what}: its row is in the agent list"), found, "");
        if !found {
            continue;
        }
        // a row below the fold of its list is brought into view first
        ui.agents_list()
            .row(id)
            .eval("(e) => { e.scrollIntoView({block: 'nearest'}); return true; }")
            .await?;
        ui.agents_list().click(id).await?;
        let fitted = fit_fills(ui, id).await?;
        let sel = ui
            .until(20.0, || async {
                Ok(ui.agents_list().selected().await?.as_deref() == Some(id))
            })
            .await?;
        let drawn = view_drawn(ui, id).await?;
        v.check(
            format!("{what}: a click shows it on the right in fit, highlighted, its view drawn"),
            fitted && sel && drawn,
            ui.cell(id)
                .text()
                .await
                .ok()
                .flatten()
                .unwrap_or_default()
                .chars()
                .take(300)
                .collect::<String>(),
        );
    }

    // 5: each left column collapses and expands, and the canvas takes the freed width
    let pane0 = pane_w(ui).await?;
    let mut ok = toggle(ui, "kernels", false).await? && fit_fills(ui, "cadencer").await?;
    let pane1 = pane_w(ui).await?;
    ok &= pane1 > pane0 + 10.0;
    v.check(
        "the kernel column collapses; the canvas takes its width and the agent refits",
        ok,
        format!("{pane0} -> {pane1}"),
    );
    let mut ok = toggle(ui, "agents", false).await? && fit_fills(ui, "cadencer").await?;
    let pane2 = pane_w(ui).await?;
    ok &= pane2 > pane1 + 10.0;
    v.check(
        "the agent column collapses too; the canvas takes its width and the agent refits",
        ok,
        format!("{pane1} -> {pane2}"),
    );
    let mut ok = toggle(ui, "kernels", true).await?
        && toggle(ui, "agents", true).await?
        && fit_fills(ui, "cadencer").await?;
    ok &= (pane_w(ui).await? - pane0).abs() <= 1.0;
    v.check(
        "both columns expand again; the canvas gives the width back",
        ok,
        "",
    );

    // 6: the light and the dark skin both draw (picked on the page's skin agent through the page's own socket route)
    for (name, light) in [("day", true), ("dark", false)] {
        // the page's own socket route, as the page's leg: the skin agent's record names the skin
        // shown (base#845: `update_agent skin skin=<name>`, the leg's `update` line on it)
        let set = fantastic_e2e::browser::canvas::page_call(
            port,
            "canvas_root",
            "kernel",
            json!({"type": "update_agent", "id": "skin", "skin": name}),
            30.0,
        )
        .await
        .map_err(|e| e.to_string());
        let skinned = ui
            .until(20.0, || async {
                Ok(ui.skin().await?.as_deref() == Some(name))
            })
            .await?;
        let drawn = ui
            .until(20.0, || async { ui.cell("cadencer").drawn().await })
            .await?;
        let readable = ui.sidebar().readable("agents", light).await?;
        v.check(
            format!("the {name} skin draws the page and the fit agent, the switch readable"),
            skinned && drawn && readable,
            format!("{set:?}"),
        );
    }

    let errs: Vec<String> = pg
        .logs()
        .into_iter()
        .filter(|l| l.to_lowercase().contains("error"))
        .collect();
    v.check("the page logged no error", errs.is_empty(), errs.join("\n"));
    pg.close().await;
    chrome.stop().await;
    t.team_mut().stop().await;
    Ok(())
}

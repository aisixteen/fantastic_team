//! web/files_open_and_follow_disk: a person opens the team folder's files from the agents list and
//! sees each change on the disk: the team's binary on its shipped setup, a real Chrome, real files.
//! The page is used as it opens (`fit`: one agent fills the pane). Every wait is a state of the page.

use fantastic_e2e::capture::png;
use fantastic_e2e::ui::Ui;
use fantastic_team_e2e::page::{self, Browser, PAGE};
use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;
use std::path::Path;

fantastic_team_e2e::probe!("files_open_and_follow_disk", body);

/// How long a view may take to show what is on the disk.
const SHOWN_S: f64 = 12.0;
/// JS over an element: every element of its view (its shadow roots, nested, included) matching `sel`.
const IN: &str = "const all = (n, sel) => { const r = n.shadowRoot || n; let out = [...r.querySelectorAll(sel)]; for (const e of r.querySelectorAll('*')) if (e.shadowRoot) out = out.concat(all(e, sel)); return out; };";

/// A PNG of one colour, `w` x `h`: 8-bit RGB, its zlib stream one stored block.
fn picture_file(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    fn crc(d: &[u8]) -> u32 {
        !d.iter().fold(!0u32, |c, b| {
            (0..8).fold(c ^ u32::from(*b), |c, _| {
                if c & 1 == 1 {
                    (c >> 1) ^ 0xedb8_8320
                } else {
                    c >> 1
                }
            })
        })
    }
    let mut out = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
    let mut chunk = |kind: &[u8; 4], data: &[u8]| {
        let body = [&kind[..], data].concat();
        out.extend(
            u32::try_from(data.len())
                .expect("a small chunk")
                .to_be_bytes(),
        );
        out.extend(&body);
        out.extend(crc(&body).to_be_bytes());
    };
    let raw: Vec<u8> = (0..h)
        .flat_map(|_| std::iter::once(0).chain((0..w).flat_map(move |_| rgb)))
        .collect();
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), x| {
        let a = (a + u32::from(*x)) % 65521;
        (a, (a + b) % 65521)
    });
    let len = u16::try_from(raw.len()).expect("a small picture");
    let z = [
        &[0x78, 0x01, 0x01][..],
        &len.to_le_bytes(),
        &(!len).to_le_bytes(),
        &raw,
        &((b << 16) | a).to_be_bytes(),
    ]
    .concat();
    chunk(
        b"IHDR",
        &[&w.to_be_bytes()[..], &h.to_be_bytes(), &[8, 2, 0, 0, 0]].concat(),
    );
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    out
}

/// A PDF of one page painted all over in the colour `rgb` (each 0 or 1).
fn pdf(rgb: &str) -> String {
    let paint = format!("{rgb} rg 0 0 300 144 re f");
    format!("%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 144]/Contents 4 0 R>>endobj\n4 0 obj<</Length {}>>stream\n{paint}\nendstream endobj\ntrailer<</Root 1 0 R>>\n%%EOF\n", paint.len())
}

/// The part of the page (0 to 1) painted in the colour `rgb` now, read off a screenshot.
async fn painted(ui: &Ui<'_>, rgb: [u8; 3]) -> Result<f64> {
    let shot = ui
        .page()
        .cdp("Page.captureScreenshot", json!({"format": "png"}))
        .await?;
    let img = png::decode(&png::base64(shot["data"].as_str().unwrap_or_default())?)?;
    let hits = img
        .rgba
        .chunks(4)
        .filter(|p| (0..3).all(|i| p[i].abs_diff(rgb[i]) < 12))
        .count();
    #[allow(clippy::cast_precision_loss)]
    let share = hits as f64 / (img.w * img.h) as f64;
    Ok(share)
}

/// The agent that shows `path` in the pane now: a preview of it whose frame is the one drawn.
async fn shows(ui: &Ui<'_>, path: &str) -> Result<Option<String>> {
    let st = ui.state().await?;
    Ok(st
        .open_files
        .iter()
        .find(|f| f.path.as_deref() == Some(path) && st.frames == [f.cell.clone()])
        .map(|f| f.cell.clone()))
}

/// The wait for `path` to be what the pane shows: the agent that shows it.
async fn shown(ui: &Ui<'_>, path: &str) -> Result<Option<String>> {
    ui.until(SHOWN_S, || async { Ok(shows(ui, path).await?.is_some()) })
        .await?;
    shows(ui, path).await
}

/// `path`'s row scrolled into view, and its name clicked.
async fn click_name(ui: &Ui<'_>, path: &str) -> Result<()> {
    let row = ui.files().row(path);
    ui.expect(&format!("{path} is listed"), SHOWN_S, || async {
        row.present().await
    })
    .await?;
    row.eval("(e) => { e.scrollIntoView({block: 'nearest'}); return true; }")
        .await?;
    row.part("row-main").click().await?;
    Ok(())
}

/// The picture cell `id` draws: `[width, height, r, g, b]` of the file as the browser decoded it.
async fn picture(ui: &Ui<'_>, id: &str) -> Result<Value> {
    ui.cell(id).body().eval(&format!("(b) => {{ {IN} const i = all(b, '.pv-img img')[0]; if (!i || !i.complete || !i.naturalWidth) return null; const c = document.createElement('canvas'); c.width = i.naturalWidth; c.height = i.naturalHeight; const x = c.getContext('2d'); x.drawImage(i, 0, 0); return [c.width, c.height, ...x.getImageData(c.width >> 1, c.height >> 1, 1, 1).data.slice(0, 3)]; }}")).await.map_err(Into::into)
}

/// How wide the picture of cell `id` is on the screen, and the zoom of the page itself.
async fn width(ui: &Ui<'_>, id: &str) -> Result<(f64, f64)> {
    let v = ui.cell(id).body().eval(&format!("(b) => {{ {IN} return [all(b, '.pv-img img')[0].getBoundingClientRect().width, visualViewport.scale]; }}")).await?;
    Ok((
        v[0].as_f64().unwrap_or_default(),
        v[1].as_f64().unwrap_or_default(),
    ))
}

/// The picture of cell `id` comes to `want` px on the screen, the page itself not zoomed.
async fn wide(ui: &Ui<'_>, id: &str, want: f64) -> Result<bool> {
    Ok(ui
        .until(SHOWN_S, || async {
            width(ui, id)
                .await
                .map(|(w, page)| (w / want - 1.0).abs() < 0.02 && page == 1.0)
                .map_err(|e| e.to_string().into())
        })
        .await?)
}

async fn drawn(ui: &Ui<'_>, id: &str, want: Value) -> Result<bool> {
    Ok(ui
        .until(SHOWN_S, || async {
            Ok(picture(ui, id).await.ok().as_ref() == Some(&want))
        })
        .await?)
}

/// All the text of cell `id`'s view.
async fn text(ui: &Ui<'_>, id: &str) -> Result<String> {
    let t = ui.cell(id).body().eval("(b) => { const t = (n) => (n.nodeName === 'STYLE' ? '' : (n.shadowRoot ? t(n.shadowRoot) : '') + [...n.childNodes].map((c) => c.nodeType === 3 ? c.textContent : (c.nodeType === 1 ? t(c) : '')).join(' ')); return t(b); }").await?;
    Ok(t.as_str()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" "))
}

async fn says(ui: &Ui<'_>, id: &str, want: &str) -> Result<bool> {
    Ok(ui
        .until(SHOWN_S, || async {
            Ok(text(ui, id).await.is_ok_and(|t| t.contains(want)))
        })
        .await?)
}

/// What the page is in, for a check that failed.
async fn now(ui: &Ui<'_>) -> String {
    match ui.state().await {
        Ok(st) => format!(
            "mode {:?}, selected {:?}, frames {:?}, open files {:?}, cells {:?}",
            st.view_mode,
            st.selected,
            st.frames,
            st.open_files,
            st.cells
                .iter()
                .map(|c| format!("{}={}", c.id, c.display_name))
                .collect::<Vec<_>>()
        ),
        Err(e) => e.to_string(),
    }
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let folder = t.run_dir.join("team");
    std::fs::create_dir_all(folder.join("docs"))?;
    let write = |p: &str, b: &[u8]| std::fs::write(folder.join(p), b);
    write("notes.txt", b"the first line\n")?;
    write("more.txt", b"more of it\n")?;
    write("docs/plan.md", b"# The plan\n\nstep **one**\n")?;
    write("pic.png", &picture_file(40, 30, [220, 20, 20]))?;
    write("brief.pdf", pdf("0 0 1").as_bytes())?;
    t.work = folder.clone();
    let keys = t.fake_keys()?;
    let mut team = Team::new(
        &t.binary,
        &folder,
        &[("E2E_MODEL_KEY".into(), keys.model_key.clone())],
    );
    let port = fantastic_e2e::host::free_port()?;
    team.start(&cli::webui_args(port)).await?;
    // the port the team serves (the start picks another when this one was taken, #325)
    let port = team.port.unwrap_or(port);
    t.team = Some(team);
    if !page::wait_http(port, PAGE, 30.0).await {
        return Err(format!("the page is not served\n{}", tail(&t.team().log(), 800)).into());
    }
    let b = Browser::open(&t.run_dir, port, 1400, 900).await?;
    let out = checks(&Ui::new(&b.page), &folder, v).await;
    let errs = b.errors();
    v.check("the page logged no error", errs.is_empty(), errs.join("\n"));
    b.close().await;
    t.team_mut().stop().await;
    out
}

async fn checks(ui: &Ui<'_>, folder: &Path, v: &mut V) -> Result<()> {
    let write = |p: &str, b: &[u8]| std::fs::write(folder.join(p), b);
    let list = ui.agents_list();
    ui.until(30.0, || async { list.row(LEAD).present().await })
        .await?;
    let fit = ui.canvas().is_mode("fit").await?;
    list.set_files(true).await?;
    let files = ui.files();
    let want = ["docs", "notes.txt", "more.txt", "pic.png", "brief.pdf"];
    let listed = ui
        .until(30.0, || async {
            let rows = files.rows().await?;
            Ok(want.iter().all(|w| rows.iter().any(|r| r == w)))
        })
        .await?;
    v.check(
        "the page opens in fit, and the Files switch lists the folder's files",
        fit && listed,
        format!("fit {fit}, {:?}", files.rows().await?),
    );

    // a text file
    click_name(ui, "notes.txt").await?;
    let notes = shown(ui, "notes.txt").await?;
    let ok = match &notes {
        Some(id) => says(ui, id, "the first line").await?,
        None => false,
    };
    v.check(
        "a click on a text file opens it: its text fills the pane",
        ok,
        now(ui).await,
    );
    if let Some(id) = &notes {
        write("notes.txt", b"the second line\n")?;
        v.check(
            "the text changed on disk shows, with no reload",
            says(ui, id, "the second line").await?,
            text(ui, id).await?,
        );
    }

    // a picture
    click_name(ui, "pic.png").await?;
    let pic = shown(ui, "pic.png").await?;
    let ok = match &pic {
        Some(id) => drawn(ui, id, json!([40, 30, 220, 20, 20])).await?,
        None => false,
    };
    v.check(
        "a click on a picture draws it, its own size and colour",
        ok,
        now(ui).await,
    );
    if let Some(id) = &pic {
        write("pic.png", &picture_file(60, 20, [20, 60, 220]))?;
        v.check(
            "the picture changed on disk is drawn, with no reload",
            drawn(ui, id, json!([60, 20, 20, 60, 220])).await?,
            format!("{:?}", picture(ui, id).await),
        );
        std::fs::remove_file(folder.join("pic.png"))?;
        let gone = says(ui, id, "deleted").await?;
        write("pic.png", &picture_file(50, 50, [10, 200, 10]))?;
        v.check(
            "a picture removed from the disk says so, and is drawn again when it is back",
            gone && drawn(ui, id, json!([50, 50, 10, 200, 10])).await?,
            format!(
                "said deleted: {gone}; {:?}; {}",
                picture(ui, id).await,
                text(ui, id).await?
            ),
        );
    }

    // a touchpad's pinch zooms the picture, not the page
    if let Some(id) = &pic {
        let (was, _) = width(ui, id).await?;
        ui.cell(id).body().pinch(2.0).await?;
        v.check(
            "a touchpad's pinch over the picture zooms it, not the page",
            wide(ui, id, 2.0 * was).await?,
            format!(
                "{was} px wide at first, then (px, page) {:?}",
                width(ui, id).await?
            ),
        );
        write("pic.png", &picture_file(50, 50, [250, 200, 0]))?;
        let ok =
            drawn(ui, id, json!([50, 50, 250, 200, 0])).await? && wide(ui, id, 2.0 * was).await?;
        v.check(
            "the picture changed on disk is drawn at the zoom it has",
            ok,
            format!(
                "{:?}, (px, page) {:?}",
                picture(ui, id).await,
                width(ui, id).await?
            ),
        );
        ui.cell(id).body().pinch(0.25).await?;
        v.check(
            "pinched back it has the size it opened at",
            wide(ui, id, was).await?,
            format!("(px, page) {:?}", width(ui, id).await?),
        );
    }

    // a folder opens in place, its Markdown rendered
    click_name(ui, "docs").await?;
    click_name(ui, "docs/plan.md").await?;
    let md = shown(ui, "docs/plan.md").await?;
    let ok = match &md {
        Some(id) => ui.until(SHOWN_S, || async { Ok(ui.cell(id).body().eval(&format!("(b) => {{ {IN} return all(b, 'strong').map((e) => e.textContent).join() === 'one' && all(b, 'h1, h2').some((e) => e.textContent.trim() === 'The plan'); }}")).await?.as_bool() == Some(true)) }).await?,
        None => false,
    };
    v.check(
        "a folder opens in place and a click on its Markdown file shows it rendered",
        ok,
        now(ui).await,
    );

    // a PDF, drawn by the browser's own viewer: the colour of its page is on the screen
    click_name(ui, "brief.pdf").await?;
    let ok = shown(ui, "brief.pdf").await?.is_some()
        && ui
            .until(SHOWN_S, || async {
                Ok(painted(ui, [0, 0, 255]).await? > 0.02)
            })
            .await?;
    v.check(
        "a click on a PDF draws it",
        ok,
        format!(
            "{} of the page is its colour; {}",
            painted(ui, [0, 0, 255]).await?,
            now(ui).await
        ),
    );
    // Chrome gives a pinch over a PDF to its own viewer (a frame of its own) as wheel events with Ctrl
    let was = painted(ui, [0, 0, 255]).await?;
    let r = ui.canvas().pane().rect().await?.ok_or("no pane")?;
    for _ in 0..7 {
        ui.page().cdp("Input.dispatchMouseEvent", json!({"type": "mouseWheel", "x": r.x + r.w / 2.0, "y": r.y + r.h / 2.0, "deltaX": 0, "deltaY": -10, "modifiers": 2})).await?;
    }
    let ok = ui
        .until(SHOWN_S, || async {
            Ok(painted(ui, [0, 0, 255]).await? > 2.0 * was)
        })
        .await?;
    let page = ui.page().js("visualViewport.scale").await?;
    v.check(
        "a touchpad's pinch over the PDF zooms it, not the page",
        ok && page == 1.0,
        format!(
            "{was} of the page was its colour, now {}; the page {page}",
            painted(ui, [0, 0, 255]).await?
        ),
    );
    write("brief.pdf", pdf("0 1 0").as_bytes())?;
    let ok = ui
        .until(SHOWN_S, || async {
            Ok(painted(ui, [0, 255, 0]).await? > 0.02)
        })
        .await?;
    v.check(
        "the PDF changed on disk is drawn, with no reload",
        ok,
        painted(ui, [0, 255, 0]).await?.to_string(),
    );

    // a file made while the page is open
    write("late.txt", b"made later\n")?;
    let row = ui
        .until(SHOWN_S, || async { files.row("late.txt").present().await })
        .await?;
    if row {
        click_name(ui, "late.txt").await?;
    }
    let late = shown(ui, "late.txt").await?;
    let ok = match &late {
        Some(id) => says(ui, id, "made later").await?,
        None => false,
    };
    v.check(
        "a file made on disk is listed, with no reload, and opens",
        row && ok,
        format!("listed {row}; {}", now(ui).await),
    );

    // the same file again
    click_name(ui, "notes.txt").await?;
    let again = shown(ui, "notes.txt").await?;
    let views = ui
        .state()
        .await?
        .cells
        .iter()
        .filter(|c| c.display_name == "notes.txt")
        .count();
    v.check(
        "the same file clicked again shows the view it has",
        again.is_some() && again == notes && views == 1,
        format!("{views} views of it; {}", now(ui).await),
    );

    // the open button
    files.open("more.txt").await?;
    let more = shown(ui, "more.txt").await?;
    let ok = match &more {
        Some(id) => says(ui, id, "more of it").await?,
        None => false,
    };
    v.check(
        "a file's open button opens it as the click does",
        ok,
        now(ui).await,
    );

    // an agent again
    list.click(LEAD).await?;
    v.check(
        "a click on the lead shows its chat again",
        ui.chat_of(LEAD).wait_drawn(30.0).await? && ui.state().await?.frames == [LEAD.to_string()],
        now(ui).await,
    );
    Ok(())
}

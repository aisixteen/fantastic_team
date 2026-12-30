//! ui/team_views_resume (aisixteen/fantastic#1251): the task registry's, the cadencer's, the GitHub
//! connector's and the bundles registry's view each show by themselves what changed on their agent
//! while the page could not hear of it, and what changed while another agent's view was open. The
//! connection is cut and the events are dropped by base's own `browser::resume`, as in its
//! `E306_views_resume`.

use fantastic_e2e::browser::resume;
use fantastic_e2e::cdp::Page;
use fantastic_e2e::ui::Ui;
use fantastic_team_e2e::page::{self, Browser, PAGE};
use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;

fantastic_team_e2e::probe!("team_views_resume", body);

const TASKS: &str = "tasks";
const CAD: &str = "cadencer";
const GH: &str = "github";
const REG: &str = "bundles";
/// The four agents, each with what a check calls its view.
const VIEWS: [(&str, &str); 4] = [
    (TASKS, "the task registry's view"),
    (CAD, "the cadencer's view"),
    (GH, "the GitHub connector's view"),
    (REG, "the bundles registry's view"),
];

/// How long a view gets to show a change it must read by itself.
const SHOW_S: f64 = 15.0;
/// The bundle whose lines change in the registry's rules.
const KIND: &str = "worker";
/// The line the bundle gets at change n: its target and one verb the registry itself holds there.
const LINES: [(&str, &str); 4] = [
    (TASKS, "list"),
    (GH, "issue_view"),
    ("memory", "read"),
    (REG, "reflect"),
];

/// The task added at change `n`.
fn task(n: usize) -> String {
    format!("t{n}")
}

/// The cadence (s) set at change `n`.
fn cadence(n: usize) -> usize {
    60 + n
}

/// The repo the connector's list gets at change `n`.
fn repo(n: usize) -> String {
    format!("o/made-{n}")
}

/// Change `n` of agent `id` (0: what it holds before its view opens), made from outside the page
/// through the CLI's leg, each one more than the view showed before.
async fn change(on: &Team, id: &str, n: usize) -> Result<()> {
    let (took, said) = match id {
        TASKS => {
            let add = json!({"type": "add", "id": task(n), "source": format!("gh:o/r#{n}")});
            let r = on.send(TASKS, add).await;
            (r["result"]["id"] == json!(task(n)), r)
        }
        // off: a beat of its own clock would have the view read again
        CAD => {
            let set = json!({"type": "set", "enabled": false, "cadence": cadence(n)});
            let r = on.send(CAD, set).await;
            (r["result"]["cadence"] == json!(cadence(n)), r)
        }
        GH => {
            let mut f = Map::new();
            f.insert("repos".into(), json!((0..=n).map(repo).collect::<Vec<_>>()));
            (true, team::update(on, GH, f).await?)
        }
        _ => {
            let r = on.result(REG, json!({"type": "reflect"})).await;
            let mut lines = r["rules"]["lines"][KIND].clone();
            let had = lines.is_object();
            if had {
                let (target, verb) = LINES[n];
                lines[target] = team::call_line(&[verb]);
                team::merge_rules(on, &[], &[(KIND, lines)]).await?;
            }
            (had, r)
        }
    };
    if took {
        Ok(())
    } else {
        Err(format!(
            "change {n} of {id} was not taken: {}",
            cut(&said.to_string(), 600)
        )
        .into())
    }
}

/// Whether `text` holds the whole word `word`.
fn holds(text: &str, word: &str) -> bool {
    text.split_whitespace().any(|w| w == word)
}

/// Whether agent `id`'s view shows change `n`.
async fn shown(ui: &Ui<'_>, id: &str, n: usize) -> Result<bool> {
    Ok(match id {
        TASKS => {
            let rows = page::texts(ui, TASKS, "#tbl button.tr > span:first-child").await?;
            rows.contains(&task(n))
        }
        CAD => {
            let field = ui.cell(CAD).part("field.cadence").value().await?;
            field == Some(cadence(n).to_string())
        }
        // its first fact is the list of repos
        GH => holds(&page::text(ui, GH, "section[aria-label=\"Identity\"] dl.kv dd").await?, &repo(n)),
        // the last fact of the kind picked is its grants: the targets of its lines
        _ => {
            let facts = page::texts(ui, REG, ".two .col:last-child dl.kv dd").await?;
            facts.last().is_some_and(|t| holds(t, LINES[n].0))
        }
    })
}

/// What agent `id`'s view shows now (a failed check's detail).
async fn says(ui: &Ui<'_>, id: &str) -> Result<String> {
    Ok(cut(&ui.cell(id).text().await?.unwrap_or_default(), 600))
}

/// Open agent `id`'s view from the agent list (on the registry's, pick [`KIND`]); whether it shows
/// change `n`.
async fn open(ui: &Ui<'_>, id: &str, n: usize) -> Result<bool> {
    if !page::open_agent(ui, id).await? {
        return Ok(false);
    }
    if id == REG {
        let row = format!("button[aria-label=\"kind {KIND}\"]");
        ui.until(30.0, || page::click(ui, REG, &row, "")).await?;
    }
    ui.until(30.0, || shown(ui, id, n)).await
}

/// Change 1 of agent `id` lands while the page's socket is down: whether its view, left open, shows
/// it once the socket is back.
async fn reconnected(pg: &Page, on: &Team, id: &str) -> Result<bool> {
    let ui = &Ui::new(pg);
    resume::cut(pg).await?;
    change(on, id, 1).await?;
    let while_down = resume::down(pg).await?;
    let came = resume::back(pg, 60.0).await?;
    Ok(while_down && came && ui.until(SHOW_S, || shown(ui, id, 1)).await?)
}

/// Change 2 of agent `id` lands while the page hears no event: whether its view, left open, shows it
/// only once the page is told that events were dropped.
async fn told_of_dropped(pg: &Page, on: &Team, id: &str) -> Result<bool> {
    let ui = &Ui::new(pg);
    resume::deafen(pg).await?;
    change(on, id, 2).await?;
    let unseen = !ui.until(0.9, || shown(ui, id, 2)).await?;
    resume::notice(pg).await?;
    Ok(unseen && ui.until(SHOW_S, || shown(ui, id, 2)).await?)
}

/// Change 3 of agent `id` lands while `other`'s view is open in its place: whether its own view was
/// gone meanwhile, and shows the change when it is opened again.
async fn away_and_back(ui: &Ui<'_>, on: &Team, id: &str, other: &str) -> Result<bool> {
    let left = page::open_agent(ui, other).await?
        && ui
            .until(10.0, || async { Ok(!ui.cell(id).present().await?) })
            .await?;
    change(on, id, 3).await?;
    Ok(open(ui, id, 3).await? && left)
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let port = fantastic_e2e::host::free_port()?;
    cli::start(
        t,
        Start {
            args: Some(cli::webui_args(port)),
            ..Start::default()
        },
    )
    .await?;
    // the port the team serves (the start picks another when this one was taken, #325)
    let port = t.team().port.unwrap_or(port);
    if !page::wait_http(port, PAGE, 30.0).await {
        return Err(format!("the page is not served\n{}", tail(&t.team().log(), 800)).into());
    }
    let on = t.team();
    // no GitHub call leaves the machine: a closed local address
    let mut api = Map::new();
    api.insert("api_url".into(), json!("http://127.0.0.1:9/"));
    team::update(on, GH, api).await?;
    for (id, _) in VIEWS {
        change(on, id, 0).await?;
    }

    let b = Browser::open(&t.run_dir, port, 1440, 900).await?;
    let pg = &b.page;
    let ui = &Ui::new(pg);
    resume::hook(pg).await?;
    for (i, (id, view)) in VIEWS.into_iter().enumerate() {
        let opened = open(ui, id, 0).await?;
        v.check(
            format!("{view} opens from the agent list with what its agent holds"),
            opened,
            says(ui, id).await?,
        );
        let ok = reconnected(pg, on, id).await?;
        v.check(
            format!(
                "{view} shows a change made while the page's connection was down, once it is back"
            ),
            ok,
            says(ui, id).await?,
        );
        let ok = told_of_dropped(pg, on, id).await?;
        v.check(
            format!("{view} shows a change whose event the page never got, once it is told that events were dropped"),
            ok,
            says(ui, id).await?,
        );
        let (other, _) = VIEWS[(i + 1) % VIEWS.len()];
        let ok = away_and_back(ui, on, id, other).await?;
        v.check(
            format!("{view} shows a change made while another agent's view was open, once it is opened again"),
            ok,
            says(ui, id).await?,
        );
    }

    let errs = b.errors();
    v.check("the page logged no error", errs.is_empty(), errs.join("\n"));
    b.close().await;
    Ok(())
}

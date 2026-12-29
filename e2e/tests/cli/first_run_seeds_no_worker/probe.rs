//! first_run_seeds_no_worker (#192): a first run in an empty folder, by the CLI and by the app,
//! seeds the blueprint's lead and its tool agents only. No worker and no other AI agent is made
//! by default: workers are created through the registry, and another repo's github connector by
//! the lead (#414).

use fantastic_e2e::browser::host_proc::Proc as HostProc;
use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;
use std::collections::BTreeMap;
use std::process::Stdio;

fantastic_team_e2e::probe!("first_run_seeds_no_worker", body);

/// The lead's tools in the blueprint (the agents seeded under it).
const LEAD_TOOLS: [&str; 7] = [
    "bundles",
    "tasks",
    "cadencer",
    "github",
    "worker_exec",
    "worker_files",
    "github_credentials",
];

/// The checks on one first run's tree (`id -> (handler_module, parent)`) and the registry's
/// cards, each named with `how` (the CLI or the app).
fn seeded_only_the_lead_and_its_tools(
    v: &mut V,
    how: &str,
    tree: &BTreeMap<String, (String, String)>,
    cards: &[String],
) {
    let ids = || format!("{:?}", tree.keys().collect::<Vec<_>>());
    let on_cards: Vec<&String> = tree
        .iter()
        .filter(|(_, (h, _))| cards.contains(h))
        .map(|(i, _)| i)
        .collect();
    v.check(
        format!("{how}: the lead is the one agent on a team card, under the root"),
        on_cards == vec!["lead"] && tree.get("lead").is_some_and(|(_, p)| p == team::ROOT),
        format!("on cards: {on_cards:?}; tree {}", ids()),
    );
    v.check(
        format!("{how}: no agent runs the chat base (`ai_chat.tools`)"),
        !tree.values().any(|(h, _)| h == "ai_chat.tools"),
        ids(),
    );
    v.check(
        format!("{how}: one github connector is seeded (the lead makes another repo's)"),
        tree.values()
            .filter(|(h, _)| h == "team_github.tools")
            .count()
            == 1,
        ids(),
    );
    let mut under: Vec<&str> = tree
        .iter()
        .filter(|(_, (_, p))| p == "lead")
        .map(|(i, _)| i.as_str())
        .collect();
    under.sort_unstable();
    let mut want = LEAD_TOOLS.to_vec();
    want.sort_unstable();
    v.check(
        format!("{how}: under the lead sit exactly its tools, each a tool bundle"),
        under == want
            && under
                .iter()
                .all(|i| tree.get(*i).is_some_and(|(h, _)| h.ends_with(".tools"))),
        format!("under the lead: {under:?}"),
    );
}

/// The team cards the registry offers (its `reflect`'s bundle names).
async fn cards(team: &Team) -> Vec<String> {
    let reg = team.result("bundles", json!({"type": "reflect"})).await;
    reg["bundles"]
        .as_array()
        .map(|b| {
            b.iter()
                .filter_map(|x| x["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    // the CLI: `--headless` in an empty folder
    let dir = t.run_dir.join("cli");
    std::fs::create_dir_all(&dir)?;
    let mut team = Team::new(&t.binary, &dir, &[]);
    team.start_headless().await?;
    let names = cards(&team).await;
    v.check(
        "the registry offers the worker card: workers are created, not seeded",
        names.iter().any(|n| n == "worker") && names.iter().any(|n| n == "lead"),
        format!("{names:?}"),
    );
    let tree = cli::tree(&team).await;
    seeded_only_the_lead_and_its_tools(v, "CLI", &tree, &names);
    team.stop().await;

    // the app: its own first run in another empty folder, the kernel in its own process
    let app = t.binary.with_file_name("fantastic_team_app");
    if !app.is_file() {
        println!(
            "  the app half is not run: fantastic_team_app is not built next to the team binary ({})",
            app.display()
        );
        return Ok(());
    }
    let folder = t.run_dir.join("app");
    std::fs::create_dir_all(&folder)?;
    let probe = Team::new(&t.binary, &folder, &[]);
    let port = fantastic_e2e::host::free_port()?;
    let log = t.run_dir.join("app.log");
    let f = std::fs::File::create(&log)?;
    let mut cmd = tokio::process::Command::new(&app);
    cmd.args([
        "--port".to_string(),
        port.to_string(),
        "--dir".to_string(),
        folder.display().to_string(),
    ])
    .env_clear()
    .envs(probe.env.iter().map(|(a, b)| (a, b)))
    .current_dir(&t.run_dir)
    .stdin(Stdio::null())
    .stdout(f.try_clone()?)
    .stderr(f);
    let mut proc = HostProc::spawn(&mut cmd)?;
    // the app makes the team in its own process and opens its channel: a file event in the
    // channel folder (base's `channel_watch`) resumes the wait, its exit ends it, 60 s a guard
    let channel = team::channel(&folder);
    let watch = fantastic_e2e::mcp::session::channel_watch(&folder.join(".fantastic"))?;
    fantastic_e2e::fswatch::until(&watch, || proc.exited().is_some() || channel.exists(), 60.0)
        .await;
    let up = channel.exists() && probe.agent_ids().await.iter().any(|i| i == "lead");
    v.check(
        "the app's first run makes the team in an empty folder",
        up,
        tail(&fantastic_e2e::oslayer::read_lossy(&log), 800),
    );
    if up {
        let names = cards(&probe).await;
        let tree = cli::tree(&probe).await;
        seeded_only_the_lead_and_its_tools(v, "app", &tree, &names);
    }
    proc.term();
    proc.wait(30.0).await;
    proc.stop().await;
    Ok(())
}

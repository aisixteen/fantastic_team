//! bundles/app_team_create_trees: the team the app makes runs lead -> sub-lead -> worker and
//! lead -> project_lead -> worker, and each parent deletes what it created (#227).

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use fantastic_e2e::browser::host_proc::Proc as HostProc;

const TASK: &str = "Run a sub-lead and a project lead, each with a worker; delete what you created.";

fantastic_team_e2e::probe!("app_team_create_trees", body);

/// A process the probe spawns (base's group-leader guard), its combined output in a log file.
struct Proc {
    p: HostProc,
    log: PathBuf,
}

impl Proc {
    fn spawn(argv: &[String], env: &[(String, String)], cwd: &Path, log: PathBuf) -> Result<Self> {
        let f = std::fs::File::create(&log)?;
        let mut cmd = tokio::process::Command::new(&argv[0]);
        cmd.args(&argv[1..])
            .env_clear()
            .envs(env.iter().map(|(a, b)| (a, b)))
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(f.try_clone()?)
            .stderr(f);
        Ok(Self { p: HostProc::spawn(&mut cmd)?, log })
    }
    fn log(&self) -> String {
        fantastic_e2e::oslayer::read_lossy(&self.log)
    }
    /// No event: the line is in the process's log file; a short try, its exit ends the wait at
    /// once, `timeout` a failure guard.
    async fn wait_line(&mut self, needle: &str, timeout: f64) -> Option<String> {
        let end = fantastic_team_e2e::now() + timeout;
        loop {
            if let Some(l) = self.log().lines().find(|l| l.contains(needle)) {
                return Some(l.to_string());
            }
            if fantastic_team_e2e::now() >= end || self.p.exited().is_some() {
                return None;
            }
            fantastic_team_e2e::sleep(0.15).await;
        }
    }
}

/// Run the binary's `webui` once in `folder` (a [`Team`] start: on a port taken meanwhile it
/// starts again on another, #325), so the team's first run seeds the team's agents from the
/// blueprint (the CLI channel `mcp` with the shipped lines); stop the run. The CLI's key store
/// keeps its shipped mode. The port the run served is the app's.
async fn seed(probe: &mut Team, v: &mut V) -> Result<u16> {
    let port = fantastic_e2e::host::free_port()?;
    let started = probe.start(&cli::webui_args(port)).await;
    v.check("a first run seeds the directory and writes its MCP channel", started.is_ok(), format!("{started:?}\n{}", tail(&probe.log(), 600)));
    started?;
    let port = probe.port.unwrap_or(port);
    let stopped = probe.stop().await.is_some();
    v.check("the seeding run stops", stopped, tail(&probe.log(), 600));
    Ok(port)
}

async fn ids_once_up(team: &Team) -> BTreeSet<String> {
    team.agent_ids().await.into_iter().collect()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let app = t.binary.with_file_name("fantastic_team_app");
    if !app.is_file() {
        return Err(format!("SKIP: fantastic_team_app is not built next to the team binary ({})", app.display()).into());
    }
    let keys = t.fake_keys()?;
    let folder = t.run_dir.join("team");
    std::fs::create_dir_all(&folder)?;
    t.work = folder.clone();
    let env = vec![("E2E_MODEL_KEY".to_string(), keys.model_key.clone()), ("FANTASTIC_AGENTIC_RESOURCES".to_string(), "1".to_string())];
    let mut probe = Team::new(&t.binary, &folder, &env);
    let port = seed(&mut probe, v).await?;
    // the app runs the team kernel in its own process (#377): no --binary
    let argv = vec![app.display().to_string(), "--port".into(), port.to_string(), "--dir".into(), folder.display().to_string()];
    let mut proc = Proc::spawn(&argv, &probe.env, &t.run_dir, t.run_dir.join("app.log"))?;
    let result = async {
        let line = proc.wait_line("web UI at", 90.0).await;
        v.check("the app starts and prints the web UI URL", line.is_some(), tail(&proc.log(), 600));
        let want: BTreeSet<String> = ["lead", "bundles", "worker_exec"].iter().map(|s| (*s).to_string()).collect();
        // no event the probe can hold: the app makes the team in its own process; a short try
        let end = fantastic_team_e2e::now() + 30.0;
        let mut made = false;
        while fantastic_team_e2e::now() < end {
            if want.is_subset(&ids_once_up(&probe).await) {
                made = true;
                break;
            }
            fantastic_team_e2e::sleep(0.3).await;
        }
        v.check("the app made the team", made, format!("{:?}", ids_once_up(&probe).await));
        if !made {
            // no team to drive: the checks below would only read a missing kernel
            return Ok::<bool, fantastic_team_e2e::Error>(false);
        }
        v.check("the bundles registry serves the repo's bundles (compiled in; no card is written to the folder)", cli::bundles_served(&probe).await, "");
        // the person keeps the model's key the way the set-up page does
        let host = t.plug.host();
        let r_ref = format!("model/{host}");
        let mut refs = probe.agents().await.get("cli_credentials").and_then(|c| c["refs"].as_object().cloned()).unwrap_or_default();
        refs.insert(r_ref.clone(), json!({"host": host, "fields": ["api_key"]}));
        let mut f = Map::new();
        f.insert("refs".into(), Value::Object(refs));
        team::update(&probe, "cli_credentials", f).await?;
        let r = probe.send("cli_credentials", json!({"type": "set", "ref": r_ref, "fields": {"api_key": keys.model_key}})).await;
        if !team::completed(&r) {
            return Err(format!("set {r_ref}: {r}").into());
        }
        // the only change to what the app made: the lead's model and call form (it names the
        // shipped provider)
        let f = fantastic_team_e2e::setup::lead_fields(fantastic_team_e2e::scripted::MODEL);
        team::update(&probe, "lead", f).await?;
        Ok(true)
    }
    .await;
    let drive = match result {
        Ok(made) => made,
        Err(e) => {
            v.fail(format!("set-up: {e}"));
            false
        }
    };
    if drive {
        t.team = Some(probe);
        // the person fills in the shipped provider, its key on its own store under it: the
        // lead holds its line on it and hands it to its creates
        cli::add_provider(t).await?;
        let probe = t.team.take().expect("the probe's team");
        let before = cli::tree(&probe).await;
        let base = probe.runs_on(&[]).await;
        let r = probe.send("lead", json!({"type": "send", "client_id": "cli", "text": TASK})).await;
        v.check("the lead takes its task", r["status"] == "completed", r.to_string());
        t.team = Some(probe);
        let ok = cli::wait_served(t, 150.0, None).await;
        let probe = t.team.take().expect("the probe's team");
        let m = t.model().clone();
        v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
        let lanes: BTreeSet<String> = m.request_lanes().into_iter().collect();
        v.check(
            "every lane asked the model: lead and project_lead each created, each created a worker",
            ["main", "s1", "p1", "w1", "w2"].iter().all(|l| lanes.contains(*l)),
            format!("{lanes:?}"),
        );
        let after = cli::tree(&probe).await;
        let left: Vec<String> = probe.agents().await.into_keys().filter(|i| !before.contains_key(i)).collect();
        v.check("no created agent is left", left.is_empty(), format!("{left:?}"));
        let orphans: Vec<&String> = after.iter().filter(|(_, (_, p))| !p.is_empty() && !after.contains_key(p)).map(|(i, _)| i).collect();
        v.check("no orphans: every agent's parent exists", orphans.is_empty(), format!("{orphans:?}"));
        v.check("the records are the ones the app made", after == before, format!("before {:?} after {:?}", before.keys(), after.keys()));
        let running = probe.runs_on(&[]).await;
        v.check("only the app's own agents run, as before the task", running == base, format!("before {base:?} after {running:?}"));
    }
    proc.p.stop().await;
    Ok(())
}

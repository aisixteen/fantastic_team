//! bundles/app_team_spawn_trees: the team the app makes runs lead -> sub-lead -> worker and
//! lead -> project_lead -> worker, and each parent deletes what it spawned (#227).

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use fantastic_e2e::browser::host_proc::Proc as HostProc;

const TASK: &str = "Run a sub-lead and a project lead, each with a worker; delete what you spawned.";

fantastic_team_e2e::probe!("app_team_spawn_trees", body);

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

/// No event: the port is another process's; a short try until it answers 200, `timeout` a
/// failure guard.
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

/// Run the binary's `webui` once in `folder`, so the team's first run seeds the team's agents
/// from the blueprint; stop the run; make the CLI channel the test's operator; the person's key
/// mode is made as the set-up page does it, in a second run that stops too.
async fn seed(t: &TeamCtx, folder: &Path, probe: &mut Team, v: &mut V) -> Result<()> {
    let port = fantastic_e2e::host::free_port()?;
    let argv = vec![t.binary.display().to_string(), "webui".into(), "--port".into(), port.to_string()];
    let mut proc = Proc::spawn(&argv, &probe.env, folder, t.run_dir.join("seed.log"))?;
    let up = wait_http(port, "/canvas_page/file/index.html", 30.0).await;
    v.check("a first run seeds the directory", up, tail(&proc.log(), 600));
    // no event: the channel file is the team process's; a short try, 30 s a failure guard
    let end = fantastic_team_e2e::now() + 30.0;
    while fantastic_team_e2e::now() < end && !folder.join(team::ENDPOINT).exists() {
        fantastic_team_e2e::sleep(0.3).await;
    }
    v.check("the first run writes its MCP channel", folder.join(team::ENDPOINT).exists(), tail(&proc.log(), 600));
    proc.p.term();
    let stopped = proc.p.wait(30.0).await.is_some();
    v.check("the seeding run stops", stopped, tail(&proc.log(), 600));
    proc.p.stop().await;
    operator_lines(folder)?;
    probe.start_headless().await?;
    // the set-up agent's own line: its `set_key_mode` writes the credential store's record
    // (`update_agent` of `credentials`, sent as this agent from inside its handler)
    team::create(probe, json!({"id": "person_setup", "parent_id": "user", "handler_module": "setup.tools",
                               "can": {"credentials": {"update": ["backend", "file", "refs"]}}})).await?;
    let r = probe.send("person_setup", json!({"type": "set_key_mode", "mode": "plain"})).await;
    v.check("the person chose the plain key mode", r["result"]["mode"] == "plain", r.to_string());
    probe.send("kernel", json!({"type": "delete_agent", "id": "person_setup"})).await;
    v.check("the set-up run stops", probe.stop().await.is_some(), tail(&probe.log(), 600));
    Ok(())
}

/// THE TEST'S OPERATOR on a product-seeded folder, as on every fleet: the CLI channel `mcp`
/// (what `fantastic_team send` speaks on) and its cap `web` get the stock fleet's operator
/// lines, written to their records while no kernel runs (grant model v9: the channel is an
/// agent gated by its lines; the product seeds it with base's lines only). A fleet line
/// replaces the record's line on the same target: a target holds one level.
fn operator_lines(folder: &Path) -> Result<()> {
    let fleet = fantastic_team_e2e::e2e_dir().join("fleets").join("stock");
    for rel in ["agents/user/agents/web/agent.yaml", "agents/user/agents/web/agents/mcp/agent.yaml"] {
        let lines: Value = serde_yaml::from_str(&std::fs::read_to_string(fleet.join(rel))?)?;
        let path = folder.join(".fantastic").join(rel);
        let mut rec: Value = serde_yaml::from_str(&std::fs::read_to_string(&path)?)?;
        let can = rec
            .as_object_mut()
            .ok_or_else(|| format!("{}: not a record", path.display()))?
            .entry("can")
            .or_insert_with(|| json!({}));
        for (target, level) in lines["can"].as_object().into_iter().flatten() {
            can[target.as_str()] = level.clone();
        }
        std::fs::write(&path, serde_yaml::to_string(&rec)?)?;
    }
    Ok(())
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
    seed(t, &folder, &mut probe, v).await?;
    let port = fantastic_e2e::host::free_port()?;
    let argv = vec![app.display().to_string(), "--binary".into(), t.binary.display().to_string(), "--port".into(), port.to_string(), "--dir".into(), folder.display().to_string()];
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
        let mut refs = probe.agents().await.get("credentials").and_then(|c| c["refs"].as_object().cloned()).unwrap_or_default();
        refs.insert(r_ref.clone(), json!({"host": host, "fields": ["api_key"]}));
        let mut f = Map::new();
        f.insert("refs".into(), Value::Object(refs));
        team::update(&probe, "credentials", f).await?;
        let r = probe.send("credentials", json!({"type": "set", "ref": r_ref, "fields": {"api_key": keys.model_key}})).await;
        if !team::completed(&r) {
            return Err(format!("set {r_ref}: {r}").into());
        }
        // the only change to what the app made: a provider on the plug under the lead, the lead names it
        let mut f = Map::new();
        f.insert("provider_id".into(), json!(PROVIDER));
        f.insert("model".into(), json!(fantastic_team_e2e::scripted::MODEL));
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
        // the person's provider beside the lead, under `user`: its key read (`credentials get`)
        // is capped by its ancestors, and the lead holds no line on the stock `credentials`
        // tree (blueprint); the lead's line on the provider is the one it hands its spawns
        cli::add_provider(t, "user").await?;
        let probe = t.team.take().expect("the probe's team");
        let before = cli::tree(&probe).await;
        let base = probe.result("bundles", json!({"type": "get_count"})).await;
        let r = probe.send("lead", json!({"type": "send", "text": TASK})).await;
        v.check("the lead takes its task", r["status"] == "completed", r.to_string());
        t.team = Some(probe);
        let ok = cli::wait_served(t, 150.0, None).await;
        let probe = t.team.take().expect("the probe's team");
        let m = t.model().clone();
        v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
        let lanes: BTreeSet<String> = m.request_lanes().into_iter().collect();
        v.check(
            "every lane asked the model: lead and project_lead each spawned, each spawned a worker",
            ["main", "s1", "p1", "w1", "w2"].iter().all(|l| lanes.contains(*l)),
            format!("{lanes:?}"),
        );
        let after = cli::tree(&probe).await;
        let left: Vec<String> = probe.agents().await.into_keys().filter(|i| !before.contains_key(i)).collect();
        v.check("no spawned agent is left", left.is_empty(), format!("{left:?}"));
        let orphans: Vec<&String> = after.iter().filter(|(_, (_, p))| !p.is_empty() && !after.contains_key(p)).map(|(i, _)| i).collect();
        v.check("no orphans: every agent's parent exists", orphans.is_empty(), format!("{orphans:?}"));
        v.check("the records are the ones the app made", after == before, format!("before {:?} after {:?}", before.keys(), after.keys()));
        let count = probe.result("bundles", json!({"type": "get_count"})).await;
        v.check("the registry counts only the app's own agents, as before the task", count == base, format!("before {base} after {count}"));
    }
    proc.p.stop().await;
    Ok(())
}

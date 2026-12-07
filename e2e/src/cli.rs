//! THE CLI GROUP'S SHARED STEPS: one fixture, fantastic's own start on a fleet laid as record
//! files, the provider, the waits, the checks a script's run shares.
//!
//! THE FIXTURE is a local git repo with one failing test: `test_calc.py` checks `adder.add`
//! and `muler.mul`, and both are wrong. SOLVED means the test passes AND the fix is committed
//! (the test is run on a checkout of HEAD, and the work tree is clean). The two bugs live in two
//! files, so two workers can each fix one. (The fixture is the scenario's data: the agents run
//! it with the exec agent; the harness only runs it to judge the outcome.)

use crate::check::V;
use crate::ctx::{split_knobs, Plug, TeamCtx};
use crate::scripted::Scripted;
use crate::team::{self, Team};
use crate::Result;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const FILES: [(&str, &str); 3] = [
    ("adder.py", "def add(a, b):\n    return a - b\n"),
    ("muler.py", "def mul(a, b):\n    return a + b\n"),
    ("test_calc.py", "from adder import add\nfrom muler import mul\n\nassert add(2, 3) == 5, 'add is wrong'\nassert mul(2, 3) == 6, 'mul is wrong'\nprint('ok')\n"),
];
const IDENT: [&str; 4] = [
    "-c",
    "user.name=Fixture",
    "-c",
    "user.email=fixture@example.invalid",
];

pub const LEAD: &str = "lead";
pub const EXEC: &str = "worker_exec";
pub const SCHEDULER: &str = "scheduler.tools";
pub const PROVIDER: &str = "provider";
pub const PROVIDER_STORE: &str = "provider_store";
pub const CHAT: &str = "ai_chat.tools";
/// `models`: a chat asks its provider which model it will run before its first request (the
/// call form it is taught follows the model).
pub const PROVIDER_VERBS: [&str; 3] = ["complete", "watch", "models"];

/// `git <args>` in `repo` with the fixture's identity: `(ok, stdout, stderr)`.
#[must_use]
pub fn git(repo: &Path, args: &[&str]) -> (bool, String, String) {
    match Command::new("git")
        .args(IDENT)
        .args(args)
        .current_dir(repo)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
    {
        Ok(o) => (
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).to_string(),
            String::from_utf8_lossy(&o.stderr).to_string(),
        ),
        Err(e) => (false, String::new(), e.to_string()),
    }
}

/// [`git`], failing on a non-zero exit.
///
/// # Errors
/// git fails.
pub fn git_ok(repo: &Path, args: &[&str]) -> Result<String> {
    let (ok, out, err) = git(repo, args);
    if !ok {
        return Err(format!("git {}: {err}", args.join(" ")).into());
    }
    Ok(out)
}

/// The failing repo at `dir/repo`, one commit on `main`.
///
/// # Errors
/// git fails.
pub fn make_fixture(dir: &Path) -> Result<PathBuf> {
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo)?;
    git_ok(&repo, &["init", "-q", "-b", "main"])?;
    for (name, text) in FILES {
        std::fs::write(repo.join(name), text)?;
    }
    git_ok(&repo, &["add", "-A"])?;
    git_ok(&repo, &["commit", "-q", "-m", "calc with two bugs"])?;
    Ok(repo)
}

fn test_passes(path: &Path) -> bool {
    Command::new("python3")
        .arg("test_calc.py")
        .current_dir(path)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("ok"))
}

/// (solved, why not): the test fails on the start commit, passes on HEAD, the fix is a commit,
/// and the work tree is clean.
#[must_use]
pub fn solved(repo: &Path) -> (bool, String) {
    let log: Vec<String> = git(repo, &["log", "--format=%H"])
        .1
        .split_whitespace()
        .map(str::to_string)
        .collect();
    if log.len() < 2 {
        return (false, format!("no fix commit: {} commit(s)", log.len()));
    }
    let status = git(repo, &["status", "--porcelain"]).1.trim().to_string();
    if !status.is_empty() {
        return (false, format!("the work tree is not clean: {status:?}"));
    }
    let Ok(tmp) = fantastic_e2e::oslayer::mkdtemp("team-e2e-solved-") else {
        return (false, "no temp dir".into());
    };
    let mut out = (true, String::new());
    for (rev, want) in [(log[log.len() - 1].clone(), false), (log[0].clone(), true)] {
        let d = tmp.join(&rev[..8]);
        let _ = std::fs::create_dir_all(&d);
        let ok = Command::new("sh")
            .arg("-c")
            .arg(format!("git archive {rev} | tar -x -C '{}'", d.display()))
            .current_dir(repo)
            .status()
            .is_ok_and(|s| s.success());
        if !ok || test_passes(&d) != want {
            out = (
                false,
                format!(
                    "the test {} on {}",
                    if want { "fails" } else { "passes" },
                    &rev[..8]
                ),
            );
            break;
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    out
}

// ---- the start --------------------------------------------------------------------------

/// What [`start`] takes beyond the context.
#[derive(Default, Clone)]
pub struct Start {
    /// fantastic's words (default `--headless`).
    pub args: Option<Vec<String>>,
    /// `FANTASTIC_AGENTIC_RESOURCES=1`: the bundles registry.
    pub registry: bool,
    /// A sub folder of the run folder (a test that starts twice).
    pub sub: Option<String>,
    /// More variables for the kernel.
    pub env: Vec<(String, String)>,
    /// Bundle folders copied to `.fantastic/bundles/`.
    pub bundles: Vec<PathBuf>,
    /// The `test.yaml` key naming the fleet (`fleet`, `fleet_<name>`).
    pub fleet: Option<String>,
}

/// THE CHECK-INS paragraph a lead's record carries on a model test (a script follows no prompt).
pub const CHECK_INS: &str = "Check-ins: before your first spawn or message to an agent, make your own scheduler with \
`send → kernel_state: {\"type\": \"create_agent\", \"handler_module\": \"scheduler.tools\", \"parent_id\": \"YOUR_ID\", \"can\": {\"$parent\": {\"call\": [\"send\"]}}}` (YOUR_ID is your own id; the `id` in the reply is SCHEDULER) and schedule your check-in on it with \
`send → SCHEDULER: {\"type\": \"schedule\", \"target\": \"YOUR_ID\", \"payload\": {\"type\": \"send\", \"text\": \"[check-in agents] check your agents\"}, \"interval_seconds\": 120}`; \
start every schedule's text with `[check-in <name>]` so you know what ticked, and change an interval when the pace changes (`unschedule`, then `schedule`). \
On each check-in look at every agent you started: one that loops or is stuck you halt (`stop`) and report `task failed: <agent>: <why>` to your parent. \
Stuck is: NOT generating (its `status`) and no new row since your last check-in, two check-ins in a row; the same step or error over and over is looping. \
An agent that is generating is busy, never stuck. Keep the check-ins until your task is complete: unscheduling every schedule (`unschedule`) is your very last call, \
after every other step and wait, right before you end; the scheduler agent stays. \
Never end your run while an agent you started is still working; its report or your next check-in wakes you. To wait, end your pass with the `done` call; never start a timer or sleep job to wait.";

/// Leads get [`CHECK_INS`] on a model test, unless `E2E_CHECK_INS=0`.
#[must_use]
pub fn check_ins_on(t: &TeamCtx) -> bool {
    t.costs() == "gpu" && crate::env("E2E_CHECK_INS").as_deref() != Some("0")
}

/// The workers' model (`E2E_WORKER_MODEL`), or none: every agent runs the lead's own.
#[must_use]
pub fn worker_model() -> Option<String> {
    crate::env("E2E_WORKER_MODEL")
}

/// The test dir of the cli test `name`.
#[must_use]
pub fn cli_test(name: &str) -> PathBuf {
    crate::e2e_dir().join("tests").join("cli").join(name)
}

/// The bundles of a cli test (`<bundle>/bundle.yaml` each): its gpu twin reads the same.
#[must_use]
pub fn bundles_dir(name: &str) -> PathBuf {
    cli_test(name).join("bundles")
}

/// The bundles of a spawn scenario: the shared worker cards, then the scenario's own.
#[must_use]
pub fn spawn_bundles(name: &str) -> Vec<PathBuf> {
    let own = bundles_dir(name);
    let mut v = vec![cli_test("spawn_bundles")];
    if own.is_dir() {
        v.push(own);
    }
    v
}

/// Copy the bundle folders into `.fantastic/bundles/`; without check-ins a sub-lead bundle's
/// check-ins paragraph goes.
///
/// # Errors
/// A copy that fails.
pub fn lay_bundles(t: &TeamCtx, srcs: &[PathBuf]) -> Result<Vec<String>> {
    let dst = t.work.join(".fantastic").join("bundles");
    let mut names = Vec::new();
    for src in srcs {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(src)?
            .flatten()
            .map(|e| e.path())
            .collect();
        entries.sort();
        for e in entries {
            let name = e
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            fantastic_e2e::oslayer::copy_tree(&e, &dst.join(&name))?;
            if !check_ins_on(t) {
                let y = dst.join(&name).join("bundle.yaml");
                if let Ok(text) = std::fs::read_to_string(&y) {
                    std::fs::write(&y, text.replace(&format!("\n\n    {CHECK_INS}"), ""))?;
                }
            }
            names.push(name);
        }
    }
    Ok(names)
}

/// Lay the fleet the test's `key` names into `t.work`'s `.fantastic/`: the layers of
/// `e2e/fleets/` (a `{{provider_shape}}` in a name filled), then the test's own folder
/// `<key>/`. Returns the ids laid; none when the test has no `key`.
///
/// # Errors
/// A missing layer or mark.
pub fn lay_test_fleet(t: &TeamCtx, key: &str) -> Result<Vec<String>> {
    let names = team::fill_text(&t.key(key), &t.vars)?;
    let names: Vec<&str> = names.split_whitespace().collect();
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let mut vars = t.vars.clone();
    vars.insert("work".into(), t.work.display().to_string());
    vars.insert(
        "check_ins".into(),
        if check_ins_on(t) {
            json!(CHECK_INS).to_string()
        } else {
            "\"\"".into()
        },
    );
    let fleets = crate::e2e_dir().join("fleets");
    let layers: Vec<PathBuf> = names.iter().map(|n| fleets.join(n)).collect();
    let own = t.dir.join(key);
    team::lay_fleet(
        &t.work,
        &layers,
        &vars,
        own.is_dir().then_some(own.as_path()),
    )
}

/// Start the team binary as fantastic's CLI in the run folder (or its `sub`), on the fleet its
/// `test.yaml` names: the layers' record files are laid before the first start, and every agent
/// laid must be loaded after it. Sets `t.team`, `t.repo` (the fixture), `t.work`.
///
/// # Errors
/// A fleet that does not lay, a team that does not start, a laid record not loaded.
pub async fn start(t: &mut TeamCtx, s: Start) -> Result<()> {
    let keys = t.fake_keys()?;
    let mut env: Vec<(String, String)> = vec![("E2E_MODEL_KEY".into(), keys.model_key.clone())];
    env.extend(s.env.iter().cloned());
    if s.registry {
        env.push(("FANTASTIC_AGENTIC_RESOURCES".into(), "1".into()));
    }
    t.work = match &s.sub {
        Some(sub) => t.run_dir.join(sub),
        None => t.run_dir.clone(),
    };
    std::fs::create_dir_all(&t.work)?;
    // a `git` an agent runs outside the fixture repo stops at the run folder
    env.push((
        "GIT_CEILING_DIRECTORIES".into(),
        t.work.parent().unwrap_or(&t.work).display().to_string(),
    ));
    t.repo = make_fixture(&t.work)?;
    std::fs::create_dir_all(t.work.join("sandbox"))?;
    if !s.bundles.is_empty() {
        lay_bundles(t, &s.bundles)?;
    }
    let laid = lay_test_fleet(t, s.fleet.as_deref().unwrap_or("fleet"))?;
    let mut team = Team::new(&t.binary, &t.work, &env);
    let default = t
        .plug
        .ai_record()
        .get("model")
        .and_then(Value::as_str)
        .map(str::to_string);
    if laid.iter().any(|i| i == PROVIDER) {
        team.plant_default = default;
    }
    let mut args = s.args.clone().unwrap_or_else(|| vec!["--headless".into()]);
    if let Some(port) = crate::env("E2E_WEBUI_PORT") {
        if args == ["--headless"] {
            args = vec!["webui".into(), "--port".into(), port.clone()];
            println!("WEBUI {} http://127.0.0.1:{port}/", t.name);
        }
    }
    team.start(&args).await?;
    let have = team.agents().await;
    let missing: Vec<&String> = laid.iter().filter(|i| !have.contains_key(*i)).collect();
    if !missing.is_empty() {
        let e = format!(
            "the kernel did not load these laid records: {missing:?}\n{}",
            crate::tail(&team.log(), 2000)
        );
        t.team = Some(team);
        return Err(e.into());
    }
    t.team = Some(team);
    if let Plug::Real(r) = &t.plug {
        r.watch(t.team());
    }
    Ok(())
}

// ---- the provider -----------------------------------------------------------------------

/// PRESEED the provider's memory store with its default model, from above: `dump` the store,
/// put the `setting` row under `<guid>|provider`, `inject`.
///
/// # Errors
/// The inject failed.
pub async fn plant_provider_default(team: &Team, model: &str) -> Result<()> {
    let guid = team.guid().await?;
    let owner = format!("{guid}|{PROVIDER}");
    let dump = team.send(PROVIDER_STORE, json!({"type": "dump"})).await;
    let mut rows: Vec<Value> = dump["result"]["rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|x| !(x["owner"] == owner.as_str() && x["row"]["kind"] == "setting"))
        .collect();
    rows.push(json!({"owner": owner, "row": {"id": 1, "kind": "setting", "name": "default_model", "value": model}}));
    let refs = dump["result"]["fold_refs"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let done = team
        .send(
            PROVIDER_STORE,
            json!({"type": "inject", "tables": {"rows": rows, "fold_refs": refs}}),
        )
        .await;
    if done["result"].get("error").is_some() || done["status"] != "completed" {
        return Err(format!("plant the provider's default: {done}").into());
    }
    Ok(())
}

/// The `credentials` an AI of this plug carries, or none for a keyless server.
#[must_use]
pub fn model_credentials(t: &TeamCtx) -> Option<Value> {
    t.plug
        .keyed()
        .then(|| json!({"store": "credentials", "ref": format!("model/{}", t.plug.host())}))
}

/// Make the provider under `parent` (once), its own store under it (the default model planted
/// there), and give every chat that exists its line on it.
///
/// # Errors
/// A create or update the kernel refused.
pub async fn add_provider(t: &mut TeamCtx, parent: &str) -> Result<()> {
    let have = t.team().agents().await;
    if have.contains_key(PROVIDER) {
        return Ok(());
    }
    let (mut rec, _) = split_knobs(&t.plug.ai_record());
    let default = rec
        .remove("model")
        .and_then(|m| m.as_str().map(str::to_string));
    let mut models: Vec<String> = Vec::new();
    for m in [default.clone(), worker_model()].into_iter().flatten() {
        if !models.contains(&m) {
            models.push(m);
        }
    }
    rec.insert("id".into(), json!(PROVIDER));
    rec.insert("parent_id".into(), json!(parent));
    rec.insert("models".into(), json!(models));
    rec.insert("memory_store_id".into(), json!(PROVIDER_STORE));
    if let Some(c) = model_credentials(t) {
        rec.insert("credentials".into(), c);
        rec.insert("can".into(), json!({"credentials": {"call": ["get"]}}));
    }
    team::create(t.team(), Value::Object(rec)).await?;
    team::create(
        t.team(),
        json!({"id": PROVIDER_STORE, "parent_id": PROVIDER, "handler_module": "ram_store.tools"}),
    )
    .await?;
    if let Some(m) = default {
        plant_provider_default(t.team(), &m).await?;
        t.team_mut().plant_default = Some(m);
    }
    for (id, a) in &have {
        if a["handler_module"] == CHAT || a["provider_id"] == PROVIDER {
            let mut l = Map::new();
            l.insert(PROVIDER.into(), team::call_line(&PROVIDER_VERBS));
            team::merge_can(t.team(), id, l).await?;
        }
    }
    Ok(())
}

/// One AI agent: an AI chat under `parent` with the fixed id `id`, completing through the
/// team's provider on the plug's model. `grants` are its lines beyond the shared `memory`
/// store and the provider (target → verbs, `*` for every verb). Returns `id`.
///
/// # Errors
/// A create the kernel refused.
pub async fn make_agent(
    t: &mut TeamCtx,
    id: &str,
    parent: &str,
    grants: &[(&str, &[&str])],
) -> Result<String> {
    let mut can = Map::new();
    can.insert("memory".into(), json!({"call": ["append", "read", "copy", "search"]}));
    can.insert(PROVIDER.into(), team::call_line(&PROVIDER_VERBS));
    for (target, verbs) in grants {
        can.insert((*target).to_string(), team::call_line(verbs));
    }
    let mut rec = json!({"id": id, "parent_id": parent, "handler_module": CHAT, "provider_id": PROVIDER, "model": t.plug.model_name(), "memory_store_id": "memory", "can": can});
    if let Some(m) = rec.as_object_mut() {
        m.extend(split_knobs(&t.plug.ai_record()).1);
    }
    team::create(t.team(), rec).await?;
    if !t.team().agents().await.contains_key(PROVIDER) {
        add_provider(t, id).await?;
    }
    Ok(id.to_string())
}

// ---- the record set ---------------------------------------------------------------------

/// Every agent's id with its handler.
pub async fn ids(team: &Team) -> BTreeMap<String, String> {
    team.agents()
        .await
        .into_iter()
        .map(|(i, a)| (i, a["handler_module"].as_str().unwrap_or("").to_string()))
        .collect()
}

/// The record set with its shape: id → (handler, parent).
pub async fn tree(team: &Team) -> BTreeMap<String, (String, String)> {
    team.agents()
        .await
        .into_iter()
        .map(|(i, a)| {
            (
                i,
                (
                    a["handler_module"].as_str().unwrap_or("").to_string(),
                    a["parent_id"].as_str().unwrap_or("").to_string(),
                ),
            )
        })
        .collect()
}

/// The scheduler agents made during the run (not in `before`).
pub async fn new_schedulers(team: &Team, before: &BTreeSet<String>) -> BTreeSet<String> {
    team.agents()
        .await
        .into_iter()
        .filter(|(i, a)| a["handler_module"] == SCHEDULER && !before.contains(i))
        .map(|(i, _)| i)
        .collect()
}

/// `after` without the scheduler agents made during the run (a lead's scheduler may stay).
pub async fn without_new_schedulers<T: Clone>(
    team: &Team,
    after: &BTreeMap<String, T>,
    before: &BTreeSet<String>,
) -> BTreeMap<String, T> {
    let new = new_schedulers(team, before).await;
    after
        .iter()
        .filter(|(k, _)| !new.contains(*k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// The schedules still set, as `<scheduler>:<schedule id>`.
pub async fn schedules_left(team: &Team) -> Vec<String> {
    let mut left = Vec::new();
    for (i, a) in team.agents().await {
        if a["handler_module"] != SCHEDULER {
            continue;
        }
        let got = team.send_t(&i, json!({"type": "list"}), 60.0).await;
        for s in got["result"]["schedules"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let sid = if s["id"].is_null() {
                s["schedule_id"].clone()
            } else {
                s["id"].clone()
            };
            left.push(format!(
                "{i}:{}",
                sid.as_str().map_or_else(|| sid.to_string(), str::to_string)
            ));
        }
    }
    left
}

/// lead id → how many scheduler agents it has.
pub async fn schedulers_per_lead(team: &Team) -> BTreeMap<String, usize> {
    let mut per = BTreeMap::new();
    for a in team.agents().await.values() {
        if a["handler_module"] == SCHEDULER {
            *per.entry(a["parent_id"].as_str().unwrap_or("").to_string())
                .or_insert(0) += 1;
        }
    }
    per
}

/// Each scripted lead (its lane) made its own scheduler, a tick reached it, no schedule is
/// left, at most one scheduler per lead, and no model request carries a `sleep` timer.
pub async fn check_ins_played(t: &TeamCtx, v: &mut V, lanes: &[&str]) {
    let m = t.model();
    let got = m.check_in_lanes();
    v.check(
        format!(
            "a check-in from its own scheduler reached each lead ({})",
            lanes.join(", ")
        ),
        lanes.iter().all(|l| got.contains(*l)),
        format!(
            "lanes with a check-in: {got:?}, {} requests",
            m.check_in_turns()
        ),
    );
    let left = schedules_left(t.team()).await;
    v.check(
        "no schedule is left (a scheduler agent may stay)",
        left.is_empty(),
        format!("{left:?}"),
    );
    let per = schedulers_per_lead(t.team()).await;
    v.check(
        "no more than one scheduler per lead",
        per.values().all(|n| *n <= 1),
        format!("{per:?}"),
    );
    static R: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let r = R.get_or_init(|| {
        Regex::new(r#""command":\s*"sleep"|sleep [1-9]\d*(?:[^\d.]|$)"#)
            .expect("a valid pattern")
    });
    let timer: Vec<String> = m
        .raw_bodies()
        .iter()
        .filter(|b| r.is_match(b))
        .map(|b| crate::cut(b, 80))
        .collect();
    v.check(
        "no sleep job was started to wait",
        timer.is_empty(),
        format!("{:?}", &timer[..timer.len().min(2)]),
    );
}

/// A worker's report to its parent: a plain `send`.
#[must_use]
pub fn report_call(text: &str, parent: &str) -> Value {
    json!({"target": parent, "type": "send", "args": {"text": text}})
}

/// Each report reached the AI parent (`lane`) as a message it asked the model with, and the
/// script was served whole.
pub fn reports_reached(t: &TeamCtx, v: &mut V, texts: &[&str], lane: &str) {
    let m = t.model();
    let asked: Vec<String> = m
        .raw_bodies()
        .into_iter()
        .zip(m.request_lanes())
        .filter(|(_, l)| l == lane)
        .map(|(b, _)| b)
        .collect();
    let missing: Vec<&&str> = texts
        .iter()
        .filter(|x| !asked.iter().any(|b| b.contains(**x)))
        .collect();
    v.check(
        format!("each report (a plain send) reached its parent and gave it a turn ({lane})"),
        missing.is_empty() && m.consumed(),
        format!("not seen by {lane}: {missing:?}"),
    );
}

/// Wait until the scripted model has played `upto` turns (default: every turn), on the plug's
/// events (`wait_s` is a failure guard); then let the last reply settle.
pub async fn wait_served(t: &TeamCtx, wait_s: f64, upto: Option<usize>) -> bool {
    let m = t.model();
    let want = upto.unwrap_or_else(|| m.turn_count());
    m.until(|m| m.served() >= want, wait_s).await;
    settle(t, 0.8, 2.0).await;
    m.served() >= want
}

/// The last turn's reply is routed after the last request. First the plug's event that every
/// reply is sent (none in flight); then the team acts on it, and no event says the team is
/// done acting: the end of activity is the absence of one, so a `quiet` window (at most `cap`
/// seconds) in which the plug took no request (its events end the window at once) and the
/// team's log grew no more.
pub async fn settle(t: &TeamCtx, quiet: f64, cap: f64) {
    let m = t.model();
    let end = crate::now() + cap;
    m.until(|m| m.in_flight() == 0, cap).await;
    let log = |t: &TeamCtx| t.team.as_ref().map_or(0, |x| x.log().len());
    loop {
        let left = end - crate::now();
        if left <= 0.0 {
            return;
        }
        let (asked, grown) = (m.raw_bodies().len(), log(t));
        let moved = m
            .until(|m| m.raw_bodies().len() != asked, quiet.min(left))
            .await;
        if !moved && log(t) == grown {
            return;
        }
    }
}

/// Every row of an agent's history, page by page.
pub async fn history_rows(team: &Team, agent: &str) -> Vec<Value> {
    let mut rows = Vec::new();
    let mut after: Option<Value> = None;
    loop {
        let mut p = json!({"type": "history"});
        if let Some(a) = &after {
            p["after"] = a.clone();
        }
        let res = team.send_t(agent, p, 60.0).await;
        rows.extend(
            res["result"]["rows"]
                .as_array()
                .cloned()
                .unwrap_or_default(),
        );
        match &res["result"]["next"] {
            Value::Null => return rows,
            Value::Bool(false) => return rows,
            Value::String(s) if s.is_empty() => return rows,
            n => after = Some(n.clone()),
        }
    }
}

/// Send the lead (`lead`, default `t.lead`) its message and wait until the scripted model has
/// played `upto` turns (default: every turn).
pub async fn hand_over(
    t: &TeamCtx,
    text: &str,
    wait_s: f64,
    lead: Option<&str>,
    upto: Option<usize>,
) -> bool {
    let r = t
        .team()
        .send(
            lead.unwrap_or(&t.lead),
            json!({"type": "send", "text": text}),
        )
        .await;
    if r["status"] != "completed" {
        println!("  hand_over: {}", crate::cut(&r.to_string(), 400));
        return false;
    }
    wait_served(t, wait_s, upto).await
}

/// The first of the scripted model's request bodies that holds `needle` (with `notices`, the
/// notices it answered outside its script too), on the plug's events (`timeout` is a failure
/// guard).
pub async fn wait_model_body(
    m: &Scripted,
    needle: &str,
    timeout: f64,
    notices: bool,
) -> Option<String> {
    let find = |m: &Scripted| {
        let mut all = m.raw_bodies();
        if notices {
            all.extend(m.notice_bodies());
        }
        all.into_iter().find(|b| b.contains(needle))
    };
    m.until(|m| find(m).is_some(), timeout).await;
    find(m)
}

/// Wait until the scripted model's served count has not moved for `quiet` seconds (or `limit`
/// passes); the count. A new request ends a window at once (the plug's event); that none
/// comes has no event of its own, hence the window.
pub async fn wait_model_quiet(m: &Scripted, quiet: f64, limit: f64) -> usize {
    let end = crate::now() + limit;
    loop {
        let left = end - crate::now();
        if left <= 0.0 {
            break;
        }
        let s = m.served();
        if !m.until(|m| m.served() != s, quiet.min(left)).await {
            break;
        }
    }
    m.served()
}

// ---- the stock team of the older tests --------------------------------------------------

/// The repo's bundles (`crates/team/bundles/`).
#[must_use]
pub fn repo_bundles() -> PathBuf {
    crate::repo().join("crates").join("team").join("bundles")
}

/// What [`boot`] takes.
#[derive(Default, Clone)]
pub struct Boot {
    /// The product's own seed (`webui --port` on a never-used folder): no fleet.
    pub seeded: bool,
    /// Copy the repo's bundles first and turn the registry on.
    pub cards: bool,
}

/// Start the stock team (fantastic's CLI in the run folder, on the fleet its `test.yaml`
/// names, laid as record files before the first start; the folders its tools use made first)
/// with the fake keys in ITS environment only. Returns the keys.
///
/// # Errors
/// As [`start`].
pub async fn boot(t: &mut TeamCtx, b: Boot) -> Result<crate::ctx::Keys> {
    let keys = t.fake_keys()?;
    let mut env: Vec<(String, String)> = vec![
        ("E2E_MODEL_KEY".into(), keys.model_key.clone()),
        ("E2E_APP_ID".into(), keys.app_id.clone()),
        ("E2E_APP_PEM".into(), keys.pem.clone()),
    ];
    let fleet = !t.key("fleet").is_empty();
    if fleet == b.seeded {
        return Err("a test names a `fleet:` or is `seeded`, never both and never neither".into());
    }
    if b.cards {
        env.push(("FANTASTIC_AGENTIC_RESOURCES".into(), "1".into()));
    }
    t.work = t.run_dir.clone();
    let mut laid = Vec::new();
    if fleet {
        for d in ["work/wt", "work/tasks", "sandbox/home"] {
            std::fs::create_dir_all(t.work.join(d))?;
        }
        if b.cards {
            let dst = t.work.join(".fantastic").join("bundles");
            fantastic_e2e::oslayer::copy_tree(&repo_bundles(), &dst)?;
        }
        laid = lay_test_fleet(t, "fleet")?;
    }
    let mut team = Team::new(&t.binary, &t.work, &env);
    if laid.iter().any(|i| i == PROVIDER) {
        team.plant_default = t
            .plug
            .ai_record()
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_string);
    }
    team.start_headless().await?;
    let have = team.agents().await;
    let missing: Vec<&String> = laid.iter().filter(|i| !have.contains_key(*i)).collect();
    let log = team.log();
    t.team = Some(team);
    if !missing.is_empty() {
        return Err(format!(
            "the kernel did not load these laid records: {missing:?}\n{}",
            crate::tail(&log, 2000)
        )
        .into());
    }
    t.lead = LEAD.into();
    Ok(keys)
}

/// Does the filtered `reflect {bundles: "all"}` on `user` list every one of the repo's bundles?
pub async fn bundles_served(team: &Team) -> bool {
    let r = team.send("user", json!({"type": "reflect", "bundles": "all", "tree": "none"})).await;
    let mut names: Vec<String> = r["result"]["bundles"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|b| b["name"].as_str().map(str::to_string))
        .collect();
    names.sort();
    let mut want: Vec<String> = std::fs::read_dir(repo_bundles())
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default();
    want.sort();
    want.iter().all(|w| names.contains(w))
}

/// The registry's spawned tree rooted at a `project_lead` (what the cadencer digests, in
/// bundles mode). Grant model v9: a spawn makes a child OF ITS ASKER, so the operator's own
/// spawn would put the project lead under the operator's leg, where the card's create line (on
/// the main lead, one level up) is no line of its; the operator makes the agent of the card
/// where the lead's spawn would, under the lead, with the lines a spawn gives (the card's,
/// `$parent` send, its provider's and the team's store's). The registry counts every agent of a
/// spawnable bundle. Returns `{id, bundle, provider, model}` as a spawn does.
///
/// # Errors
/// A step the kernel refused, or a card that does not read.
pub async fn spawn_project_lead(t: &mut TeamCtx) -> Result<Value> {
    add_provider(t, LEAD).await?;
    let card: Value = serde_yaml::from_str(&std::fs::read_to_string(
        repo_bundles().join("project_lead").join("bundle.yaml"),
    )?)?;
    let mut can = card["record"]["can"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    can.entry("$parent").or_insert(json!({"call": ["send"]}));
    can.entry(PROVIDER)
        .or_insert(team::call_line(&PROVIDER_VERBS));
    can.entry("memory")
        .or_insert(json!({"call": ["append", "read", "copy", "search"]}));
    let id = format!("project_lead_{}", fantastic_e2e::fixtures::token_hex(3));
    let model = t.vars["model_name"].clone();
    team::create(
        t.team(),
        json!({"id": id, "parent_id": LEAD, "handler_module": "project_lead", "provider_id": PROVIDER, "model": model,
               "memory_store_id": "memory", "can": can}),
    )
    .await?;
    Ok(json!({"id": id, "bundle": "project_lead", "provider": PROVIDER, "model": model}))
}

/// `json.dumps(obj, sort_keys=True)[:600]`.
#[must_use]
pub fn dump(v: &Value) -> String {
    crate::cut(&fantastic_e2e::value::sorted_json(v), 600)
}

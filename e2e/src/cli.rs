//! THE CLI GROUP'S SHARED STEPS: one fixture, the team's own start on its shipped tree and the
//! test's case set up by calls ([`crate::setup`]), the provider, the waits, the checks a
//! script's run shares.
//!
//! THE FIXTURE is a local git repo with one failing test: `test_calc.py` checks `adder.add`
//! and `muler.mul`, and both are wrong. SOLVED means the test passes AND the fix is committed
//! (the test is run on a checkout of HEAD, and the work tree is clean). The two bugs live in two
//! files, so two workers can each fix one. (The fixture is the scenario's data: the agents run
//! it with the exec agent; the harness only runs it to judge the outcome.)

use crate::check::V;
use crate::ctx::{Plug, TeamCtx};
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
/// The shipped lead's bundle (an AI chat with the lead's directive and lines).
pub const LEAD_BUNDLE: &str = "lead";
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
/// and the work tree is clean. Both commits are checked out in a scratch folder of `t`'s run.
#[must_use]
pub fn solved(t: &TeamCtx, repo: &Path) -> (bool, String) {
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
    let tmp = match t.scratch("solved") {
        Ok(d) => d,
        Err(e) => return (false, format!("no scratch folder: {e}")),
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
    /// The `test.yaml` key naming the setup steps (`setup`, `setup_<name>`).
    pub setup: Option<String>,
    /// Fields laid over seeded records before the start that runs the test (id, fields).
    pub records: Vec<(String, Map<String, Value>)>,
}

/// THE CHECK-INS paragraph a lead's record carries on a model test (a script follows no prompt).
pub const CHECK_INS: &str = "Check-ins: each task you take, before its first create or message to an agent, has your check-in scheduled: make your own scheduler once with \
`send` `bundles` the verb `create` with `bundle` `scheduler.tools` (YOUR_ID is your own id; the `id` in its `[bundles create done]` message is SCHEDULER: schedule once that message came) and schedule your check-in on it with\n\
{\"name\":\"send\",\"arguments\":{\"routing\":{\"target_id\":\"SCHEDULER\"},\"payload\":{\"type\":\"schedule\",\"target\":\"YOUR_ID\",\"payload\":{\"type\":\"send\",\"text\":\"[check-in agents] check your agents. If the status is unchanged since your last check-in, do nothing.\",\"client_id\":\"YOUR_ID\"},\"interval_seconds\":120}}}\n\
Start every schedule's text with `[check-in <name>]` so you know what ticked, and change an interval when the pace changes (`unschedule`, then `schedule`). \
On each check-in look at every agent under you (one you started or one made for you): one that loops or is stuck you halt (`stop`) and report `task failed: <agent>: <why>` to your parent. \
Stuck is: NOT generating (its `status`) and no new row since your last check-in, two check-ins in a row; the same step or error over and over is looping. \
An agent that is generating is busy, never stuck. Keep the check-ins until your task is complete: unscheduling every schedule (`unschedule`) is your very last call, \
after every other step and wait, right before you end; the scheduler agent stays. \
Never end your run while an agent under you is still working; its report or your next check-in wakes you. To wait, end your pass with the `done` call; never start a timer or sleep job to wait.";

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

/// The bundles of a create scenario: the shared worker cards, then the scenario's own.
#[must_use]
pub fn create_bundles(name: &str) -> Vec<PathBuf> {
    let own = bundles_dir(name);
    let mut v = vec![cli_test("create_bundles")];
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

/// The start words that serve the web UI on `port`.
#[must_use]
pub fn webui_args(port: u16) -> Vec<String> {
    vec!["webui".into(), "--port".into(), port.to_string()]
}

/// The team's start words: `given`, else `--headless`; a headless start serves the web UI on
/// `webui` when it is some ([`webui_args`]).
#[must_use]
pub fn start_args(given: Option<&[String]>, webui: Option<u16>) -> Vec<String> {
    let args = given.map_or_else(|| vec!["--headless".to_string()], <[String]>::to_vec);
    match webui {
        Some(port) if args == ["--headless"] => webui_args(port),
        _ => args,
    }
}

/// Start the team binary as fantastic's CLI in the run folder (or its `sub`), on its shipped
/// tree (its own first-run seed), then set the test's case up by the calls its `test.yaml`
/// names ([`crate::setup::run`]). Sets `t.team`, `t.repo` (the fixture), `t.work`.
///
/// # Errors
/// A team that does not start, a setup call the team refused.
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
    let mut team = Team::new(&t.binary, &t.work, &env);
    // `E2E_WEBUI` (set, not empty): a headless start serves the web UI instead, on a port
    // chosen here per run, so parallel scenarios never share one
    let webui = match crate::env("E2E_WEBUI") {
        Some(_) => Some(fantastic_e2e::host::free_port()?),
        None => None,
    };
    let args = start_args(s.args.as_deref(), webui);
    let own_webui = webui.is_some_and(|p| args == webui_args(p));
    team.start(&args).await?;
    if let Some(port) = team.port.filter(|_| own_webui) {
        println!("WEBUI {} http://127.0.0.1:{port}/", t.name);
    }
    // a person's own bundle is a folder they write into the team's `bundles/`, and a record
    // they edit before the start (the provider's bundle, a test's field) is on disk: the
    // kernel reads both at its start only, so the first run seeds, stops, and starts again
    let mut records = s.records.clone();
    records.extend(plug_kind(t, &team));
    if !s.bundles.is_empty() || !records.is_empty() {
        team.stop().await;
        t.team = Some(team);
        lay_bundles(t, &s.bundles)?;
        let mut team = t.team.take().ok_or("no team")?;
        for (id, fields) in &records {
            team.lay_record(id, fields)?;
        }
        // the words of the first start: its port is the one the team took (#325)
        let args = team.args.clone();
        team.start(&args).await?;
        t.team = Some(team);
    } else {
        t.team = Some(team);
    }
    crate::setup::run(t, s.setup.as_deref().unwrap_or("setup")).await?;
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

/// The shipped provider's bundle when the run's plug is another kind: a record the person
/// edits before the start (`handler_module` is no field an update writes).
fn plug_kind(t: &TeamCtx, team: &Team) -> Option<(String, Map<String, Value>)> {
    let want = t.plug.ai_record().get("handler_module").cloned()?;
    let shipped = team
        .disk_records()
        .get(PROVIDER)
        .map(|r| r["handler_module"].clone());
    (shipped.as_ref() != Some(&want)).then(|| {
        let mut m = Map::new();
        m.insert("handler_module".into(), want);
        (PROVIDER.to_string(), m)
    })
}

/// The provider's own key store (under it: it reads it by position).
pub const PROVIDER_KEYS: &str = "provider_keys";

/// The `credentials` (its store and ref) an AI of this plug carries, or none for a keyless server.
#[must_use]
pub fn model_credentials(t: &TeamCtx) -> Option<Value> {
    t.plug
        .keyed()
        .then(|| json!({"store": PROVIDER_KEYS, "ref": format!("model/{}", t.plug.host())}))
}

/// Fill in the shipped provider (an update: it ships unconfigured, its settings store under
/// it) on the run's plug, with its key store under it (an env ref, the run's model key by
/// name) and the default model planted in its store. The lead holds the shipped line on it
/// and hands it to the chats it creates.
///
/// # Errors
/// The provider is not on the plug's bundle (laid before the start), or the kernel refused a
/// call.
pub async fn add_provider(t: &mut TeamCtx) -> Result<()> {
    let have = t.team().agents().await;
    if have
        .get(PROVIDER)
        .is_some_and(|a| a["endpoint"].as_str().is_some_and(|e| !e.is_empty()))
    {
        return Ok(());
    }
    // the plug's provider fields, split as base splits them: the request knobs are the
    // provider's (fantastic#632), a chat's own fields (`call_form`, fantastic#1149) are not
    let (mut rec, _) = fantastic_e2e::ai::connect::split_record(&t.plug.ai_record(), &Map::new());
    let kind = rec.remove("handler_module");
    let shipped = have.get(PROVIDER).map(|a| a["handler_module"].clone());
    if kind != shipped {
        return Err(format!(
            "the provider's bundle {shipped:?} is not the plug's {kind:?}: lay it before the start"
        )
        .into());
    }
    let default = rec
        .remove("model")
        .and_then(|m| m.as_str().map(str::to_string));
    let mut models: Vec<String> = Vec::new();
    for m in [default.clone(), worker_model()].into_iter().flatten() {
        if !models.contains(&m) {
            models.push(m);
        }
    }
    rec.insert("models".into(), json!(models));
    let creds = model_credentials(t);
    if let Some(c) = &creds {
        let host = t.plug.host();
        team::create(
            t.team(),
            json!({"id": PROVIDER_KEYS, "parent_id": PROVIDER, "handler_module": "credential_store.tools",
                   "backend": "env",
                   "refs": {format!("model/{host}"): {"host": host, "env": {"api_key": "E2E_MODEL_KEY"}}}}),
        )
        .await?;
        rec.insert("credentials".into(), c.clone());
    }
    team::update(t.team(), PROVIDER, rec).await?;
    if let Some(m) = default {
        plant_provider_default(t.team(), &m).await?;
        t.team_mut().plant_default = Some(m);
    }
    Ok(())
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
        Regex::new(r#""command":\s*"sleep"|sleep [1-9]\d*(?:[^\d.]|$)"#).expect("a valid pattern")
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
            json!({"type": "send", "client_id": "cli", "text": text}),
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
    /// Turn the registry on (the repo's bundles are compiled in).
    pub cards: bool,
}

/// Start the team (fantastic's CLI in the run folder, on its shipped tree; the folders its tools
/// use made first) with the fake keys in ITS environment only, then set the test's case up by
/// the calls its `test.yaml` names. Returns the keys.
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
    if b.cards {
        env.push(("FANTASTIC_AGENTIC_RESOURCES".into(), "1".into()));
    }
    t.work = t.run_dir.clone();
    for d in ["work/wt", "work/tasks", "sandbox/home"] {
        std::fs::create_dir_all(t.work.join(d))?;
    }
    // the repo's cards are compiled into the binary (`cards` turns the registry on)
    let mut team = Team::new(&t.binary, &t.work, &env);
    team.start_headless().await?;
    if let Some((id, fields)) = plug_kind(t, &team) {
        team.stop().await;
        team.lay_record(&id, &fields)?;
        team.start_headless().await?;
    }
    t.team = Some(team);
    crate::setup::run(t, "setup").await?;
    if let Plug::Real(r) = &t.plug {
        r.watch(t.team());
    }
    t.lead = LEAD.into();
    Ok(keys)
}

/// Does the bundles registry's `reflect` list every one of the repo's bundles?
pub async fn bundles_served(team: &Team) -> bool {
    let r = team.send("bundles", json!({"type": "reflect"})).await;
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

/// The registry's created tree rooted at a `project_lead` (what the cadencer digests, in
/// bundles mode): the shipped lead creates it through the registry, on its own lines (the test's
/// script opens with that turn and the lead's `done`). Returns `{id, bundle, provider, model}`
/// of the agent the registry made, from who runs on `project_lead` (the root's reflect).
///
/// # Errors
/// The lead's turns were not played.
pub async fn create_project_lead(t: &mut TeamCtx) -> Result<Value> {
    let upto = t.model().served() + 2;
    if !hand_over(t, "Start a project lead.", 60.0, None, Some(upto)).await {
        return Err(format!(
            "the lead did not create the project lead: served {}",
            t.model().served()
        )
        .into());
    }
    let id = t
        .team()
        .runs_on(&["project_lead"])
        .await
        .into_iter()
        .next()
        .unwrap_or_default();
    let rec = t
        .team()
        .agents()
        .await
        .get(&id)
        .cloned()
        .unwrap_or(Value::Null);
    Ok(
        json!({"id": id, "bundle": "project_lead", "provider": rec["provider_id"], "model": rec["model"]}),
    )
}

/// `json.dumps(obj, sort_keys=True)[:600]`.
#[must_use]
pub fn dump(v: &Value) -> String {
    crate::cut(&fantastic_e2e::value::sorted_json(v), 600)
}

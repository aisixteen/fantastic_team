//! THE TEAM BINARY as fantastic's command line, in a run folder (fantastic has no `--dir`: it
//! works in the folder it is started in): `--headless` by default, `webui --port N` for the web.
//!
//! Everything it is told goes through the kernel's local MCP channel ([`channel`]), the
//! way `fantastic_team send` speaks it, as the `mcp` leg — base's
//! [`fantastic_e2e::mcp::session::call_settled`]: the `send` tool's ACK, then the call's settle
//! (everything async, #795). A test starts on the shipped tree (the team's own first-run seed)
//! and sets its case up by calls ([`crate::setup`]).

use crate::Result;
use fantastic_e2e::mcp::client::exit_code;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;

/// The kernel's local MCP channel for the run folder `dir` (base's address of it).
#[must_use]
pub fn channel(dir: &Path) -> PathBuf {
    fantastic_e2e::mcp::session::channel(&dir.join(".fantastic"), "mcp.sock")
}
/// fantastic's root agent.
pub const ROOT: &str = "kernel_state";

/// `{{mark}}` → its value; a mark with no value is an error.
///
/// # Errors
/// A mark the variables do not hold.
pub fn fill_text(text: &str, vars: &BTreeMap<String, String>) -> Result<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| Regex::new(r"\{\{(\w+)\}\}").expect("a valid pattern"));
    let mut missing = Vec::new();
    let out = r
        .replace_all(text, |c: &regex::Captures<'_>| match vars.get(&c[1]) {
            Some(v) => v.clone(),
            None => {
                missing.push(c[1].to_string());
                String::new()
            }
        })
        .into_owned();
    if !missing.is_empty() {
        return Err(format!("no value for the marks {missing:?}").into());
    }
    Ok(out)
}

/// `(agent, verb)` of every `[n] <agent> call <verb>` line the team printed.
#[must_use]
pub fn log_calls(log: &str) -> Vec<(String, String)> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| Regex::new(r"\[\d+\] (\w+) call (\w+)").expect("a valid pattern"));
    r.captures_iter(log)
        .map(|c| (c[1].to_string(), c[2].to_string()))
        .collect()
}

/// True when `wanted` is a subsequence of `seen`.
#[must_use]
pub fn in_order(seen: &[(String, String)], wanted: &[(&str, &str)]) -> bool {
    let mut it = seen.iter();
    wanted
        .iter()
        .all(|(a, v)| it.any(|(x, y)| x == a && y == v))
}

/// The team's temp folder for the run folder `dir`: beside it (`<dir>.tmp`), not in it, as
/// the log is: the run folder is the files root.
#[must_use]
pub fn tmp_path(dir: &Path) -> PathBuf {
    PathBuf::from(format!(
        "{}.tmp",
        dir.display().to_string().trim_end_matches('/')
    ))
}

/// The page a team's web UI serves (base's canvas page).
pub const PAGE: &str = "/canvas_page/file/index.html";

/// How many ports a start tries before it gives up (each taken before the team bound it).
const PORT_TRIES: usize = 5;

/// How one start went.
enum Started {
    Up,
    /// The web UI's port was taken before the team bound it.
    PortTaken(u16),
}

/// The `--port` of start words.
#[must_use]
pub fn port_of(args: &[String]) -> Option<u16> {
    args.iter()
        .position(|a| a == "--port")
        .and_then(|i| args.get(i + 1))
        .and_then(|p| p.parse().ok())
}

/// Start words with their `--port` set to `port`.
#[must_use]
pub fn with_port(args: &[String], port: u16) -> Vec<String> {
    let mut out = args.to_vec();
    if let Some(i) = out.iter().position(|a| a == "--port") {
        if let Some(v) = out.get_mut(i + 1) {
            *v = port.to_string();
        }
    }
    out
}

/// Does the kernel log say the web host could not bind `port` (`webapp <id> :<port> serve
/// failed: …`, fantastic-web's line)?
#[must_use]
pub fn serve_failed(kernel_log: &str, port: u16) -> bool {
    let at = format!(" :{port} serve failed");
    kernel_log
        .lines()
        .any(|l| l.starts_with("webapp ") && l.contains(&at))
}

/// One started team.
pub struct Team {
    pub bin: PathBuf,
    pub dir: PathBuf,
    pub env: Vec<(String, String)>,
    /// Beside the run folder, not in it: the run folder is the files root.
    pub log_path: PathBuf,
    child: Option<tokio::process::Child>,
    /// The web UI port of the last start that had one.
    pub port: Option<u16>,
    /// The words of the last start (its `--port` the one the team serves).
    pub args: Vec<String>,
    /// A RAM provider store starts empty: every start plants this default model again.
    pub plant_default: Option<String>,
}

impl Team {
    /// A team of `bin` in `dir`, with the run's minimal environment and `extra`.
    #[must_use]
    pub fn new(bin: &Path, dir: &Path, extra: &[(String, String)]) -> Self {
        let home = dir.join("home");
        let _ = std::fs::create_dir_all(&home);
        let tmp = tmp_path(dir);
        let _ = std::fs::create_dir_all(&tmp);
        let mut env: Vec<(String, String)> = vec![
            ("PATH".into(), crate::path_var()),
            ("HOME".into(), home.display().to_string()),
            ("TMPDIR".into(), tmp.display().to_string()),
            ("LANG".into(), "C.UTF-8".into()),
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ("GIT_TERMINAL_PROMPT".into(), "0".into()),
        ];
        // the local channels' folder: the kernel picks `XDG_RUNTIME_DIR`, else `TMPDIR`, as
        // this harness does; the team's `TMPDIR` is the run's own, so the folder this harness
        // reads is named to the kernel as `XDG_RUNTIME_DIR`
        #[cfg(unix)]
        if let Some(base) = fantastic_e2e::mcp::session::channel_folder().parent() {
            env.push(("XDG_RUNTIME_DIR".into(), base.display().to_string()));
        }
        for (k, v) in extra {
            env.retain(|(x, _)| x != k);
            env.push((k.clone(), v.clone()));
        }
        let log_path = PathBuf::from(format!(
            "{}.team.log",
            dir.display().to_string().trim_end_matches('/')
        ));
        Self {
            bin: bin.to_path_buf(),
            dir: dir.to_path_buf(),
            env,
            log_path,
            child: None,
            port: None,
            args: Vec::new(),
            plant_default: None,
        }
    }

    /// The state folder (`.fantastic`).
    #[must_use]
    pub fn state(&self) -> PathBuf {
        self.dir.join(".fantastic")
    }

    /// Start with fantastic's own words (`--headless`, `webui --port N`, …) and wait for the
    /// channel file; with a `--port`, also for the web UI on it.
    ///
    /// A PORT TAKEN MEANWHILE (#325): a port from [`fantastic_e2e::host::free_port`] is free
    /// when picked and released before the team binds it, so another process may take it
    /// first. The team then serves no web UI (its kernel log says `serve failed` for that
    /// port) and goes on; the start stops it and starts again on a newly picked port, a few
    /// times. [`Team::port`] and [`Team::args`] name the port the team serves.
    ///
    /// # Errors
    /// An early exit, no channel file in time, or every port tried was taken.
    pub async fn start(&mut self, args: &[String]) -> Result<()> {
        let mut args = args.to_vec();
        for _ in 0..PORT_TRIES {
            match self.start_once(&args).await? {
                Started::Up => return Ok(()),
                Started::PortTaken(port) => {
                    println!("  team: port {port} was taken before the team bound it; starting on another");
                    self.stop().await;
                    let fresh = fantastic_e2e::host::free_port()?;
                    args = with_port(&args, fresh);
                }
            }
        }
        Err(format!(
            "the team's web UI found its port taken {PORT_TRIES} times:\n{}",
            crate::tail(&self.kernel_log(), 2000)
        )
        .into())
    }

    /// One start on `args`: up, or the web's port was taken (its kernel log says so).
    async fn start_once(&mut self, args: &[String]) -> Result<Started> {
        self.args = args.to_vec();
        self.port = port_of(args);
        // a channel left by a stopped run is stale: the kernel's bind replaces it, so the wait
        // below reads a fresh one only
        let ep = channel(&self.dir);
        let _ = std::fs::remove_file(&ep);
        // the kernel log of an earlier start may name this port; only lines after it count
        let seen = self.kernel_log().len();
        let log = std::fs::File::create(&self.log_path)?;
        let child = tokio::process::Command::new(&self.bin)
            .args(args)
            .env_clear()
            .envs(self.env.iter().map(|(a, b)| (a, b)))
            .current_dir(&self.dir)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .kill_on_drop(true)
            .spawn()?;
        self.child = Some(child);
        // no event: the channel and the web's port are the team process's (base's
        // `mcp::wait_for` reads the channel the same way); a short try, its exit ends the wait
        // at once, 60 s a failure guard
        let end = crate::now() + 60.0;
        let mut channel_up = false;
        while crate::now() < end {
            if let Some(st) = self
                .child
                .as_mut()
                .and_then(|c| c.try_wait().ok().flatten())
            {
                return Err(format!(
                    "team binary exited early ({st}):\n{}",
                    crate::tail(&self.log(), 3000)
                )
                .into());
            }
            if !channel_up && ep.exists() {
                channel_up = true;
                if let Some(m) = self.plant_default.clone() {
                    crate::cli::plant_provider_default(self, &m).await?;
                }
            }
            if channel_up {
                let Some(port) = self.port else {
                    return Ok(Started::Up);
                };
                let since = self
                    .kernel_log()
                    .get(seen..)
                    .unwrap_or_default()
                    .to_string();
                if serve_failed(&since, port) {
                    return Ok(Started::PortTaken(port));
                }
                if fantastic_e2e::http::request(port, "GET", PAGE, &[], b"", std::time::Duration::from_secs(3))
                    .await
                    .is_ok_and(|r| r.status == 200)
                    // the page answered: from this team unless its own bind failed meanwhile
                    && !serve_failed(self.kernel_log().get(seen..).unwrap_or_default(), port)
                {
                    return Ok(Started::Up);
                }
            }
            crate::sleep(0.2).await;
        }
        Err(format!(
            "team binary opened no MCP channel ({}){} in 60s:\n{}",
            ep.display(),
            self.port
                .map(|p| format!(" or served no web UI on {p}"))
                .unwrap_or_default(),
            crate::tail(&self.log(), 3000)
        )
        .into())
    }

    /// The kernel's own log (`.fantastic/cli/kernel.log`): a headless kernel writes its
    /// warnings there, a web bind that failed among them.
    #[must_use]
    pub fn kernel_log(&self) -> String {
        fantastic_e2e::oslayer::read_lossy(&self.state().join("cli").join("kernel.log"))
    }

    /// The headless start.
    ///
    /// # Errors
    /// As [`Team::start`].
    pub async fn start_headless(&mut self) -> Result<()> {
        self.start(&["--headless".to_string()]).await
    }

    /// The kernel's instance guid (the address of its agents to a peer, `<guid>|<agent>`, and
    /// the owner prefix of its store rows): the root's record keeps it; no agent's reflect
    /// shows it.
    ///
    /// # Errors
    /// No guid on the root record in 30 s.
    pub async fn guid(&self) -> Result<String> {
        // no event: the root record is the team process's file; a short try until it holds one
        let end = crate::now() + 30.0;
        loop {
            let g = std::fs::read_to_string(self.state().join("agent.yaml"))
                .ok()
                .and_then(|t| serde_yaml::from_str::<Value>(&t).ok())
                .and_then(|v| v["guid"].as_str().map(str::to_string));
            if let Some(g) = g {
                return Ok(g);
            }
            if crate::now() > end {
                return Err("the kernel's root record names no guid".into());
            }
            crate::sleep(0.2).await;
        }
    }

    /// Is the process still running?
    pub fn running(&mut self) -> bool {
        self.child
            .as_mut()
            .is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }

    /// The pid of the running team.
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().and_then(tokio::process::Child::id)
    }

    /// ONE call: its settled row `{pid, status, result}` — `{status: failed, result: {error}}`
    /// when it was not accepted or never settled.
    pub async fn send_t(&self, target: &str, payload: Value, timeout: f64) -> Value {
        let row =
            fantastic_e2e::mcp::session::call_settled(&self.state(), target, payload, timeout)
                .await;
        if row.get("error").is_some() && row.get("result").is_none() {
            return json!({"status": "failed", "result": {"error": row["error"]}});
        }
        row
    }

    /// [`Team::send_t`] with the default bound (120 s).
    pub async fn send(&self, target: &str, payload: Value) -> Value {
        self.send_t(target, payload, 120.0).await
    }

    /// A call's `result` (`{}` when none).
    pub async fn result(&self, target: &str, payload: Value) -> Value {
        let r = self.send(target, payload).await;
        if r["result"].is_object() || r["result"].is_array() {
            r["result"].clone()
        } else {
            json!({})
        }
    }

    /// Several calls on ONE session of the channel, in order: each one's settled row.
    pub async fn calls(&self, items: Vec<(String, Value)>, timeout: f64) -> Vec<Value> {
        use fantastic_e2e::mcp::session::Session;
        let fail = |e: String| json!({"status": "failed", "result": {"error": e}});
        let mut s = match Session::open(&self.state(), timeout).await {
            Ok(s) => s,
            Err(e) => return items.iter().map(|_| fail(e.to_string())).collect(),
        };
        let mut out = Vec::new();
        for (target, payload) in items {
            let row = async {
                let ack = s
                    .send(json!([{"target": target, "payload": payload}]), "send")
                    .await?;
                if ack["status"] != "accepted" {
                    return Ok::<Value, crate::Error>(fail(
                        ack["error"]
                            .as_str()
                            .map_or_else(|| ack.to_string(), str::to_string),
                    ));
                }
                let p = s.settle(ack["pid"].as_i64().unwrap_or(-1)).await?;
                Ok(p["data"]["outcomes"]
                    .as_array()
                    .and_then(|r| r.first())
                    .cloned()
                    .unwrap_or_else(|| fail(p.to_string())))
            }
            .await
            .unwrap_or_else(|e| fail(e.to_string()));
            out.push(row);
        }
        out
    }

    /// Every agent's id under the root (the root's `reflect`, its flat id index, paged).
    pub async fn agent_ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        let mut next: Option<Value> = None;
        for _ in 0..100 {
            let mut p = json!({"type": "reflect", "tree": "ids"});
            if let Some(n) = &next {
                p["next"] = n.clone();
            }
            let r = self.send("kernel", p).await;
            let tree = &r["result"]["tree"];
            match tree {
                Value::Array(a) => ids.extend(a.iter().filter_map(|x| {
                    x.as_str()
                        .map(str::to_string)
                        .or_else(|| x["id"].as_str().map(str::to_string))
                })),
                other => {
                    println!(
                        "  the root's id index answered: {}",
                        crate::cut(&r.to_string(), 600)
                    );
                    let _ = other;
                    break;
                }
            }
            match &r["result"]["next"] {
                Value::Null | Value::Bool(false) => break,
                n => next = Some(n.clone()),
            }
        }
        ids
    }

    /// Who runs on `bundles` (empty: on every card the registry `bundles` reflects):
    /// the root's `reflect {tree: "ids", handler_modules}` (base's read; the registry has no
    /// verb for it), sorted.
    pub async fn runs_on(&self, bundles: &[&str]) -> Vec<String> {
        let names: Vec<Value> = if bundles.is_empty() {
            // the registry's cards, by name
            self.result("bundles", json!({"type": "reflect"})).await["bundles"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|c| c["name"].clone())
                .collect()
        } else {
            bundles.iter().map(|b| json!(b)).collect()
        };
        let r = self
            .result(
                "kernel",
                json!({"type": "reflect", "tree": "ids", "handler_modules": names}),
            )
            .await;
        let mut ids: Vec<String> = r["tree"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect();
        ids.sort();
        ids
    }

    /// THE PRE-START HOOK: lay `fields` over the record `id` keeps on disk, while the team is
    /// stopped between its first seed and its next start (the kernel reads it at that start).
    ///
    /// # Errors
    /// No record of `id` on disk, or one that does not read or write.
    pub fn lay_record(&self, id: &str, fields: &Map<String, Value>) -> Result<()> {
        for p in fantastic_e2e::oslayer::walk(&self.state().join("agents")) {
            if p.file_name().is_none_or(|n| n != "agent.yaml") {
                continue;
            }
            let text = std::fs::read_to_string(&p)?;
            let mut rec: Value = serde_yaml::from_str(&text)?;
            let named = rec["id"].as_str().map(str::to_string).or_else(|| {
                p.parent()
                    .and_then(Path::file_name)
                    .map(|n| n.to_string_lossy().to_string())
            });
            if named.as_deref() != Some(id) {
                continue;
            }
            if let Some(m) = rec.as_object_mut() {
                for (k, v) in fields {
                    m.insert(k.clone(), v.clone());
                }
            }
            std::fs::write(&p, serde_yaml::to_string(&rec)?)?;
            return Ok(());
        }
        Err(format!("lay a record: no agent {id} on disk").into())
    }

    /// The records the kernel keeps on disk (`.fantastic/agents/**/agent.yaml`), by id, each
    /// with its `parent_id` (the folder that holds it, when the file names none).
    #[must_use]
    pub fn disk_records(&self) -> BTreeMap<String, Value> {
        let state = self.state();
        let root_id = std::fs::read_to_string(state.join("agent.yaml"))
            .ok()
            .and_then(|t| serde_yaml::from_str::<Value>(&t).ok())
            .and_then(|v| v["id"].as_str().map(str::to_string))
            .unwrap_or_else(|| ROOT.to_string());
        let mut out = BTreeMap::new();
        for p in fantastic_e2e::oslayer::walk(&state.join("agents")) {
            if p.file_name().is_none_or(|n| n != "agent.yaml") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&p) else {
                continue;
            };
            let Ok(mut rec) = serde_yaml::from_str::<Value>(&text) else {
                continue;
            };
            let dir = p.parent().unwrap_or(&state);
            let id = rec["id"].as_str().map_or_else(
                || {
                    dir.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default()
                },
                str::to_string,
            );
            // `<parent>/agents/<id>/agent.yaml`: the parent is two folders up, or the root
            let parent = dir
                .parent()
                .and_then(Path::parent)
                .filter(|g| *g != state)
                .and_then(|g| g.file_name())
                .map_or_else(|| root_id.clone(), |n| n.to_string_lossy().to_string());
            if let Some(m) = rec.as_object_mut() {
                m.entry("parent_id").or_insert(json!(parent));
                out.insert(id, Value::Object(m.clone()));
            }
        }
        out
    }

    /// Every live agent's record, by id: the root's id index says who is live; each record is
    /// the agent's own `reflect` (the operator holds a line on every agent: it sees every
    /// record key) over its file on disk (the keys a bundle's own reflect leaves out).
    pub async fn agents(&self) -> BTreeMap<String, Value> {
        let ids = self.agent_ids().await;
        let items = ids
            .iter()
            .map(|i| (i.clone(), json!({"type": "reflect", "tree": "none"})))
            .collect();
        let rows = self.calls(items, 120.0).await;
        let disk = self.disk_records();
        ids.into_iter()
            .zip(rows)
            .map(|(i, r)| {
                let mut rec = disk
                    .get(&i)
                    .and_then(|d| d.as_object().cloned())
                    .unwrap_or_default();
                if r["status"] == "completed" && r["result"].get("error").is_none() {
                    if let Some(live) = r["result"].as_object() {
                        for (k, v) in live {
                            rec.insert(k.clone(), v.clone());
                        }
                    }
                }
                rec.entry("id").or_insert(json!(i));
                (i, Value::Object(rec))
            })
            .collect()
    }

    /// SIGTERM, wait for the drain; kill only if it will not go. The exit code (a signal as
    /// its negative number).
    pub async fn stop(&mut self) -> Option<i32> {
        let mut child = self.child.take()?;
        if let Ok(Some(st)) = child.try_wait() {
            return Some(exit_code(st));
        }
        if let Some(pid) = child.id() {
            fantastic_e2e::oslayer::stop_one(pid);
        }
        match tokio::time::timeout(std::time::Duration::from_secs(30), child.wait()).await {
            Ok(Ok(st)) => Some(exit_code(st)),
            _ => {
                let _ = child.kill().await;
                child.wait().await.ok().map(exit_code)
            }
        }
    }

    /// SIGKILL, no drain (a preemptible host gone at once, team #450): the exit code (the
    /// signal as its negative number).
    pub async fn kill(&mut self) -> Option<i32> {
        let mut child = self.child.take()?;
        if let Ok(Some(st)) = child.try_wait() {
            return Some(exit_code(st));
        }
        let _ = child.kill().await;
        child.wait().await.ok().map(exit_code)
    }

    /// What the team printed so far.
    #[must_use]
    pub fn log(&self) -> String {
        fantastic_e2e::oslayer::read_lossy(&self.log_path)
    }
}

// ---- agent records with fantastic's own verbs ------------------------------------------------

/// Did a settled row complete with no error in its result?
#[must_use]
pub fn completed(r: &Value) -> bool {
    r["status"] == "completed" && r["result"].get("error").is_none()
}

/// `create_agent` on the root; its result.
///
/// # Errors
/// The kernel refused it.
pub async fn create(team: &Team, payload: Value) -> Result<Value> {
    let mut p = payload.as_object().cloned().unwrap_or_default();
    p.insert("type".into(), json!("create_agent"));
    let id = p.get("id").cloned().unwrap_or(Value::Null);
    let r = team.send("kernel", Value::Object(p)).await;
    if !completed(&r) {
        return Err(format!("create_agent {id}: {r}").into());
    }
    Ok(r["result"].clone())
}

/// `update_agent` of `agent` with `fields`.
///
/// # Errors
/// The kernel refused it.
pub async fn update(team: &Team, agent: &str, fields: Map<String, Value>) -> Result<Value> {
    let mut p = fields;
    p.insert("type".into(), json!("update_agent"));
    p.insert("id".into(), json!(agent));
    let r = team.send("kernel", Value::Object(p)).await;
    if !completed(&r) {
        return Err(format!("update_agent {agent}: {r}").into());
    }
    Ok(r)
}

/// Add `lines` (target → line) to `agent`'s `can`, keeping the lines it has (`update_agent`
/// replaces a whole map).
///
/// # Errors
/// The kernel refused it.
pub async fn merge_can(team: &Team, agent: &str, lines: Map<String, Value>) -> Result<Value> {
    let have = team.agents().await;
    let mut cur = have
        .get(agent)
        .and_then(|a| a["can"].as_object().cloned())
        .unwrap_or_default();
    for (k, v) in lines {
        cur.insert(k, v);
    }
    let mut f = Map::new();
    f.insert("can".into(), Value::Object(cur));
    update(team, agent, f).await
}

/// Add to the registry's rules (`bundles`' `rules`, which `update_agent` replaces whole):
/// `create` bundles each asker bundle may start, and `lines` by child bundle (its create line
/// covers any bundle).
///
/// # Errors
/// The kernel refused it.
pub async fn merge_rules(
    team: &Team,
    create: &[(&str, &[&str])],
    lines: &[(&str, Value)],
) -> Result<Value> {
    let have = team.agents().await;
    let mut rules = have
        .get("bundles")
        .map(|a| a["rules"].clone())
        .unwrap_or(Value::Null);
    if !rules.is_object() {
        rules = json!({"create": {}, "lines": {}});
    }
    for (asker, kinds) in create {
        let list = rules["create"][*asker]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut list: Vec<Value> = list;
        for k in *kinds {
            if !list.iter().any(|v| v == k) {
                list.push(json!(k));
            }
        }
        rules["create"][*asker] = Value::Array(list);
    }
    for (bundle, l) in lines {
        rules["lines"][*bundle] = l.clone();
    }
    let mut f = Map::new();
    f.insert("rules".into(), rules);
    update(team, "bundles", f).await
}

/// A `{call: [verbs]}` line.
#[must_use]
pub fn call_line(verbs: &[&str]) -> Value {
    json!({"call": verbs})
}

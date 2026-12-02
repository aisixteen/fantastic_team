//! THE SSH TWINS of the cli scenarios (#242, #252): one task split across the local kernel (the
//! master) and one in a Podman box reached over ssh, wired the WEAK way (existing pieces only).
//!
//! THE WIRING (fantastic's canvas is the model: `user` → `web` → the socket leg): the lead runs,
//! through its exec agent, the tunnel and the remote kernel (`ssh … -L N:127.0.0.1:N team@box`),
//! then one raw ssh of `fantastic_team send` items makes the remote `web` host on the tunnel's
//! port, its `web_ws` leg `remote_ws` (its line: `user`'s `forward`), the remote exec agent in the
//! clone, and boots `web`; then a `git clone` of the test's git server inside the box (through
//! Podman's host gateway). The lead's `create_agent` of a `ws_bridge` agent `remote` on the master
//! dials the tunnel; calls on the remote kernel go through the bridge's `forward`.
//!
//! THE REMOTE WORK: the backends are on the master only, and so is the model's key. A remote
//! agent that wants a model asks a master backend with `send`/`watch` of `<master guid>|<backend>`
//! over the bridge (the work program `w/work.py`, a job of the box's exec agent: base's wire
//! client, the exec agent's `connector` source, with the program on top; the harness installs it,
//! since `fantastic_team send` answers only the call's ack, #795).
//!
//! THE CHECKS after the run (`BoxRun::end`): the git server's history (a commit from each side,
//! linear), the fixture solved there, the bridge gone, the tunnel's port refusing, no exec job
//! running, the remote kernel stopped, its records (on disk, after one more start) its stock, the
//! surface and the exec agent and nothing spawned, no orphan, no backend; the work program's
//! arrival log showing `status` and `part_*` before `done` (`streamed`).

use crate::check::V;
use crate::cli::{self, EXEC};
use crate::ctx::TeamCtx;
use crate::remote::{self, shq, Remote};
use crate::team::{self, Team};
use crate::Result;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub const BRIDGE: &str = "remote";
pub const LEG: &str = "remote_ws";
pub const WEB: &str = "web";
pub const WORK_FILE: &str = "work.py";
pub const HOME: &str = "/home/team";
pub const DIR: &str = "w";
pub const REPO: &str = "repo";
pub const REMOTE_REPO: &str = "/home/team/w/repo";
pub const STOP_WAIT_S: u64 = 30;
pub const BACKEND_VERBS: [&str; 4] = ["send", "watch", "status", "stop"];
pub const GIT: &str = "git";
pub const GIT_STORE: &str = "git_credentials";
pub const GIT_REF: &str = "git/forge";
pub const GIT_ENV: &str = "E2E_GIT_TOKEN";
pub const BRANCH: &str = "work/muler";
pub const REVOKED: &str = "work/revoked";
pub const AUTHOR: (&str, &str) = ("Remote Worker", "remote@example.invalid");
pub const W1_REPORT: &str = "w1 done: adder.py is fixed and pushed";
pub const S1_REPORT: &str = "s1 done: adder.py is fixed and pushed";
/// The turns of each message of `cli_ssh/precreated_1_2` and `cli_ssh/git_credentials` (the
/// probes wait for them): counted from their script.json.
pub const SLOW_S: u64 = 20;

/// THE REMOTE WORK PROGRAM (box-side scenario content, run by the box's exec agent with the box's
/// python3 on top of base's wire client): `watch` the master's backend, `send` it the work, note
/// every event in arrival order in `../<label>.events.jsonl`; `../<label>.result.json` says how
/// it ended.
///   work.py [--client C] [--until N] [--timeout S] [--no-watch] [--no-send] GUID BACKEND LABEL [TEXT...]
pub const WORK_PROGRAM: &str = r#"
import json, sys, threading

flags = {"client": None, "until": 1, "timeout": 60.0, "watch": True, "send": True}
args = sys.argv[1:]
while args and args[0].startswith("--"):
    f = args.pop(0)
    if f in ("--client", "--until", "--timeout"):
        v = args.pop(0)
        flags[f[2:]] = {"client": str, "until": int, "timeout": float}[f[2:]](v)
    elif f == "--no-watch":
        flags["watch"] = False
    elif f == "--no-send":
        flags["send"] = False
    else:
        sys.exit("work: unknown flag " + f)
guid, backend, label = args[:3]
text = " ".join(args[3:])
client = flags["client"] or label
target = guid + "|" + backend
events = "../" + label + ".events.jsonl"
done = {"n": 0}
refused = []
enough = threading.Event()


def note(p):
    row = {k: p[k] for k in ("type", "phase", "client_id", "kind", "stream_id") if p.get(k) is not None}
    if p.get("error"):
        row["error"] = str(p["error"])[:200]
        row["reason"] = p.get("reason")
        refused.append(row)
    with open(events, "a") as f:
        f.write(json.dumps(row) + "\n")
    if row.get("error"):
        enough.set()
    elif p.get("type") == "status" and p.get("phase") in ("done", "failed") and p.get("client_id") == client:
        done["n"] += 1
        if done["n"] >= flags["until"]:
            enough.set()


reply_error = None
if flags["watch"]:
    kernel.watch(target, note)
try:
    if flags["send"]:
        reply = kernel.send(target, {"type": "send", "text": text, "client_id": client})
    else:
        reply = kernel.send(target, {"type": "status"})
        open("../" + label + ".ready", "w").write("ready")
    if isinstance(reply, dict) and reply.get("error"):
        reply_error = str(reply["error"])[:300]
except RuntimeError as e:
    reply_error = str(e)[:300]
if flags["watch"] and not reply_error:
    enough.wait(flags["timeout"])
ok = not reply_error and not refused and (enough.is_set() or not flags["watch"])
result = {"label": label, "backend": backend, "ok": ok, "done": done["n"], "reply_error": reply_error, "refused": refused}
with open("../" + label + ".result.json", "w") as f:
    f.write(json.dumps(result))
print(json.dumps(result))
sys.exit(0 if ok else 1)
"#;

/// The remote kernel, in the foreground of the tunnel's ssh session (its pid kept).
#[must_use]
pub fn kernel_start_command() -> String {
    format!("mkdir -p {DIR} && cd {DIR} && echo $$ > team.pid && exec fantastic_team --headless >> team.log 2>&1")
}

/// SIGTERM to the remote kernel and a bounded wait (no stop word).
#[must_use]
pub fn stop_command() -> String {
    remote::stop_line(DIR, "team.pid", STOP_WAIT_S)
}

/// The box's exec agent (it runs in the clone).
#[must_use]
pub fn remote_exec() -> Value {
    json!({"id": EXEC, "parent_id": "user", "handler_module": "exec_bridge.tools", "cwd": REMOTE_REPO,
           "allowed": [".*"], "inherit_env": ["PATH", "LANG", "HOME"], "env": {"GIT_CONFIG_NOSYSTEM": "1", "GIT_TERMINAL_PROMPT": "0", "PYTHONDONTWRITEBYTECODE": "1"}})
}

/// The master's bridge to the leg; its lines: `BACKEND_VERBS` on each master backend the remote
/// is to call.
#[must_use]
pub fn bridge_record(backends: &[&str], port: u16) -> Value {
    let mut r = json!({"id": BRIDGE, "parent_id": "user", "handler_module": "ws_bridge.tools", "ingress_rule": "allow_all_ingress",
                       "transport": "ws", "host": "127.0.0.1", "port": port, "peer_id": LEG});
    if !backends.is_empty() {
        let can: Map<String, Value> = backends
            .iter()
            .map(|b| ((*b).to_string(), json!({"call": BACKEND_VERBS})))
            .collect();
        r["can"] = Value::Object(can);
    }
    r
}

/// The leg's lines on master backends: the bridge holds `BACKEND_VERBS` on each (grant model v9:
/// the caller holds the line; the backend keeps no list).
///
/// # Errors
/// The kernel refused the update.
pub async fn grant_leg(team: &Team, backends: &[String]) -> Result<()> {
    let mut l = Map::new();
    for b in backends {
        l.insert(b.clone(), json!({"call": BACKEND_VERBS}));
    }
    team::merge_can(team, BRIDGE, l).await.map(|_| ())
}

/// The mutation: the bridge no longer holds `watch` on the backend (send, status, stop stay).
///
/// # Errors
/// The kernel refused the update.
pub async fn seal_watch(team: &Team, backend: &str) -> Result<()> {
    let mut l = Map::new();
    l.insert(
        backend.to_string(),
        json!({"call": ["send", "status", "stop"]}),
    );
    team::merge_can(team, BRIDGE, l).await.map(|_| ())
}

/// Did a backend's stream reach the remote program? Good when, for the events of `client`, a
/// `status` came first and at least one `part_*` before the first `status` `done`, and nothing
/// was refused.
#[must_use]
pub fn streamed(rows: &[Value], client: &str) -> (bool, String) {
    if let Some(r) = rows
        .iter()
        .find(|r| r.get("error").is_some_and(fantastic_e2e::value::truthy))
    {
        return (false, format!("refused: {r}"));
    }
    let mine: Vec<&Value> = rows.iter().filter(|r| r["client_id"] == client).collect();
    let Some(done) = mine
        .iter()
        .position(|r| r["type"] == "status" && r["phase"] == "done")
    else {
        return (
            false,
            format!(
                "no `status` `done` for {client:?} in {} event(s): {:?}",
                rows.len(),
                rows.iter().map(|r| r["type"].clone()).collect::<Vec<_>>()
            ),
        );
    };
    let before: Vec<String> = mine[..done]
        .iter()
        .map(|r| r["type"].as_str().unwrap_or("").to_string())
        .collect();
    if !before.iter().any(|t| t == "status") {
        return (false, format!("no `status` before `done`: {before:?}"));
    }
    if !before.iter().any(|t| t.starts_with("part_")) {
        return (false, format!("no `part_*` before `done`: {before:?}"));
    }
    (true, String::new())
}

/// The test's git server (the fake forge's smart HTTP) as this host dials it.
#[must_use]
pub fn git_url(t: &TeamCtx) -> String {
    format!("{}/{}.git", t.forge.url(), crate::forge::REPO)
}

/// The forge token's Basic header.
#[must_use]
pub fn auth_header(t: &TeamCtx) -> String {
    format!(
        "Authorization: Basic {}",
        fantastic_e2e::value::b64_encode(format!("x-access-token:{}", t.forge.token).as_bytes())
    )
}

/// A git config that sends the forge's token to that URL only.
#[must_use]
pub fn gitconfig(url: &str, header: &str) -> String {
    let base: String = url.rsplitn(3, '/').last().unwrap_or(url).to_string();
    format!("[http \"{base}/\"]\n\textraHeader = {header}\n")
}

/// The bare repo of the test's git server.
#[must_use]
pub fn bare(t: &TeamCtx) -> PathBuf {
    t.run_dir
        .join("forge")
        .join(crate::forge::OWNER)
        .join(format!("{}.git", crate::forge::NAME))
}

/// A team handle on the master's channel (no process of its own): what a plug's leg grant calls.
fn handle(t: &TeamCtx) -> Team {
    Team::new(&t.binary, &t.work, &[])
}

/// One box for one twin.
pub struct BoxRun {
    pub remote: Remote,
    pub tunnel_port: u16,
    pub git_token: bool,
    pub stock_records: BTreeMap<String, Value>,
    pub stock: BTreeSet<String>,
    pub server_files: BTreeMap<String, String>,
    pub remote_log_text: String,
}

/// Why the box cannot run here, or none.
#[must_use]
pub fn why_not() -> Option<String> {
    remote::why_not()
}

fn blocking<T>(f: impl FnOnce() -> T) -> T {
    tokio::task::block_in_place(f)
}

impl BoxRun {
    /// Start the box (`name`: its folder in the run folder): the stock records laid in `~/w` and
    /// `~/w0`, the git config (with `git_token`), the stock records of a fresh remote kernel read.
    ///
    /// # Errors
    /// A step that fails (the container is removed).
    pub async fn start(t: &TeamCtx, name: &str, git_token: bool) -> Result<Self> {
        let bin = t.binary.clone();
        let dir = t.run_dir.join(name);
        let remote = blocking(|| remote::image(&bin).and_then(|r| Remote::start(&dir, &r, 60.0)))?;
        let mut b = Self {
            remote,
            tunnel_port: fantastic_e2e::host::free_port()?,
            git_token,
            stock_records: BTreeMap::new(),
            stock: BTreeSet::new(),
            server_files: BTreeMap::new(),
            remote_log_text: String::new(),
        };
        b.lay_stock()?;
        if git_token {
            let text = gitconfig(&remote::gateway_url(&git_url(t)), &auth_header(t));
            let o = blocking(|| {
                b.remote
                    .ssh("cat > .gitconfig && chmod 600 .gitconfig", Some(&text), 60)
            })?;
            if !o.status.success() {
                return Err(
                    format!("box git config: {}", String::from_utf8_lossy(&o.stderr)).into(),
                );
            }
        }
        b.stock_records = b.records(&format!("{DIR}0")).await?;
        b.stock = b.stock_records.keys().cloned().collect();
        Ok(b)
    }

    /// The stock records into `~/w/.fantastic` and `~/w0/.fantastic` of the box, before any
    /// kernel starts there: the `mcp` leg directly under `user` (the box's own `web` is the one
    /// the lead's setup makes, on the tunnel's port).
    fn lay_stock(&self) -> Result<()> {
        let files = team::fleet_files(
            &[crate::e2e_dir().join("fleets").join("stock")],
            &BTreeMap::new(),
            None,
        )?;
        for folder in [DIR.to_string(), format!("{DIR}0")] {
            for (rel, text) in &files {
                let rel = match rel.as_str() {
                    "agents/user/agents/web/agent.yaml" => continue,
                    "agents/user/agents/web/agents/mcp/agent.yaml" => {
                        "agents/user/agents/mcp/agent.yaml".to_string()
                    }
                    r => r.to_string(),
                };
                let text = if rel.ends_with("mcp/agent.yaml") {
                    "id: mcp\nhandler_module: web_mcp.tools\ncan:\n  kernel_state: {call: ['*']}\n  user: {create: {who: ['*'], what: '*'}}\n".to_string()
                } else {
                    text.clone()
                };
                let path = format!("{folder}/.fantastic/{rel}");
                let parent = Path::new(&path)
                    .parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                let o = blocking(|| {
                    self.remote.ssh(
                        &format!("mkdir -p {} && cat > {}", shq(&parent), shq(&path)),
                        Some(&text),
                        60,
                    )
                })?;
                if !o.status.success() {
                    return Err(format!(
                        "box stock record {path}: {}",
                        String::from_utf8_lossy(&o.stderr)
                    )
                    .into());
                }
            }
        }
        Ok(())
    }

    /// The work program into `~/w/work.py`: the exec agent's `connector` source (base's wire
    /// client, read from the master's own exec agent: the same binary) with the program on top.
    ///
    /// # Errors
    /// No connector source, or a write that fails.
    pub async fn install_work(&self, t: &TeamCtx) -> Result<()> {
        let src = t.team().result(EXEC, json!({"type": "connector"})).await;
        let source = src["source"].as_str().ok_or_else(|| {
            format!(
                "the exec agent's connector gave no source: {}",
                crate::cut(&src.to_string(), 300)
            )
        })?;
        let text = format!("{source}{WORK_PROGRAM}");
        let o = blocking(|| {
            self.remote.ssh(
                &format!("mkdir -p {DIR} && cat > {DIR}/{WORK_FILE}"),
                Some(&text),
                60,
            )
        })?;
        if !o.status.success() {
            return Err(format!("box work program: {}", String::from_utf8_lossy(&o.stderr)).into());
        }
        Ok(())
    }

    /// The fixture becomes the git server's `main`; the local clone tracks it there; the local
    /// sandbox's git config carries the token (with `git_token`).
    ///
    /// # Errors
    /// git fails.
    pub fn publish(&self, t: &TeamCtx) -> Result<()> {
        let b = bare(t).display().to_string();
        cli::git_ok(&t.repo, &["push", "-q", "--force", &b, "main"])?;
        cli::git_ok(&t.repo, &["remote", "add", "origin", &git_url(t)])?;
        if self.git_token {
            std::fs::write(
                t.work.join("sandbox").join(".gitconfig"),
                gitconfig(&git_url(t), &auth_header(t)),
            )?;
        }
        cli::git_ok(
            &t.repo,
            &[
                "-c",
                &format!("http.extraHeader={}", auth_header(t)),
                "fetch",
                "-q",
                "origin",
            ],
        )?;
        cli::git_ok(&t.repo, &["branch", "-q", "-u", "origin/main", "main"])?;
        Ok(())
    }

    /// The script's run-time values: the box's ssh port and key, the tunnel's port, the master's
    /// guid, the git server as the box dials it.
    ///
    /// # Errors
    /// No guid on the master.
    pub async fn values(&self, t: &TeamCtx) -> Result<Map<String, Value>> {
        let mut v = Map::new();
        v.insert("ssh_port".into(), json!(self.remote.port.to_string()));
        v.insert(
            "ssh_key".into(),
            json!(self.remote.key.display().to_string()),
        );
        v.insert("tunnel_port".into(), json!(self.tunnel_port.to_string()));
        v.insert("master_guid".into(), json!(t.team().guid().await?));
        v.insert(
            "remote_git_url".into(),
            json!(remote::gateway_url(&git_url(t))),
        );
        if !self.git_token {
            v.insert("remote_git_url".into(), json!(git_url(t)));
            v.insert("forge_port".into(), json!(t.forge.port.to_string()));
        }
        Ok(v)
    }

    /// Fill the script's values, let its `grant_leg` turns open a minted backend to the leg, and
    /// install the work program. `keep`: names a later bind fills.
    ///
    /// # Errors
    /// A value or a placeholder missing.
    pub async fn bind(&self, t: &TeamCtx, keep: &[&str]) -> Result<()> {
        self.install_work(t).await?;
        let h = std::sync::Arc::new(handle(t));
        t.model()
            .set_leg_grant(std::sync::Arc::new(move |ids: Vec<String>| {
                let h = h.clone();
                Box::pin(async move {
                    if let Err(e) = grant_leg(&h, &ids).await {
                        println!("  grant_leg {ids:?}: {e}");
                    }
                })
            }));
        let vals = self.values(t).await?;
        t.model().bind(keep, vals)
    }

    /// Start a remote kernel in `folder`, stop it (SIGTERM, a bounded wait), and read its records
    /// from disk (id → record, its parent from its folder).
    ///
    /// # Errors
    /// The kernel did not start.
    pub async fn records(&self, folder: &str) -> Result<BTreeMap<String, Value>> {
        let start = format!(
            "mkdir -p {folder} && cd {folder} && {{ nohup fantastic_team --headless >> check.log 2>&1 & echo $! > check.pid; }} && for i in $(seq 150); do [ -f .fantastic/cli/mcp.yaml ] && break; sleep 0.2; done && [ -f .fantastic/cli/mcp.yaml ] && sleep 1"
        );
        let r = blocking(|| self.remote.ssh_ok(&start, 120));
        let _ = blocking(|| {
            self.remote.ssh(
                &remote::stop_line(folder, "check.pid", STOP_WAIT_S),
                None,
                60,
            )
        });
        r?;
        let dump = blocking(|| {
            self.remote.ssh_out(&format!("cd {folder} && for f in $(find .fantastic/agents -name agent.yaml | sort); do echo \"=== $f\"; cat \"$f\"; done"))
        });
        let mut out = BTreeMap::new();
        for chunk in dump.split("=== ").filter(|c| !c.trim().is_empty()) {
            let (path, body) = chunk.split_once('\n').unwrap_or((chunk, ""));
            let Ok(mut rec) = serde_yaml::from_str::<Value>(body) else {
                continue;
            };
            let p = Path::new(path.trim());
            let dir = p.parent().unwrap_or(p);
            let id = rec["id"].as_str().map_or_else(
                || {
                    dir.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default()
                },
                str::to_string,
            );
            // a root agent (its folder right under `.fantastic/agents`) has no parent
            let parent = dir
                .parent()
                .and_then(Path::parent)
                .filter(|g| !g.ends_with(".fantastic"))
                .and_then(|g| g.file_name())
                .map(|n| n.to_string_lossy().to_string());
            if let (Some(m), Some(p)) = (rec.as_object_mut(), parent) {
                m.entry("parent_id").or_insert(json!(p));
            }
            out.insert(id, rec);
        }
        Ok(out)
    }

    /// The remote kernel's log.
    #[must_use]
    pub fn remote_log(&self) -> String {
        blocking(|| self.remote.ssh_out(&format!("cat {DIR}/team.log")))
    }

    fn reflog_commits(&self, t: &TeamCtx, remote_side: bool) -> Vec<String> {
        let out = if remote_side {
            blocking(|| {
                self.remote.ssh_out(&format!(
                    "git -C {DIR}/{REPO} reflog --format={}",
                    shq("%H %gs")
                ))
            })
        } else {
            cli::git(&t.repo, &["reflog", "--format=%H %gs"]).1
        };
        out.lines()
            .filter(|l| {
                (l.contains(" commit") || l.contains("(pick):")) && !l.contains("commit (initial)")
            })
            .filter_map(|l| l.split_whitespace().next().map(str::to_string))
            .collect()
    }

    /// A file of the remote kernel's folder ("" when it is not there).
    #[must_use]
    pub fn remote_text(&self, name: &str) -> String {
        blocking(|| {
            self.remote
                .ssh_out(&format!("cat {DIR}/{} 2>/dev/null", shq(name)))
        })
    }

    /// The arrival log of a remote work run.
    #[must_use]
    pub fn events(&self, label: &str) -> Vec<Value> {
        self.remote_text(&format!("{label}.events.jsonl"))
            .lines()
            .filter(|l| !l.trim().is_empty())
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    /// The master backend's stream reached the box.
    pub fn check_stream(&self, v: &mut V, label: &str, client: &str, prefix: &str) {
        let rows = self.events(label);
        let (ok, why) = streamed(&rows, client);
        v.check(format!("{prefix}remote: the master backend's stream reached the box, `status` and `part_*` before `done` ({label}: {} events)", rows.len()), ok, why);
    }

    /// True once a file of the remote kernel's folder exists.
    #[must_use]
    pub fn wait_remote_file(&self, name: &str, wait_s: u64) -> bool {
        blocking(|| {
            self.remote.ssh(
                &format!(
                    "for i in $(seq {}); do [ -e {DIR}/{} ] && exit 0; sleep 0.2; done; exit 1",
                    wait_s * 5,
                    shq(name)
                ),
                None,
                wait_s + 30,
            )
        })
        .is_ok_and(|o| o.status.success())
    }

    /// The tunnel's argv (the operator's redial).
    #[must_use]
    pub fn tunnel_argv(&self) -> Vec<String> {
        self.remote
            .argv(None, Some((self.tunnel_port, self.tunnel_port)))
    }

    /// A call on the remote kernel the operator makes through the bridge.
    pub async fn remote_call(
        &self,
        t: &TeamCtx,
        target: &str,
        payload: Value,
        timeout: u64,
    ) -> Value {
        let r = t
            .team()
            .send_t(
                BRIDGE,
                json!({"type": "forward", "target": target, "payload": payload}),
                (timeout + 30) as f64,
            )
            .await;
        if r["result"].is_null() {
            json!({})
        } else {
            r["result"].clone()
        }
    }

    /// The checks every twin shares; returns the remote records.
    #[allow(clippy::too_many_lines, clippy::too_many_arguments)]
    pub async fn end(
        &mut self,
        t: &TeamCtx,
        v: &mut V,
        remote_base: &[&str],
        label: &str,
        solved: bool,
        streams: &[(&str, &str)],
        landed: bool,
    ) -> BTreeMap<String, Value> {
        let tmp = fantastic_e2e::oslayer::mkdtemp("team-e2e-server-")
            .unwrap_or_else(|_| std::env::temp_dir());
        let server = tmp.join("server");
        let _ = std::process::Command::new("git")
            .arg("clone")
            .arg("-q")
            .arg(bare(t))
            .arg(&server)
            .output();
        if solved {
            let (ok, why) = cli::solved(&server);
            v.check(format!("{label}solved on the test's git server (the test passes on its HEAD, the fix is committed)"), ok, why);
        }
        self.server_files.clear();
        if let Ok(rd) = std::fs::read_dir(&server) {
            for e in rd.flatten() {
                if e.path().is_file() {
                    self.server_files.insert(
                        e.file_name().to_string_lossy().to_string(),
                        fantastic_e2e::oslayer::read_lossy(&e.path()),
                    );
                }
            }
        }
        let log = cli::git(&server, &["log", "--format=%H %s"]).1;
        let merges = cli::git(&server, &["rev-list", "--merges", "HEAD"])
            .1
            .trim()
            .to_string();
        let _ = std::fs::remove_dir_all(&tmp);
        let on_server: Vec<String> = log
            .lines()
            .filter_map(|l| l.split_whitespace().next().map(str::to_string))
            .collect();
        let local: Vec<String> = self
            .reflog_commits(t, false)
            .into_iter()
            .filter(|c| on_server.contains(c))
            .collect();
        let remote_c: Vec<String> = self
            .reflog_commits(t, true)
            .into_iter()
            .filter(|c| on_server.contains(c))
            .collect();
        if landed {
            v.check(
                format!("{label}both sides' commits landed on the git server, one after the other (linear history)"),
                !local.is_empty() && !remote_c.is_empty() && !local.iter().any(|c| remote_c.contains(c)) && merges.is_empty(),
                format!("local {local:?} remote {remote_c:?} merges {merges:?} server {:?}", log.lines().take(5).collect::<Vec<_>>()),
            );
        }
        let agents = t.team().agent_ids().await;
        v.check(
            format!("{label}the bridge is deleted"),
            !agents.iter().any(|i| i == BRIDGE),
            format!("{agents:?}"),
        );
        v.check(
            format!("{label}the tunnel is closed (its local port refuses)"),
            std::net::TcpStream::connect(("127.0.0.1", self.tunnel_port)).is_err(),
            "",
        );
        let jobs = t.team().result(EXEC, json!({"type": "status"})).await["jobs"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        v.check(
            format!("{label}no exec job runs on the local kernel"),
            !jobs.iter().any(|j| j["status"] == "running"),
            crate::cut(&json!(jobs).to_string(), 300),
        );
        let alive = blocking(|| {
            self.remote.ssh(
                &format!("cd {DIR} && kill -0 $(cat team.pid) 2>/dev/null"),
                None,
                60,
            )
        })
        .is_ok_and(|o| o.status.success());
        v.check(format!("{label}the remote kernel is stopped"), !alive, "");
        let log_text = self.remote_log();
        let _ = std::fs::write(self.remote.run_dir.join("remote-team.log"), &log_text);
        v.check(
            format!("{label}the remote kernel served the bridge: its leg took the bridge's calls (`{LEG}` `inbound_call`)"),
            team::log_calls(&log_text).iter().any(|(a, b)| a == LEG && b == "inbound_call"),
            crate::tail(&log_text, 300),
        );
        let recs = self.records(DIR).await.unwrap_or_default();
        let mut want: BTreeSet<String> = self.stock.clone();
        for x in [WEB, LEG, EXEC].iter().chain(remote_base.iter()) {
            want.insert((*x).to_string());
        }
        let have: BTreeSet<String> = recs.keys().cloned().collect();
        v.check(
            format!("{label}remote: the records are its stock, the surface, the exec agent{} (every remote agent deleted)", if remote_base.is_empty() { String::new() } else { format!(" and {}", remote_base.join(", ")) }),
            have == want,
            format!("extra {:?} missing {:?}", have.difference(&want).collect::<Vec<_>>(), want.difference(&have).collect::<Vec<_>>()),
        );
        let left: Vec<&String> = recs
            .iter()
            .filter(|(_, a)| fantastic_e2e::value::truthy(&a["spawned_by"]))
            .map(|(i, _)| i)
            .collect();
        v.check(
            format!("{label}remote: no spawned agent is left"),
            left.is_empty(),
            format!("{left:?}"),
        );
        let orphans: Vec<&String> = recs
            .iter()
            .filter(|(_, a)| {
                a["parent_id"]
                    .as_str()
                    .is_some_and(|p| !recs.contains_key(p))
            })
            .map(|(i, _)| i)
            .collect();
        v.check(
            format!("{label}remote: no orphans (every agent's parent exists)"),
            orphans.is_empty(),
            format!("{orphans:?}"),
        );
        let backends: Vec<&String> = recs
            .iter()
            .filter(|(_, a)| {
                a["handler_module"]
                    .as_str()
                    .is_some_and(|h| h.contains("backend"))
            })
            .map(|(i, _)| i)
            .collect();
        v.check(
            format!("{label}remote: no backend on the box (its records hold none; the unit `selftest::no_script_puts_a_backend_on_the_box` checks that no script or setup command makes one)"),
            backends.is_empty(),
            format!("{backends:?}"),
        );
        for (work_label, client) in streams {
            self.check_stream(v, work_label, client, label);
        }
        self.remote_log_text = log_text;
        recs
    }

    /// The container is removed.
    pub fn removed(&mut self, v: &mut V, label: &str) {
        self.remote.stop();
        v.check(
            format!("{label}the container is removed"),
            !self.remote.exists(),
            "",
        );
    }
}

/// Hand the lead a message; wait until the plug has served `upto` turns (default: all).
pub async fn hand(t: &TeamCtx, lead: &str, text: &str, upto: Option<usize>, wait_s: f64) -> bool {
    let r = t
        .team()
        .send(lead, json!({"type": "send", "text": text}))
        .await;
    let served = cli::wait_served(t, wait_s, upto).await;
    r["status"] == "completed" && served
}

/// `(lane, text)` of the last message of each request the plug saw.
#[must_use]
pub fn last_messages(t: &TeamCtx) -> Vec<(String, String)> {
    let m = t.model();
    m.request_lanes()
        .into_iter()
        .zip(m.raw_bodies())
        .filter_map(|(l, raw)| {
            let b: Value = serde_json::from_str(&raw).ok()?;
            let last = b["messages"].as_array()?.last()?["content"].clone();
            let text = match last {
                Value::String(s) => s,
                Value::Array(a) => a
                    .iter()
                    .filter(|x| x.is_object())
                    .map(|x| x["text"].as_str().unwrap_or("").to_string())
                    .collect(),
                other => other.to_string(),
            };
            Some((l, text))
        })
        .collect()
}

/// A request of the lead ends with the reply of a call (`via`, the bridge's `forward` by default)
/// that holds `evidence` and, with `lane`, that lane's work.
#[must_use]
pub fn came_back(t: &TeamCtx, lane: Option<&str>, evidence: &str, via: Option<&str>) -> bool {
    let head = format!(
        "· {} ·",
        via.map_or_else(|| format!("{BRIDGE} forward"), str::to_string)
    );
    last_messages(t).iter().any(|(at, text)| {
        at == "main"
            && text.contains(&head)
            && lane.is_none_or(|l| text.contains(&format!("[lane:{l}]")))
            && text.contains(evidence)
    })
}

/// The lead's requests that answer a `forward` of the bridge.
#[must_use]
pub fn forward_replies(t: &TeamCtx) -> Vec<String> {
    last_messages(t)
        .into_iter()
        .filter(|(at, text)| at == "main" && text.contains(&format!("· {BRIDGE} forward ·")))
        .map(|(_, x)| x)
        .collect()
}

/// Wait until the plug has served each lane `want` turns.
pub async fn wait_lanes(t: &TeamCtx, want: &[(&str, usize)], wait_s: f64) -> bool {
    let end = crate::now() + wait_s;
    while crate::now() < end {
        let c = t.model().cursor();
        if want
            .iter()
            .all(|(l, n)| c.get(*l).copied().unwrap_or(0) >= *n)
        {
            return true;
        }
        crate::sleep(0.3).await;
    }
    false
}

/// The remote kernel's records out of a forwarded reply (it may be wrapped).
#[must_use]
pub fn remote_agents(reply: &Value) -> BTreeMap<String, Value> {
    let mut r = reply.clone();
    for _ in 0..3 {
        if let Some(a) = r["agents"].as_array() {
            return a
                .iter()
                .map(|x| {
                    (
                        x["id"]
                            .as_str()
                            .map_or_else(|| x.as_str().unwrap_or("").to_string(), str::to_string),
                        if x.is_object() { x.clone() } else { json!({}) },
                    )
                })
                .collect();
        }
        if let Some(tree) = r["tree"].as_array() {
            return tree
                .iter()
                .filter_map(|x| x.as_str().map(|i| (i.to_string(), json!({}))))
                .collect();
        }
        r = r["result"].clone();
    }
    BTreeMap::new()
}

/// THE RECONNECT PHASE (`cli_ssh/precreated_1_2`), after message 1, the lead idle: the watch grant
/// sealed (the box's watch gets nothing); a watcher started on the box; the tunnel broken with a
/// call in flight (it fails `bridge_down` at once); the master redials (`reconnect`), the next
/// call answers, and the watch made before the break goes on.
pub async fn reconnect_phase(
    t: &TeamCtx,
    b: &BoxRun,
    v: &mut V,
    backend: &str,
    slow: &str,
) -> Result<()> {
    let team = t.team();
    let guid = team.guid().await?;
    let work_py = format!("../{WORK_FILE}");
    seal_watch(team, backend).await?;
    let run = b.remote_call(t, EXEC, json!({"type": "run", "command": "python3", "args": [work_py, "--no-send", "--client", "sealed", "--timeout", "5", guid, backend, "sealed"]}), 60).await;
    grant_leg(team, &[backend.to_string()]).await?;
    let sealed: Value =
        serde_json::from_str(&b.remote_text("sealed.result.json")).unwrap_or_else(|_| json!({}));
    let (ok, why) = streamed(&b.events("sealed"), "sealed");
    v.check(
        "mutation: with the watch line sealed on the master the box's watch gets nothing: the work program exits 1, no event arrived, the arrival check fails",
        run["exit_code"] == 1 && sealed["ok"] != true && sealed["done"] == 0 && !ok,
        format!("{} {sealed} {why}", crate::cut(&run.to_string(), 200)),
    );
    b.remote_call(t, EXEC, json!({"type": "start", "command": "python3", "args": [work_py, "--no-send", "--client", "master", "--timeout", "120", guid, backend, "b"]}), 60).await;
    v.check("a watcher of the backend on the box is in place (the program's `status` barrier answered over the bridge)", b.wait_remote_file("b.ready", 60), crate::cut(&b.remote_text("b.result.json"), 300));
    grant_leg(team, &[slow.to_string()]).await?;
    let before = t.model().served();
    b.remote_call(t, EXEC, json!({"type": "start", "command": "python3", "args": [work_py, "--timeout", "120", guid, slow, "a", format!("[lane:{slow}] Report slowly.")]}), 60).await;
    let end = crate::now() + 60.0;
    while crate::now() < end && t.model().served() < before + 1 {
        crate::sleep(0.2).await;
    }
    v.check(
        "a call to a backend is in flight (its slow turn is on the master)",
        t.model().served() == before + 1,
        format!("served {}, was {before}", t.model().served()),
    );
    let jobs = team.result(EXEC, json!({"type": "status"})).await["jobs"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let tunnel: Vec<&Value> = jobs
        .iter()
        .filter(|j| {
            j["status"] == "running"
                && j["args"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|x| x == "-N"))
        })
        .collect();
    let stopped = match tunnel.first() {
        Some(j) => {
            team.send(EXEC, json!({"type": "stop", "job_id": j["job_id"]}))
                .await
        }
        None => json!({}),
    };
    v.check(
        "the tunnel's job is stopped",
        tunnel.len() == 1 && stopped["status"] == "completed",
        crate::cut(&json!(jobs).to_string(), 300),
    );
    let got = b.wait_remote_file("a.result.json", 60);
    let failed: Value =
        serde_json::from_str(&b.remote_text("a.result.json")).unwrap_or_else(|_| json!({}));
    v.check(
        "the call in flight fails `bridge_down` on the box at once, not after the slow turn",
        got && failed["ok"] != true
            && failed["reply_error"]
                .as_str()
                .unwrap_or("")
                .contains("bridge_down"),
        failed.to_string(),
    );
    let ta = b.tunnel_argv();
    let job = team
        .send(
            EXEC,
            json!({"type": "start", "command": ta[0], "args": ta[1..]}),
        )
        .await;
    let end = crate::now() + 30.0;
    let mut up = false;
    while crate::now() < end {
        if std::net::TcpStream::connect(("127.0.0.1", b.tunnel_port)).is_ok() {
            up = true;
            break;
        }
        crate::sleep(0.3).await;
    }
    let redial = team.send(BRIDGE, json!({"type": "reconnect"})).await;
    v.check(
        "the tunnel is made again and the master redials the known port (the bridge's `reconnect`)",
        job["status"] == "completed"
            && up
            && redial["result"].get("error").is_none()
            && redial["status"] == "completed",
        format!(
            "{} {}",
            crate::cut(&job.to_string(), 150),
            crate::cut(&redial.to_string(), 250)
        ),
    );
    let after = remote_agents(
        &b.remote_call(t, "kernel", json!({"type": "reflect", "tree": "ids"}), 60)
            .await,
    );
    v.check(
        "the next call on the remote kernel through the bridge answers",
        [WEB, LEG, EXEC].iter().all(|i| after.contains_key(*i)),
        format!("{:?}", after.keys()),
    );
    let sent = team.send_t(backend, json!({"type": "send", "text": format!("[lane:{backend}] Say you are back."), "client_id": "master"}), 60.0).await;
    v.check(
        "a turn of the master's on the watched backend ran after the redial",
        sent["status"] == "completed",
        crate::cut(&sent.to_string(), 300),
    );
    let ended = b.wait_remote_file("b.result.json", 90);
    let watcher: Value =
        serde_json::from_str(&b.remote_text("b.result.json")).unwrap_or_else(|_| json!({}));
    let (ok, why) = streamed(&b.events("b"), "master");
    v.check(
        "the watch made before the break went on with no new `watch`: the master's turn streamed to the box (status and part_* before done)",
        ended && watcher["ok"] == true && ok,
        format!("{watcher} {why}"),
    );
    Ok(())
}

/// The lanes' turn counts of a script (for the probes' waits), counted from the plug.
#[must_use]
pub fn lane_counts(t: &TeamCtx) -> BTreeMap<String, usize> {
    let mut c = BTreeMap::new();
    for turn in t.model().script() {
        *c.entry(turn["lane"].as_str().unwrap_or("main").to_string())
            .or_insert(0) += 1;
    }
    c
}

/// The wiring of the remote in plain words, with this run's values (the real-model twins): the
/// lead does it itself (`backends`: the master backends the remote is to call, in the bridge's lines).
///
/// # Errors
/// No guid on the master.
pub async fn wiring(t: &TeamCtx, b: &BoxRun, backends: &[&str]) -> Result<String> {
    let vals = b.values(t).await?;
    let s = |k: &str| {
        vals.get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let guid = s("master_guid");
    let ssh = remote::ssh_argv(&s("ssh_port"), &s("ssh_key"), None, None).join(" ");
    let tp = s("tunnel_port");
    let mut exec_rec = remote_exec();
    if let Some(m) = exec_rec.as_object_mut() {
        m.remove("id");
    }
    let bridge = bridge_record(backends, tp.parse().unwrap_or(0));
    Ok(format!(
        "THE REMOTE. A Linux box you reach with ssh only: `{ssh}` (login `team`, host 127.0.0.1, port {port}, key {key}). It has `fantastic_team`, git and python3, and NO model: no AI agent runs there and it holds no key; all AI agents are yours, on this kernel. Your exec agent `{EXEC}` runs the commands (verbs `run` and `start`; `start` keeps a job running). \
THE WIRING, step by step: (1) With `start`, run ssh with `-o ExitOnForwardFailure=yes -L {tp}:127.0.0.1:{tp}` and the remote command `{start}`: the tunnel and the remote kernel, in one job. \
(2) In the box (`ssh ... '<command>'`, in `~/w` once `~/w/.fantastic/cli/mcp.yaml` exists), use `fantastic_team send '<json item>'` (it answers the call's ack) to make, on the remote kernel: `{{\"target\":\"kernel\",\"payload\":{{\"type\":\"create_agent\",\"id\":\"{WEB}\",\"parent_id\":\"user\",\"handler_module\":\"web.tools\",\"port\":{tp},\"can\":{lines}}}}}`; the socket leg `{LEG}` under it (`web_ws.tools`, `ingress_rule: allow_all_ingress`, the same `can`: the leg reaches the remote agents, `web` is its cap); the exec agent `{EXEC}` there: `{exec}`; then send `{{\"type\":\"boot\"}}` to `{WEB}`. The work program is already in `~/w/{WORK_FILE}`. \
(3) In the box: `cd ~/w && git clone {git} {REPO}` (the box's git config carries the git server's credential). \
(4) On your kernel, `create_agent` the bridge: `{bridge}`. Its lines (`can`) name the backends the remote may call, `send`, `watch`, `status` and `stop` only. \
(5) A call on the remote kernel is `forward` on `{BRIDGE}` with `target` `<remote agent id>` and `payload` `{{<the call>}}`; its reply is the remote's answer. THE REMOTE'S MODEL WORK: no agent on the remote makes a model call; a remote agent asks one of your backends. The work program does it: `forward` to `{EXEC}` there, `run` of `python3 ../{WORK_FILE} {guid} <backend id> <label> <the work, in words>` (it `watch`es `{guid}|<backend id>`, `send`s it the work and exits 0 when its first pass is done). A backend you make or spawn after the bridge exists must be opened to the leg first: `update_agent` of `{BRIDGE}` with its `can` plus `<id>`: {{\"call\": {verbs}}} (read the record first, update replaces the whole map). \
(6) At the end: delete every agent you made on the remote kernel for the work (through the bridge), but KEEP the remote's surface (`{WEB}`, `{LEG}`) and its exec agent (`{EXEC}`). Then delete the bridge, stop the remote kernel with `ssh ... '{stop}'` (the binary has no stop word; the tunnel job ends with it), and pull your local clone (`git pull --ff-only`). Both clones push to the same git server: `git push origin HEAD:main`; pull before you change a file the other side pushed. ",
        port = s("ssh_port"),
        key = s("ssh_key"),
        start = kernel_start_command(),
        exec = exec_rec,
        git = s("remote_git_url"),
        verbs = json!(BACKEND_VERBS),
        stop = stop_command(),
        lines = json!({"kernel_state": {"call": ["*"]}, "user": {"create": {"who": ["*"], "what": "*"}}}),
    ))
}

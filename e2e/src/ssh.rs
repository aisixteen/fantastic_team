//! THE SSH TWINS of the cli scenarios (#242; the owner's decision of 2026-12-02): one task split
//! across this host and a CLEAN box reached over ssh.
//!
//! THE SPLIT: every agent (the lead, its workers and sub-leads) and every model call run on the
//! host, on the one kernel. The box is a teamless container (sshd, git, python3: see [`remote`]):
//! no kernel, no agent, no backend, no key. A worker whose workspace is the box runs each command
//! there with `ssh -F <config> box '<command>'` through its own host exec agent (`worker_exec`),
//! and brings the result back: the run's output in the exec's reply, and the box's commits
//! pushed to the test's git server from the box's clone (its git config carries the server's
//! credential; [`BoxRun::start`] with `git_token`).
//!
//! THE CHECKS after the run (`BoxRun::end`): the git server's history (a commit from each side,
//! linear), the fixture solved there, no exec job running on the host, nothing left running on
//! the box, and no fantastic and no model key on the box.

use crate::check::V;
use crate::cli::{self, EXEC};
use crate::ctx::TeamCtx;
use crate::remote::{self, Remote};
use crate::Result;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The box's clone (`~/repo`).
pub const REPO: &str = "repo";
/// The github connector the lead makes for the run's repo (`git_credentials`).
pub const GIT: &str = "github_widgets";
pub const GIT_STORE: &str = crate::setup::GITHUB_KEYS;
pub const GIT_REF: &str = crate::setup::GITHUB_REF;
pub const GIT_ENV: &str = "E2E_GIT_TOKEN";
pub const BRANCH: &str = "work/muler";
pub const REVOKED: &str = "work/revoked";
pub const AUTHOR: (&str, &str) = ("Remote Worker", "remote@example.invalid");
pub const W1_REPORT: &str = "w1 done: adder.py is fixed and pushed";
pub const S1_REPORT: &str = "s1 done: adder.py is fixed and pushed";

/// The processes of the login `team` on the box but this command's own shell, its children and
/// the ssh sessions (read from `/proc`: the box has no `ps`): `<pid> <name>` lines.
pub const LEFT_RUNNING: &str = "me=$$; for d in /proc/[0-9]*; do p=${d#/proc/}; [ \"$p\" = \"$me\" ] && continue; [ \"$(stat -c %U \"$d\" 2>/dev/null)\" = team ] || continue; [ \"$(sed -n 's/^PPid:[[:space:]]*//p' \"$d/status\" 2>/dev/null)\" = \"$me\" ] && continue; c=$(cat \"$d/comm\" 2>/dev/null); case \"$c\" in sshd*) continue;; esac; echo \"$p $c\"; done";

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

/// The requests outside the repo's git endpoint that carried a credential, each once.
#[must_use]
pub fn asked_with_token(t: &TeamCtx) -> Vec<String> {
    let git = format!("/{}.git/", crate::forge::REPO);
    let mut asked: Vec<String> = t
        .forge
        .requests()
        .iter()
        .filter(|r| !r.path.starts_with(&git) && !r.header("authorization").is_empty())
        .map(|r| format!("{} {}", r.method, r.path))
        .collect();
    asked.sort();
    asked.dedup();
    asked
}

/// The bare repo of the test's git server.
#[must_use]
pub fn bare(t: &TeamCtx) -> PathBuf {
    t.run_dir
        .join("forge")
        .join(crate::forge::OWNER)
        .join(format!("{}.git", crate::forge::NAME))
}

/// One box for one twin.
pub struct BoxRun {
    pub remote: Remote,
    pub git_token: bool,
    pub server_files: BTreeMap<String, String>,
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
    /// Start the box (`name`: its folder in the run folder); with `git_token`, its git config
    /// sends the git server's token to the server only.
    ///
    /// # Errors
    /// A step that fails (the container is removed).
    pub async fn start(t: &TeamCtx, name: &str, git_token: bool) -> Result<Self> {
        let dir = t.run_dir.join(name);
        let remote = blocking(|| remote::image().and_then(|r| Remote::start(&dir, &r, 60.0)))?;
        let b = Self {
            remote,
            git_token,
            server_files: BTreeMap::new(),
        };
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
        Ok(b)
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

    /// The run's ssh config (`ssh -F <config> box`).
    #[must_use]
    pub fn config(&self) -> String {
        self.remote.config.display().to_string()
    }

    /// The script's run-time values: the run's ssh config, the git server as the box dials it.
    #[must_use]
    pub fn values(&self, t: &TeamCtx) -> Map<String, Value> {
        let mut v = Map::new();
        v.insert("ssh_config".into(), json!(self.config()));
        v.insert(
            "remote_git_url".into(),
            json!(remote::gateway_url(&git_url(t))),
        );
        v
    }

    /// Fill the script's values. `keep`: names a later bind fills.
    ///
    /// # Errors
    /// A value or a placeholder missing.
    pub fn bind(&self, t: &TeamCtx, keep: &[&str]) -> Result<()> {
        t.model().bind(keep, self.values(t))
    }

    /// stdout of a command on the box (its exit does not matter).
    #[must_use]
    pub fn box_out(&self, command: &str) -> String {
        blocking(|| self.remote.ssh_out(command))
    }

    /// The subject of the box clone's last commit.
    #[must_use]
    pub fn box_head(&self) -> String {
        self.box_out(&format!("git -C {REPO} log -1 --format=%s 2>/dev/null"))
            .trim()
            .to_string()
    }

    fn reflog_commits(&self, t: &TeamCtx, remote_side: bool) -> Vec<String> {
        let out = if remote_side {
            self.box_out(&format!(
                "git -C {REPO} reflog --format={} 2>/dev/null",
                remote::shq("%H %gs")
            ))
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

    /// The box holds no fantastic and no model key: no fantastic binary on its PATH, no
    /// `.fantastic` folder, and the model key in no file of its home and not in its login's
    /// environment (the key goes to the box on stdin, never in an argv).
    pub fn check_clean(&self, t: &TeamCtx, v: &mut V, label: &str) {
        let installed = self
            .box_out("command -v fantastic_team fantastic; ls -d ~/.fantastic ~/*/.fantastic 2>/dev/null")
            .trim()
            .to_string();
        let (files, env) = self.holding(&t.secrets.model_key);
        v.check(
            format!("{label}the box holds no fantastic and no model key (no binary, no records, the key in no file and not in its environment)"),
            installed.is_empty() && files.is_empty() && !env,
            format!("installed {installed:?} files {files:?} in its environment: {env}"),
        );
    }

    /// Where the box holds `secret`: the files of its home that hold it, and whether its login's
    /// environment does. The secret goes to the box on stdin, never in an argv; an empty one is
    /// held nowhere.
    #[must_use]
    pub fn holding(&self, secret: &str) -> (String, bool) {
        if secret.is_empty() {
            return (String::new(), false);
        }
        let run = |c: &str| {
            blocking(|| self.remote.ssh(c, Some(secret), 60))
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_else(|e| format!("(the check failed: {e})"))
        };
        let files = run("grep -rlF -f /dev/stdin ~ 2>/dev/null; true");
        // the secret is ssh's stdin; it moves to fd 3 first, as `env | grep` takes the pipe from
        // `env` as grep's stdin (its patterns read from fd 3: no argv, no file on the box)
        let env = run("exec 3<&0; env | grep -cF -f /dev/fd/3; true");
        (files, !(env.is_empty() || env == "0"))
    }

    /// The checks every twin shares.
    pub async fn end(&mut self, t: &TeamCtx, v: &mut V, label: &str, solved: bool, landed: bool) {
        // no scratch folder: the clone below fails, and so do the checks that read it
        let tmp = t.scratch("server");
        if let Err(e) = &tmp {
            v.check(
                format!("{label}a scratch folder for the git server's clone"),
                false,
                e.to_string(),
            );
        }
        let server = tmp.as_ref().map(|d| d.join("server")).unwrap_or_default();
        let _ = std::process::Command::new("git")
            .arg("clone")
            .arg("-q")
            .arg(bare(t))
            .arg(&server)
            .output();
        if solved {
            let (ok, why) = cli::solved(t, &server);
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
        if let Ok(d) = &tmp {
            let _ = std::fs::remove_dir_all(d);
        }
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
                format!("{label}both sides' commits landed on the git server"),
                !local.is_empty()
                    && !remote_c.is_empty()
                    && !local.iter().any(|c| remote_c.contains(c)),
                format!(
                    "local {local:?} box {remote_c:?} server {:?}",
                    log.lines().take(5).collect::<Vec<_>>()
                ),
            );
        }
        let jobs = t.team().result(EXEC, json!({"type": "status"})).await["jobs"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        v.check(
            format!("{label}no exec job runs on the host"),
            !jobs.iter().any(|j| j["status"] == "running"),
            crate::cut(&json!(jobs).to_string(), 300),
        );
        let left = self.box_out(LEFT_RUNNING);
        v.check(
            format!("{label}nothing is left running on the box"),
            left.trim().is_empty(),
            crate::cut(&left, 300),
        );
        self.check_clean(t, v, label);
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
        .send(
            lead,
            json!({"type": "send", "client_id": "cli", "text": text}),
        )
        .await;
    let served = cli::wait_served(t, wait_s, upto).await;
    r["status"] == "completed" && served
}

/// `(lane, item)` of every item the plug's requests carried, each once, in the order first seen.
/// An item is a reply or a message (`[reply to …]`, `[from …]`): a request ends with the newest,
/// and those that arrived while the agent was working come in the messages above it or in the
/// same message, so every message of every request is read and split at the items' heads.
#[must_use]
pub fn messages(t: &TeamCtx) -> Vec<(String, String)> {
    let m = t.model();
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for (lane, raw) in m.request_lanes().into_iter().zip(m.raw_bodies()) {
        let Ok(b) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        for msg in b["messages"].as_array().into_iter().flatten() {
            if msg["role"] != "user" {
                continue;
            }
            let text = match &msg["content"] {
                Value::String(s) => s.clone(),
                Value::Array(a) => a
                    .iter()
                    .filter(|x| x.is_object())
                    .map(|x| x["text"].as_str().unwrap_or("").to_string())
                    .collect(),
                other => other.to_string(),
            };
            for item in items(&text) {
                if seen.insert((lane.clone(), item.clone())) {
                    out.push((lane.clone(), item));
                }
            }
        }
    }
    out
}

/// A message's text split at its items' heads (a line starting `[reply to ` or `[from `).
fn items(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.starts_with("[reply to ") || line.starts_with("[from ") || out.is_empty() {
            out.push(String::new());
        }
        if let Some(cur) = out.last_mut() {
            cur.push_str(line);
            cur.push('\n');
        }
    }
    out
}

/// The replies a lane got to a call `via` (`<target> <verb>`, e.g. `git push`), each once.
#[must_use]
pub fn replies(t: &TeamCtx, lane: &str, via: &str) -> Vec<String> {
    let head = format!("· {via} ·");
    messages(t)
        .into_iter()
        .filter(|(at, text)| at == lane && text.contains(&head))
        // replies are JSON: compare without their escapes (`"exit_code":0`, `"line":"…"`)
        .map(|(_, x)| x.replace('\\', ""))
        .collect()
}

/// The lead got a reply of a call `via` that holds `evidence` and, with
/// `lane`, that lane's work.
#[must_use]
pub fn came_back(t: &TeamCtx, lane: Option<&str>, evidence: &str, via: &str) -> bool {
    replies(t, "main", via).iter().any(|text| {
        lane.is_none_or(|l| text.contains(&format!("[lane:{l}]"))) && text.contains(evidence)
    })
}

/// Every `run` a lane sent its exec, in order, paired with the reply to it: the call's `args`
/// (from the scripted plug's script: each turn of the lane, its calls in order) and the reply.
/// The lane's runs are serial (one call a turn), so its n-th reply answers its n-th call.
#[must_use]
pub fn exec_runs(t: &TeamCtx, lane: &str) -> Vec<(Value, String)> {
    let calls: Vec<Value> = t
        .model()
        .script()
        .iter()
        .filter(|turn| turn["lane"].as_str().unwrap_or("main") == lane)
        .flat_map(|turn| turn["calls"].as_array().cloned().unwrap_or_default())
        .filter(|c| c["target"] == EXEC && c["type"] == "run")
        .map(|c| c["args"].clone())
        .collect();
    calls
        .into_iter()
        .zip(replies(t, lane, &format!("{EXEC} run")))
        .collect()
}

/// The replies to a lane's exec runs whose command is `ssh` (its runs on the box), in order.
#[must_use]
pub fn box_replies(t: &TeamCtx, lane: &str) -> Vec<String> {
    exec_runs(t, lane)
        .into_iter()
        .filter(|(args, _)| args["command"] == "ssh")
        .map(|(_, r)| r)
        .collect()
}

/// The box runs of a worker came back: each request of `lane` that answers its exec's `run`
/// (all of them ssh runs to the box: the lane's every command runs there) holds the run's exit
/// code, and the last (its push) exit 0 (the test run before the fix fails, as it should).
pub fn box_runs_ok(t: &TeamCtx, v: &mut V, lane: &str) {
    let runs = replies(t, lane, &format!("{EXEC} run"));
    v.check(
        format!("{lane}'s runs on the box (ssh through its host exec) came back, each with its exit code, the last (the push) 0"),
        !runs.is_empty()
            && runs.iter().all(|r| r.contains("\"exit_code\":"))
            && runs.last().is_some_and(|r| r.contains("\"exit_code\":0")),
        format!(
            "{} run(s): {:?}",
            runs.len(),
            runs.iter().map(|r| crate::cut(r, 160)).collect::<Vec<_>>()
        ),
    );
}

/// Wait until the plug has served each lane `want` turns, on the plug's events (`wait_s` is
/// a failure guard).
pub async fn wait_lanes(t: &TeamCtx, want: &[(&str, usize)], wait_s: f64) -> bool {
    t.model()
        .until(
            |m| {
                let c = m.cursor();
                want.iter()
                    .all(|(l, n)| c.get(*l).copied().unwrap_or(0) >= *n)
            },
            wait_s,
        )
        .await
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

/// The box in plain words, with this run's values (the real-model twins): how to reach it, and
/// that a worker on it runs its commands with ssh through its host exec.
#[must_use]
pub fn wiring(t: &TeamCtx, b: &BoxRun) -> String {
    let cfg = b.config();
    let url = remote::gateway_url(&git_url(t));
    format!(
        "THE BOX. A clean Linux box you reach with ssh only: `ssh -F {cfg} box '<command>'`. It has git and python3 and nothing else: no agent, no model, no key, nothing of this team. Every agent is yours, here, on this kernel. \
A command for the box goes through the exec agent `{EXEC}` (`run`) as the command `ssh` with the args `[\"-F\", \"{cfg}\", \"box\", \"<command>\"]`; its output comes back in the reply. \
(1) Make the box's clone first: `git clone -q {url} {REPO}` there (the box's git config carries the git server's credential); then every command there is `cd {REPO} && <command>`. \
(2) A worker or sub-lead whose workspace is the box gets this same form in its task, word for word: the ssh line, the clone `~/{REPO}`, that it runs nothing here. \
(3) Results come back: the output in the reply; a commit made on the box goes to the git server from the box (`git push origin HEAD:main` there; pull there before you change a file the other side pushed); pull your local clone after (`git pull --ff-only`). \
(4) Leave nothing running on the box. "
    )
}

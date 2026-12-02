//! #261: the team's lines come from its yaml alone (grant model v9: every line is a record's,
//! and the stock records hold the cap of the team's lines from the first run), the team never
//! chooses a key mode, and a boot creates, updates and grants nothing. Real kernels: the team
//! binary runs `webui --port N` in a folder with its own home, and the person (this test) acts
//! through `send`.
#![cfg(unix)]

use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use fantastic_team::tree::ROOT_ID;
use serde_json::{json, Value};
use tokio::process::{Child, Command};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_fantastic_team")
}

mod common;
use common::free_port;

/// One folder with its own home, as the app has: fantastic keeps the key mode in the home.
struct Site {
    _tmp: tempfile::TempDir,
    dir: PathBuf,
    home: PathBuf,
}

impl Site {
    fn new() -> Site {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("team");
        let home = tmp.path().join("home");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        Site {
            _tmp: tmp,
            dir,
            home,
        }
    }

    fn command(&self) -> Command {
        let mut c = Command::new(bin());
        c.current_dir(&self.dir)
            .env("HOME", &self.home)
            .env_remove("FANTASTIC_HOME")
            .stdin(Stdio::null());
        c
    }

    /// `<binary> send` in the folder: the call's ack (everything async, fantastic#795: the
    /// result is a later row), an error when the call was not accepted.
    async fn send(&self, target: &str, payload: Value) -> Result<Value, String> {
        let item = json!({"target": target, "payload": payload}).to_string();
        let out = self
            .command()
            .arg("send")
            .arg(item)
            .output()
            .await
            .map_err(|e| e.to_string())?;
        let ack: Value = serde_json::from_slice(&out.stdout).map_err(|e| {
            format!(
                "no JSON ({e}): {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )
        })?;
        if ack["status"] != "accepted" {
            return Err(format!("not accepted: {ack}"));
        }
        Ok(ack)
    }

    /// Start the kernel (`webui --port N`, which seeds the team at the first run) and wait
    /// until it answers `send`.
    async fn start(&self) -> Kernel {
        let child = self
            .command()
            .args(["webui", "--port", &free_port().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut kernel = Kernel { child };
        let until = Instant::now() + Duration::from_secs(60);
        while self
            .send(ROOT_ID, json!({"type": "reflect"}))
            .await
            .is_err()
        {
            assert!(Instant::now() < until, "the kernel never answered send");
            if let Some(s) = kernel.child.try_wait().unwrap() {
                panic!("the kernel exited early: {s}");
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        kernel
    }
}

/// How long a SIGTERM stop may take (the shell drains; base's bounded stop allows 15 s).
const STOP_BOUND: Duration = Duration::from_secs(30);

struct Kernel {
    child: Child,
}

impl Kernel {
    /// Stop it as a person does: SIGTERM, then wait (bounded) for it to exit. The records
    /// reach the disk before it does; a hang past the bound fails the test.
    async fn stop(mut self) {
        let pid = self.child.id().expect("the kernel is running");
        let st = std::process::Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .status()
            .unwrap();
        assert!(st.success(), "kill -TERM {pid}");
        let exit = tokio::time::timeout(STOP_BOUND, self.child.wait())
            .await
            .unwrap_or_else(|_| panic!("the kernel was still running {STOP_BOUND:?} after SIGTERM"))
            .unwrap();
        assert_eq!(exit.code(), Some(0), "a SIGTERM stop exits cleanly: {exit}");
    }
}

impl Site {
    /// The record at `rel` (under `.fantastic/agents/user/agents`, `""` for `user` itself), as
    /// the stopped kernel left it on disk.
    fn record(&self, rel: &str) -> Value {
        let base = self.dir.join(".fantastic/agents/user");
        let path = if rel.is_empty() {
            base.join("agent.yaml")
        } else {
            base.join("agents").join(rel).join("agent.yaml")
        };
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        serde_yaml::from_str(&text).unwrap()
    }

    /// Every agent id on disk.
    fn ids(&self) -> Vec<String> {
        fn go(at: &std::path::Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(at).into_iter().flatten().flatten() {
                let p = e.path();
                if p.join("agent.yaml").is_file() {
                    out.push(e.file_name().to_string_lossy().into_owned());
                }
                if p.join("agents").is_dir() {
                    go(&p.join("agents"), out);
                }
            }
        }
        let mut out = Vec::new();
        go(&self.dir.join(".fantastic/agents"), &mut out);
        out.sort();
        out
    }
}

/// The lines the yaml declares, on the records a boot left.
fn assert_the_declared_lines(site: &Site) {
    let leg = site.record("web/agents/team_ws");
    assert_eq!(
        leg["can"]["lead"]["call"],
        json!([
            "watch",
            "reflect",
            "history",
            "rows",
            "status",
            "send",
            "stop",
            "context_clear",
            "unembed"
        ])
    );
    assert_eq!(
        leg["can"]["user"]["call"],
        json!(["inquiries", "answer_inquiry"])
    );
    assert_eq!(leg["can"][ROOT_ID]["call"], json!(["reflect"]));
    // the stock `web` holds every line of its leg (the cap), its own verbs kept
    let web = site.record("web");
    for (target, level) in leg["can"].as_object().unwrap() {
        for v in level["call"].as_array().unwrap() {
            assert!(
                web["can"][target]["call"].as_array().unwrap().contains(v),
                "web {target} {v}: {web}"
            );
        }
    }
    // the stock `user` holds the root's reflect (the root is outside its tree)
    assert_eq!(
        site.record("")["can"][ROOT_ID],
        json!({"call": ["reflect"]})
    );
    let tasks = site.record("lead/agents/tasks");
    assert_eq!(tasks["can"]["memory"], json!({"call": ["append", "read"]}));
    let github = site.record("lead/agents/github");
    assert_eq!(
        github["can"]["github_credentials"],
        json!({"call": ["get"]})
    );
    // the key store sits under the stock credential store, out of the team's tree
    assert_eq!(
        site.record("credentials/agents/github_credentials")["handler_module"],
        "credential_store.tools"
    );
    // no record carries an old grant field
    for rel in [
        "",
        "web",
        "web/agents/team_ws",
        "lead",
        "lead/agents/tasks",
        "memory",
    ] {
        let r = site.record(rel);
        assert!(
            r.get("can_call").is_none() && r.get("callable_by").is_none(),
            "{rel}: {r}"
        );
    }
}

/// A first run seeds the lines (the calls over them are `hydrate::tests`), a second boot keeps
/// them, and the boot created nothing the person did not: no helper agent.
#[tokio::test]
async fn the_yaml_lines_hold_and_a_second_boot_keeps_them() {
    let site = Site::new();
    let kernel = site.start().await;
    kernel.stop().await;
    assert_the_declared_lines(&site);
    let ids = site.ids();
    for id in ["key_mode_setup", "setup", "probe_setup"] {
        assert!(!ids.contains(&id.to_string()), "{id} exists: {ids:?}");
    }
    // a second boot keeps every line, and creates nothing either
    let again = site.start().await;
    again.stop().await;
    assert_the_declared_lines(&site);
    assert_eq!(site.ids(), ids);
}

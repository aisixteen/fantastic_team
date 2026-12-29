//! THE REAL-MODEL PLUGS of the model twins (`gpu_cli`, `gpu_cli_ssh`, `turns`): run by hand
//! only, never in CI and never by a free run.
//!
//! The record each plug gives the team's AI agents is base's ([`fantastic_e2e::ai::backends`]:
//! `vllm`, `anthropic`, `openai`, the same variables as base's suite, `CALL_FORM` included).
//!
//! THE KEY of a vllm or openai plug is optional ([`key_env`]): a run that exports `VLLM_API_KEY`
//! (vllm) or `OPENAI_API_KEY` (openai) is keyed: its value goes into the team's environment as
//! `E2E_MODEL_KEY` and the provider's `credentials` name a ref on that variable
//! (`cli::add_provider`). One that does not is keyless and its provider names no `credentials`.
//!
//! THE SAMPLING KNOBS are base's: its plugs read them from `e2e/sampling.json` (gitignored), the
//! same file base's suite reads in its `e2e/backends/` — vllm its runner knobs, openai
//! `temperature` and `top_p`; with no file, none is sent.
//!
//! NOTHING BETWEEN THE TEAM AND THE MODEL: every plug's records name the real endpoint, so the
//! team reaches the model directly; the harness never answers, records or forwards a request.
//! What a run did is read from the team's own data: the provider's `usage`, the agents' rows.
//!
//! THE CAP (every plug): a poller reads the provider's `usage` while the run goes; past
//! `E2E_MAX_REQUESTS` (default 60 on anthropic, 200 else) it stops the team, so the run ends and
//! the test fails. `cost.json` in the run folder: tokens, requests, the model, a USD estimate when
//! `E2E_PRICE_IN_PER_MTOK` and `E2E_PRICE_OUT_PER_MTOK` are both set. It holds no key.
//!
//! WHAT THE LAUNCHER READS (team #504): the poller prints the provider's count (`  · usage …`) when
//! it changed, and each answered request of the lead (`  · request …`), base's own lines. From them
//! the run ends with one table, and with `--budget` it ends itself
//! ([`fantastic_e2e::ai::halt`], fantastic #1284).

use crate::team::Team;
use crate::Result;
use fantastic_e2e::ai::backends::Env;
use fantastic_e2e::ai::halt::Requests;
use fantastic_e2e::ai::usage;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The plugs `BACKEND` may name for a model test.
pub const BACKENDS: [&str; 3] = ["vllm", "anthropic", "openai"];

#[derive(Default)]
struct Seen {
    /// The provider's last `usage` reply.
    agents: Option<Value>,
    /// The last `usage` line printed.
    line: String,
}

/// A running real plug.
pub struct RealPlug {
    pub name: String,
    pub model: String,
    /// The endpoint the AI records name: the model's own.
    pub endpoint: String,
    pub host: String,
    /// The variable holding the key (none for a keyless server).
    pub key_env: Option<String>,
    record: Map<String, Value>,
    run_dir: PathBuf,
    cap: u64,
    served: AtomicU64,
    capped: AtomicBool,
    seen: Mutex<Seen>,
    poller: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split('/').next().unwrap_or("").to_ascii_lowercase()
}

/// The variable a plug's key is read from: always `ANTHROPIC_API_KEY` on anthropic; on vllm
/// (`VLLM_API_KEY`) and openai (`OPENAI_API_KEY`) only when `env` has it set and not empty, else
/// none (a keyless server).
fn key_env(name: &str, env: Env<'_>) -> Option<String> {
    let set = |k: &str| env(k).is_some_and(|v| !v.is_empty()).then(|| k.to_string());
    match name {
        "anthropic" => Some("ANTHROPIC_API_KEY".to_string()),
        "vllm" => set("VLLM_API_KEY"),
        "openai" => set("OPENAI_API_KEY"),
        _ => None,
    }
}

impl RealPlug {
    /// The plug `name` from this process's environment: its records name the model's own endpoint.
    ///
    /// # Errors
    /// An unknown plug, a missing variable (named).
    pub fn start(name: &str, run_dir: &Path) -> Result<Arc<Self>> {
        let process = |k: &str| crate::env(k);
        let b = fantastic_e2e::ai::backends::backend_in(name, &process, &crate::e2e_dir())?;
        let blockers = b.blockers();
        if !blockers.is_empty() {
            return Err(format!("the {name} plug cannot run here: {}", blockers.join("; ")).into());
        }
        let mut record = b.record(None, &Map::new());
        record.remove("credentials");
        let model = record["model"].as_str().unwrap_or("").to_string();
        let key_env = key_env(name, &process);
        let cap = crate::env("E2E_MAX_REQUESTS")
            .and_then(|v| v.parse().ok())
            .unwrap_or(if name == "anthropic" { 60 } else { 200 });
        Ok(Self::assemble(name, model, record, key_env, cap, run_dir))
    }

    fn assemble(
        name: &str,
        model: String,
        record: Map<String, Value>,
        key_env: Option<String>,
        cap: u64,
        run_dir: &Path,
    ) -> Arc<Self> {
        let endpoint = record["endpoint"].as_str().unwrap_or("").to_string();
        Arc::new(Self {
            name: name.into(),
            model,
            host: host_of(&endpoint),
            endpoint,
            key_env,
            record,
            run_dir: run_dir.to_path_buf(),
            cap,
            served: AtomicU64::new(0),
            capped: AtomicBool::new(false),
            seen: Mutex::default(),
            poller: Mutex::new(None),
        })
    }

    /// The fields of an AI record on this plug.
    #[must_use]
    pub fn ai_record(&self) -> Map<String, Value> {
        self.record.clone()
    }
    /// Requests the provider counted (the poller's last read).
    #[must_use]
    pub fn served(&self) -> u64 {
        self.served.load(Ordering::SeqCst)
    }
    /// The cap ended the run.
    #[must_use]
    pub fn capped(&self) -> bool {
        self.capped.load(Ordering::SeqCst)
    }
    /// The run was cut (the cap); a model error is the team's own, in its rows and log.
    #[must_use]
    pub fn errored(&self) -> bool {
        self.capped()
    }
    /// Count the agents' own `usage` while the run goes; past the cap, stop the team.
    pub fn watch(self: &Arc<Self>, team: &Team) {
        let (state, dir) = (team.state(), team.dir.clone());
        let me = self.clone();
        let task = tokio::spawn(async move {
            let mut lead = Requests::new(crate::cli::LEAD);
            loop {
                // NO EVENT: the agents' `usage` is kept by the provider agent and pushed to
                // nobody (the model is reached directly, past the harness), so the count is
                // read on a 5 s grain; the cap it guards is a failure bound
                crate::sleep(5.0).await;
                let total = me.read_usage(&state).await;
                me.served
                    .store(total["requests"].as_u64().unwrap_or(0), Ordering::SeqCst);
                me.tell(&total);
                let rows = json!({"type": "rows", "limit": 200, "after": lead.row()});
                let rows =
                    fantastic_e2e::mcp::session::call_settled(&state, crate::cli::LEAD, rows, 60.0)
                        .await;
                let rows = rows["result"]["rows"].as_array();
                for line in lead.take(rows.map_or(&[], Vec::as_slice)) {
                    println!("{line}");
                }
                if me.served() > me.cap {
                    println!("  {} plug: request cap of {} reached (E2E_MAX_REQUESTS); stopping the team", me.name, me.cap);
                    me.capped.store(true, Ordering::SeqCst);
                    // the process that runs NOW (a test may have started the team again): the
                    // one that holds the folder's lock
                    let holder = fantastic_e2e::app::lock_holder(&dir);
                    if let Some(p) = holder.and_then(|p| u32::try_from(p).ok()) {
                        fantastic_e2e::oslayer::stop_one(p);
                    }
                    return;
                }
            }
        });
        *self.poller.lock().expect("poller") = Some(task);
    }

    /// Print the provider's count `total` when it says more than the last one printed: an unchanged
    /// one is no progress of the test.
    fn tell(&self, total: &Value) {
        if total["requests"].as_u64().unwrap_or(0) == 0 {
            return;
        }
        let line = usage::line(crate::cli::PROVIDER, total);
        let mut seen = self.seen.lock().expect("seen");
        if seen.line != line {
            println!("{line}");
            seen.line = line;
        }
    }

    async fn read_usage(&self, state: &Path) -> Value {
        let u = fantastic_e2e::mcp::session::call_settled(
            state,
            crate::cli::PROVIDER,
            json!({"type": "usage"}),
            60.0,
        )
        .await;
        let r = u["result"].clone();
        if r.is_object() && r.get("error").is_none() {
            self.seen.lock().expect("seen").agents = Some(r.clone());
            r
        } else {
            self.seen
                .lock()
                .expect("seen")
                .agents
                .clone()
                .unwrap_or_else(|| json!({}))
        }
    }

    /// Read the usage once more before the team goes, write `cost.json`.
    pub async fn finish(&self, team: &Team) {
        if let Some(p) = self.poller.lock().expect("poller").take() {
            p.abort();
        }
        let total = self.read_usage(&team.state()).await;
        self.tell(&total);
        let t = self.totals();
        let _ = std::fs::write(
            self.run_dir.join("cost.json"),
            serde_json::to_string_pretty(&t).unwrap_or_default(),
        );
    }

    /// requests, tokens, the model, the USD estimate when priced: the provider's own `usage`.
    #[must_use]
    pub fn totals(&self) -> Value {
        let s = self.seen.lock().expect("seen");
        let agents = s.agents.clone().unwrap_or_else(|| json!({}));
        let count = |k: &str| agents[k].as_u64().unwrap_or(0);
        let (input, output) = (count("input_tokens"), count("output_tokens"));
        let price = |k: &str| crate::env(k).and_then(|v| v.parse::<f64>().ok());
        #[allow(clippy::cast_precision_loss)]
        let usd = match (
            price("E2E_PRICE_IN_PER_MTOK"),
            price("E2E_PRICE_OUT_PER_MTOK"),
        ) {
            (Some(i), Some(o)) => json!((input as f64 * i + output as f64 * o) / 1e6),
            _ => Value::Null,
        };
        json!({"model": self.model, "requests": self.served(), "input_tokens": input,
               "output_tokens": output, "usd_estimate": usd, "agents": agents})
    }

    /// Stop the poller.
    pub fn stop(&self) {
        if let Some(p) = self.poller.lock().expect("poller").take() {
            p.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: std::collections::BTreeMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        move |k| m.get(k).cloned()
    }

    /// The openai plug is base's: its record carries the knobs of the sampling file in the
    /// folder it reads (`temperature`, `top_p`), the run's `CALL_FORM`, and no `credentials`.
    #[test]
    fn the_openai_plug_is_bases_with_the_sampling_file() {
        let dir = std::env::temp_dir().join(format!("team-sampling-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("sampling.json"),
            r#"{"temperature": 1.0, "top_p": 0.99}"#,
        )
        .unwrap();
        let e = env_of(&[
            ("OPENAI_ENDPOINT", "http://h:1/v1"),
            ("FANTASTIC_AI_MODEL", "m"),
            ("OPENAI_API_KEY", "k"),
            ("CALL_FORM", "xml"),
        ]);
        let b = fantastic_e2e::ai::backends::backend_in("openai", &e, &dir).unwrap();
        let mut rec = b.record(None, &Map::new());
        rec.remove("credentials");
        assert_eq!(rec["handler_module"], "openai_backend.tools");
        assert_eq!(
            (rec["temperature"].as_f64(), rec["top_p"].as_f64()),
            (Some(1.0), Some(0.99))
        );
        assert_eq!(rec["call_form"], "xml");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A key is read only where one is set: vllm and openai are keyless without theirs,
    /// anthropic always reads its own.
    #[test]
    fn a_plug_is_keyed_only_by_its_own_set_variable() {
        let none = env_of(&[]);
        let empty = env_of(&[("VLLM_API_KEY", ""), ("OPENAI_API_KEY", "")]);
        let both = env_of(&[("VLLM_API_KEY", "v"), ("OPENAI_API_KEY", "o")]);
        for e in [&none, &empty] {
            assert_eq!(key_env("vllm", e), None);
            assert_eq!(key_env("openai", e), None);
        }
        assert_eq!(key_env("vllm", &both).as_deref(), Some("VLLM_API_KEY"));
        assert_eq!(key_env("openai", &both).as_deref(), Some("OPENAI_API_KEY"));
        assert_eq!(
            key_env("anthropic", &none).as_deref(),
            Some("ANTHROPIC_API_KEY")
        );
        // the other plug's variable keys nothing
        assert_eq!(key_env("openai", &env_of(&[("VLLM_API_KEY", "v")])), None);
        assert_eq!(key_env("vllm", &env_of(&[("OPENAI_API_KEY", "o")])), None);
    }

    /// A team started for the older tests is watched too: its requests are counted and capped.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_booted_team_is_watched() {
        let root = fantastic_e2e::oslayer::mkdtemp("team-e2e-unit-watch-").unwrap();
        let mut rec = Map::new();
        rec.insert("endpoint".into(), json!("http://127.0.0.1:1/v1"));
        let me = RealPlug::assemble("openai", "m".into(), rec, None, 200, &root);
        let mut t = crate::selftest::world(
            &root,
            crate::ctx::Plug::Real(me.clone()),
            "touch \"$EP\"\nwhile :; do sleep 0.05; done",
        )
        .await;
        crate::cli::boot(&mut t).await.unwrap();
        let watched = me.poller.lock().unwrap().is_some();
        me.stop();
        t.team_mut().kill().await;
        let _ = std::fs::remove_dir_all(&root);
        assert!(watched, "nothing counts or caps the team's requests");
    }

    /// The cap stops the team that runs when it is reached, not the process of an earlier start.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn the_cap_stops_a_team_started_again() {
        let root = fantastic_e2e::oslayer::mkdtemp("team-e2e-unit-cap-").unwrap();
        let mut rec = Map::new();
        rec.insert("endpoint".into(), json!("http://127.0.0.1:1/v1"));
        let me = RealPlug::assemble("openai", "m".into(), rec, None, 1, &root);
        // the stand-in answers no `usage`: the last one read stands, past the cap
        me.seen.lock().unwrap().agents = Some(json!({"requests": 2}));
        let mut t = crate::selftest::world(
            &root,
            crate::ctx::Plug::Real(me.clone()),
            "mkdir -p .fantastic; echo \"pid: $$\" > .fantastic/lock.yaml; touch \"$EP\"\nwhile :; do sleep 0.05; done",
        )
        .await;
        crate::cli::boot(&mut t).await.unwrap();
        t.team_mut().stop().await;
        t.team_mut().start_headless().await.unwrap();
        let end = crate::now() + 30.0;
        while crate::now() < end && !me.capped() {
            crate::sleep(0.05).await;
        }
        let capped = me.capped();
        let end = crate::now() + 5.0;
        while crate::now() < end && t.team_mut().running() {
            crate::sleep(0.05).await;
        }
        let running = t.team_mut().running();
        me.stop();
        t.team_mut().kill().await;
        let _ = std::fs::remove_dir_all(&root);
        assert!(capped, "the cap is reached");
        assert!(!running, "the team started again still runs past the cap");
    }

    /// The openai plug's provider shape: `openai` keyless, `openai_keyed` with a key, as vllm's.
    #[test]
    fn an_openai_plug_gives_its_provider_shape() {
        let e = env_of(&[
            ("OPENAI_ENDPOINT", "http://h:1/v1"),
            ("FANTASTIC_AI_MODEL", "m"),
            ("OPENAI_API_KEY", "k"),
        ]);
        let rec = fantastic_e2e::ai::backends::backend_in("openai", &e, &std::env::temp_dir())
            .unwrap()
            .record(None, &Map::new());
        let dir = std::env::temp_dir();
        for (key, shape) in [
            (None, "openai"),
            (Some("OPENAI_API_KEY".to_string()), "openai_keyed"),
        ] {
            let me = RealPlug::assemble("openai", "m".into(), rec.clone(), key, 200, &dir);
            let vars = crate::ctx::provides_vars(&crate::ctx::Plug::Real(me.clone()));
            assert_eq!(vars["provider_shape"], shape);
            assert_eq!(
                (vars["model_name"].as_str(), me.host.as_str()),
                ("m", "h:1")
            );
            me.stop();
        }
    }
}

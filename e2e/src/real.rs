//! THE REAL-MODEL PLUGS of the model twins (`gpu_cli`, `gpu_cli_ssh`, `turns`): run by hand
//! only, never in CI and never by a free run.
//!
//! The record each plug gives the team's AI agents is base's ([`fantastic_e2e::ai::backends`]:
//! `vllm`, `anthropic`, the same variables as base's suite), but for `openai` (an
//! OpenAI-compatible server in RAW mode, `openai_backend.tools`), which base's registry does not
//! list: that one is built here from `OPENAI_ENDPOINT`, `FANTASTIC_AI_MODEL`, `MAX_TOKENS`,
//! `OPENAI_TEMPERATURE`, `OPENAI_STOP`.
//!
//! THE KEY of a vllm or openai plug is optional ([`key_env`]): a run that exports `VLLM_API_KEY`
//! (vllm) or `OPENAI_API_KEY` (openai) is keyed: its value goes into the team's environment as
//! `E2E_MODEL_KEY` and the provider's `credentials` name a ref on that variable
//! (`cli::add_provider`). One that does not is keyless and its provider names no `credentials`.
//!
//! THE VLLM KNOBS are base's (`sampling.default.json` in the `fantastic-e2e` checkout), with a
//! local `e2e/sampling.json` (gitignored) laid over them for a knob sweep.
//!
//! NOTHING BETWEEN THE TEAM AND THE MODEL: every plug's records name the real endpoint, so the
//! team reaches the model directly; the harness never answers, records or forwards a request.
//! What a run did is read from the team's own data: the provider's `usage`, the agents' rows.
//!
//! THE CAP (every plug): a poller reads the provider's `usage` while the run goes; past
//! `E2E_MAX_REQUESTS` (default 60 on anthropic, 200 else) it stops the team, so the run ends and
//! the test fails. `cost.json` in the run folder: tokens, requests, the model, a USD estimate when
//! `E2E_PRICE_IN_PER_MTOK` and `E2E_PRICE_OUT_PER_MTOK` are both set. It holds no key.

use crate::team::Team;
use crate::Result;
use fantastic_e2e::ai::backends::Env;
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

/// The openai plug's record from `env` (a variable set to empty is unset).
fn openai_record(env: Env<'_>) -> Result<Map<String, Value>> {
    let env = |k: &str| env(k).filter(|v| !v.is_empty());
    let ep = env("OPENAI_ENDPOINT")
        .ok_or("OPENAI_ENDPOINT is unset: the server's base URL up to /v1; no host is guessed")?;
    let model = env("FANTASTIC_AI_MODEL")
        .ok_or("FANTASTIC_AI_MODEL is unset: the served model's name")?;
    let mut r = Map::new();
    r.insert("handler_module".into(), json!("openai_backend.tools"));
    r.insert("model".into(), json!(model));
    r.insert("endpoint".into(), json!(ep.trim_end_matches('/')));
    let cap: u64 = match env("MAX_TOKENS") {
        Some(v) => v
            .parse()
            .map_err(|_| format!("MAX_TOKENS must be a positive number of tokens, got {v:?}"))?,
        None => fantastic_e2e::suite::THINK_BUDGET,
    };
    r.insert("max_tokens".into(), json!(cap));
    if let Some(t) = env("OPENAI_TEMPERATURE") {
        let f: f64 = t
            .parse()
            .map_err(|_| format!("OPENAI_TEMPERATURE must be a number, got {t:?}"))?;
        r.insert("temperature".into(), json!(f));
    }
    if let Some(s) = env("OPENAI_STOP") {
        let v: Value = serde_json::from_str(&s)
            .map_err(|_| format!("OPENAI_STOP must be a JSON list of strings, got {s:?}"))?;
        r.insert("stop".into(), v);
    }
    Ok(r)
}

/// The local sampling sweep: `e2e/sampling.json` (gitignored), laid over base's knobs; only the
/// runner knobs base's vllm plug takes from its `sampling.default.json` (a null is skipped).
fn local_sampling() -> Map<String, Value> {
    let Ok(text) = std::fs::read_to_string(crate::e2e_dir().join("sampling.json")) else {
        return Map::new();
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(m)) => m
            .into_iter()
            .filter(|(k, v)| {
                ["no_repeat_ngram_size", "repetition_penalty"].contains(&k.as_str()) && !v.is_null()
            })
            .collect(),
        _ => Map::new(),
    }
}

impl RealPlug {
    /// The plug `name` from this process's environment: its records name the model's own endpoint.
    ///
    /// # Errors
    /// An unknown plug, a missing variable (named).
    pub fn start(name: &str, run_dir: &Path) -> Result<Arc<Self>> {
        let process = |k: &str| crate::env(k);
        let record = if name == "openai" {
            openai_record(&process)?
        } else {
            let b = fantastic_e2e::ai::backends::backend(Some(name))?;
            let blockers = b.blockers();
            if !blockers.is_empty() {
                return Err(
                    format!("the {name} plug cannot run here: {}", blockers.join("; ")).into(),
                );
            }
            let mut r = b.record(None, &Map::new());
            r.remove("credentials");
            if name == "vllm" {
                r.extend(local_sampling());
            }
            r
        };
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
        let state = team.state();
        let pid = team.pid();
        let me = self.clone();
        let task = tokio::spawn(async move {
            loop {
                // NO EVENT: the agents' `usage` is kept by the provider agent and pushed to
                // nobody (the model is reached directly, past the harness), so the count is
                // read on a 5 s grain; the cap it guards is a failure bound
                crate::sleep(5.0).await;
                let total = me.read_usage(&state).await;
                me.served
                    .store(total["requests"].as_u64().unwrap_or(0), Ordering::SeqCst);
                if me.served() > me.cap {
                    println!("  {} plug: request cap of {} reached (E2E_MAX_REQUESTS); stopping the team", me.name, me.cap);
                    me.capped.store(true, Ordering::SeqCst);
                    if let Some(p) = pid {
                        fantastic_e2e::oslayer::stop_one(p);
                    }
                    return;
                }
            }
        });
        *self.poller.lock().expect("poller") = Some(task);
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
        let _ = self.read_usage(&team.state()).await;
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
        let m: std::collections::BTreeMap<String, String> =
            pairs.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect();
        move |k| m.get(k).cloned()
    }

    /// The openai plug names its endpoint and model, never guesses them.
    #[test]
    fn an_openai_endpoint_and_model_are_named_never_guessed() {
        let err = openai_record(&env_of(&[])).unwrap_err().to_string();
        assert!(err.starts_with("OPENAI_ENDPOINT is unset"), "{err}");
        let err = openai_record(&env_of(&[("OPENAI_ENDPOINT", "http://h:1/v1")])).unwrap_err().to_string();
        assert!(err.starts_with("FANTASTIC_AI_MODEL is unset"), "{err}");
        // an EMPTY variable is unset
        let e = env_of(&[("OPENAI_ENDPOINT", ""), ("FANTASTIC_AI_MODEL", "m")]);
        assert!(openai_record(&e).unwrap_err().to_string().starts_with("OPENAI_ENDPOINT is unset"));
    }

    /// The openai record: its bundle, model, endpoint (no trailing slash), budget and knobs; it
    /// names no `credentials` (the key goes on the provider by `add_provider`).
    #[test]
    fn an_openai_record_carries_its_endpoint_budget_and_knobs() {
        let base = [("OPENAI_ENDPOINT", "http://h:1/v1/"), ("FANTASTIC_AI_MODEL", "m")];
        let rec = openai_record(&env_of(&base)).unwrap();
        assert_eq!(rec["handler_module"], "openai_backend.tools");
        assert_eq!((rec["model"].as_str(), rec["endpoint"].as_str()), (Some("m"), Some("http://h:1/v1")));
        assert_eq!(rec["max_tokens"].as_u64(), Some(fantastic_e2e::suite::THINK_BUDGET));
        for k in ["temperature", "stop", "credentials"] {
            assert!(rec.get(k).is_none(), "{k}");
        }
        let knobs = [
            base[0],
            base[1],
            ("MAX_TOKENS", "1000"),
            ("OPENAI_TEMPERATURE", "0.5"),
            ("OPENAI_STOP", r#"["</s>"]"#),
            ("OPENAI_API_KEY", "k"),
        ];
        let rec = openai_record(&env_of(&knobs)).unwrap();
        assert_eq!(rec["max_tokens"].as_u64(), Some(1000));
        assert_eq!(rec["temperature"], json!(0.5));
        assert_eq!(rec["stop"], json!(["</s>"]));
        assert!(rec.get("credentials").is_none(), "a key names no credentials on the plug's record");
        for (k, v, why) in [
            ("MAX_TOKENS", "lots", "MAX_TOKENS must be a positive number"),
            ("OPENAI_TEMPERATURE", "warm", "OPENAI_TEMPERATURE must be a number"),
            ("OPENAI_STOP", "</s>", "OPENAI_STOP must be a JSON list"),
        ] {
            let err = openai_record(&env_of(&[base[0], base[1], (k, v)])).unwrap_err().to_string();
            assert!(err.starts_with(why), "{k}: {err}");
        }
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
        assert_eq!(key_env("anthropic", &none).as_deref(), Some("ANTHROPIC_API_KEY"));
        // the other plug's variable keys nothing
        assert_eq!(key_env("openai", &env_of(&[("VLLM_API_KEY", "v")])), None);
        assert_eq!(key_env("vllm", &env_of(&[("OPENAI_API_KEY", "o")])), None);
    }

    /// The openai plug's provider shape: `openai` keyless, `openai_keyed` with a key, as vllm's.
    #[test]
    fn an_openai_plug_gives_its_provider_shape() {
        let rec = openai_record(&env_of(&[("OPENAI_ENDPOINT", "http://h:1/v1"), ("FANTASTIC_AI_MODEL", "m")])).unwrap();
        let dir = std::env::temp_dir();
        for (key, shape) in [(None, "openai"), (Some("OPENAI_API_KEY".to_string()), "openai_keyed")] {
            let me = RealPlug::assemble("openai", "m".into(), rec.clone(), key, 200, &dir);
            let vars = crate::ctx::provides_vars(&crate::ctx::Plug::Real(me.clone()));
            assert_eq!(vars["provider_shape"], shape);
            assert_eq!((vars["model_name"].as_str(), me.host.as_str()), ("m", "h:1"));
            me.stop();
        }
    }
}

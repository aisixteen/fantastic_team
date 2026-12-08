//! THE REAL-MODEL PLUGS of the model twins (`gpu_cli`, `gpu_cli_ssh`, `turns`): run by hand
//! only, never in CI and never by a free run.
//!
//! The record each plug gives the team's AI agents is base's ([`fantastic_e2e::ai::backends`]:
//! `vllm`, `anthropic`, the same variables as base's suite), but for `openai` (an
//! OpenAI-compatible server in RAW mode, `openai_backend.tools`), which base's registry does not
//! list: that one is built here from `OPENAI_ENDPOINT`, `FANTASTIC_AI_MODEL`, `MAX_TOKENS`,
//! `OPENAI_TEMPERATURE`, `OPENAI_STOP`.
//!
//! THE VLLM KNOBS are base's (`sampling.default.json` in the `fantastic-e2e` checkout), with a
//! local `e2e/sampling.json` (gitignored) laid over them for a knob sweep.
//!
//! THE ANTHROPIC RELAY (the turns tier): the records point at a recording relay on 127.0.0.1
//! that forwards to `ANTHROPIC_ENDPOINT` with the team's own `x-api-key` and passes the reply
//! back; it records every body and key (a probe checks the key went ONLY as `x-api-key`), counts
//! the usage, and answers 429 past `E2E_MAX_REQUESTS` (default 60), so a loop cannot run up the
//! bill. It never stores the key.
//!
//! THE SETUP PRELUDE (every plug): a test whose lead makes agents by its own calls (so they inherit
//! the provider line only the lead holds) has the lead's first completions played from the
//! scripted twin's script, in the provider's own wire form ([`RealPlug::set_prelude`]); then every
//! request goes to the real model. For that the records point at the relay on every plug (vllm and
//! openai too, when the test asks: `start` with `relay`): it forwards what the prelude does not answer.
//!
//! THE CAP on vllm/openai: a poller reads the provider's `usage` while the run goes; past
//! `E2E_MAX_REQUESTS` (default 200) it stops the team, so the run ends and the test fails.
//! `cost.json` in the run folder: tokens, requests, the model, a USD estimate when
//! `E2E_PRICE_IN_PER_MTOK` and `E2E_PRICE_OUT_PER_MTOK` are both set. It holds no key.

use crate::scripted::Scripted;
use crate::team::Team;
use crate::Result;
use fantastic_e2e::mocks::httpd::{Conn, Handled, Request, Server};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The plugs `BACKEND` may name for a model test.
pub const BACKENDS: [&str; 3] = ["vllm", "anthropic", "openai"];

#[derive(Default)]
struct Seen {
    bodies: Vec<String>,
    keys: Vec<Option<String>>,
    input: u64,
    output: u64,
    agents: Option<Value>,
}

/// A running real plug.
pub struct RealPlug {
    pub name: String,
    pub model: String,
    /// The endpoint the AI records name (the relay's, for anthropic).
    pub endpoint: String,
    pub host: String,
    /// The variable holding the key (none for a keyless server).
    pub key_env: Option<String>,
    record: Map<String, Value>,
    run_dir: PathBuf,
    cap: u64,
    served: AtomicU64,
    capped: AtomicBool,
    failed: AtomicBool,
    seen: Mutex<Seen>,
    relay: Mutex<Option<Server>>,
    /// The lead's setup turns, played in place of the model until [`RealPlug::end_prelude`].
    prelude: Mutex<Option<Arc<Scripted>>>,
    poller: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split('/').next().unwrap_or("").to_ascii_lowercase()
}

/// `http://host:port` of a URL.
fn origin_of(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("http", url));
    format!("{scheme}://{}", rest.split('/').next().unwrap_or(""))
}

/// The path of a URL (`/v1/messages`, `/v1`), none: empty.
fn path_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.find('/').map_or(String::new(), |i| rest[i..].to_string())
}

/// The OpenAI-compatible stream of one answer (`chat.completion.chunk`s, the usage chunk, `[DONE]`).
#[must_use]
pub fn openai_frames(text: &str, model: &str) -> String {
    let id = format!("chatcmpl-{}", fantastic_e2e::fixtures::token_hex(16));
    let chunk = |delta: Value, finish: Value| {
        format!(
            "data: {}\n\n",
            json!({"id": id, "object": "chat.completion.chunk", "created": 0, "model": model,
                   "choices": [{"index": 0, "delta": delta, "logprobs": null, "finish_reason": finish}]})
        )
    };
    let mut out = chunk(json!({"role": "assistant", "content": ""}), Value::Null);
    let c: Vec<char> = text.chars().collect();
    let mid = c.len() / 2;
    for part in [c[..mid].iter().collect::<String>(), c[mid..].iter().collect::<String>()] {
        if !part.is_empty() {
            out += &chunk(json!({"content": part}), Value::Null);
        }
    }
    out += &chunk(json!({}), json!("stop"));
    out += &format!(
        "data: {}\n\n",
        json!({"id": id, "object": "chat.completion.chunk", "created": 0, "model": model, "choices": [],
               "usage": {"prompt_tokens": 10, "completion_tokens": (text.chars().count() / 4).max(1),
                         "total_tokens": 10 + (text.chars().count() / 4).max(1)}})
    );
    out + "data: [DONE]\n\n"
}

fn openai_record() -> Result<Map<String, Value>> {
    let ep = crate::env("OPENAI_ENDPOINT")
        .ok_or("OPENAI_ENDPOINT is unset: the server's base URL up to /v1; no host is guessed")?;
    let model = crate::env("FANTASTIC_AI_MODEL")
        .ok_or("FANTASTIC_AI_MODEL is unset: the served model's name")?;
    let mut r = Map::new();
    r.insert("handler_module".into(), json!("openai_backend.tools"));
    r.insert("model".into(), json!(model));
    r.insert("endpoint".into(), json!(ep.trim_end_matches('/')));
    let cap: u64 = match crate::env("MAX_TOKENS") {
        Some(v) => v
            .parse()
            .map_err(|_| format!("MAX_TOKENS must be a positive number of tokens, got {v:?}"))?,
        None => fantastic_e2e::suite::THINK_BUDGET,
    };
    r.insert("max_tokens".into(), json!(cap));
    if let Some(t) = crate::env("OPENAI_TEMPERATURE") {
        let f: f64 = t
            .parse()
            .map_err(|_| format!("OPENAI_TEMPERATURE must be a number, got {t:?}"))?;
        r.insert("temperature".into(), json!(f));
    }
    if let Some(s) = crate::env("OPENAI_STOP") {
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
    /// The plug `name` from this process's environment; `relay`: the records point at the
    /// relay (always so on anthropic), which a setup prelude is played through.
    ///
    /// # Errors
    /// An unknown plug, a missing variable (named), a relay that cannot start.
    pub async fn start(name: &str, run_dir: &Path, relay: bool) -> Result<Arc<Self>> {
        let record = if name == "openai" {
            openai_record()?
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
        let upstream = record["endpoint"].as_str().unwrap_or("").to_string();
        let key_env = match name {
            "anthropic" => Some("ANTHROPIC_API_KEY".to_string()),
            "vllm" => crate::env("VLLM_API_KEY").map(|_| "VLLM_API_KEY".to_string()),
            _ => None,
        };
        let cap = crate::env("E2E_MAX_REQUESTS")
            .and_then(|v| v.parse().ok())
            .unwrap_or(if name == "anthropic" { 60 } else { 200 });
        Self::assemble(name, model, record, upstream, key_env, cap, run_dir, relay).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn assemble(
        name: &str,
        model: String,
        mut record: Map<String, Value>,
        upstream: String,
        key_env: Option<String>,
        cap: u64,
        run_dir: &Path,
        relay: bool,
    ) -> Result<Arc<Self>> {
        // the relay (anthropic, or a plug a prelude is played on): the records point at it
        let cell: Arc<std::sync::OnceLock<Arc<Self>>> = Arc::new(std::sync::OnceLock::new());
        let mut relay_server = None;
        let mut endpoint = upstream.clone();
        if name == "anthropic" || relay {
            let (c2, up) = (cell.clone(), upstream.clone());
            let server = Server::start(None, move |req: Request, conn: Conn| -> Handled {
                let (me, up) = (c2.get().cloned(), up.clone());
                Box::pin(async move {
                    if let Some(me) = me {
                        me.relay_one(req, conn, &up).await;
                    }
                })
            })
            .await?;
            endpoint = format!("http://127.0.0.1:{}{}", server.port, path_of(&upstream));
            record.insert("endpoint".into(), json!(endpoint));
            relay_server = Some(server);
        }
        let me = Arc::new(Self {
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
            failed: AtomicBool::new(false),
            seen: Mutex::default(),
            relay: Mutex::new(relay_server),
            prelude: Mutex::new(None),
            poller: Mutex::new(None),
        });
        let _ = cell.set(me.clone());
        Ok(me)
    }

    /// The lead's setup turns in place of the model: the first completions are answered from
    /// `script` (in the provider's wire form), until [`RealPlug::end_prelude`].
    pub fn set_prelude(&self, script: Arc<Scripted>) {
        *self.prelude.lock().expect("prelude") = Some(script);
    }

    /// The prelude, while there is one.
    #[must_use]
    pub fn prelude(&self) -> Option<Arc<Scripted>> {
        self.prelude.lock().expect("prelude").clone()
    }

    /// From now on every request goes to the real model.
    pub fn end_prelude(&self) {
        if let Some(p) = self.prelude.lock().expect("prelude").take() {
            p.stop();
        }
    }

    /// Is this request one completion pass (a POST of the plug's wire)?
    fn is_completion(&self, req: &Request) -> bool {
        req.method == "POST"
            && if self.name == "anthropic" {
                req.path.ends_with("/v1/messages")
            } else {
                req.path.ends_with("/chat/completions")
            }
    }

    /// Answer a completion from the prelude; true when it did.
    async fn answer_from_prelude(&self, req: &Request, conn: &mut Conn) -> bool {
        let Some(pre) = self.prelude() else {
            return false;
        };
        let raw = String::from_utf8_lossy(&req.body).to_string();
        let key = req.header("x-api-key").map(str::to_string);
        let Some((text, thinking)) = pre.play(&raw, key).await else {
            return false;
        };
        let (data, ctype) = if self.name == "anthropic" {
            (crate::scripted::stream_frames(&text, &self.model, thinking.as_deref()), "text/event-stream; charset=utf-8")
        } else {
            (openai_frames(&text, &self.model), "text/event-stream; charset=utf-8")
        };
        let _ = conn.bytes(200, Some(ctype), data.as_bytes(), &[]).await;
        true
    }

    /// Pass a request to the real server as it came, the answer back as it comes (vllm, openai).
    async fn pass(&self, req: Request, mut conn: Conn, upstream: &str) {
        use futures_util::StreamExt;
        let url = format!("{}{}", origin_of(upstream), req.path);
        let method = reqwest::Method::from_bytes(req.method.as_bytes()).unwrap_or(reqwest::Method::GET);
        let mut rb = reqwest::Client::new().request(method, url).body(req.body.clone());
        for (k, v) in &req.headers {
            if !["host", "content-length", "connection", "transfer-encoding", "accept-encoding"].contains(&k.as_str()) {
                rb = rb.header(k, v);
            }
        }
        match rb.send().await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                let ctype = resp
                    .headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("application/json")
                    .to_string();
                if conn.chunked_head(status, &[("Content-Type".into(), ctype)]).await.is_err() {
                    return;
                }
                let mut body = resp.bytes_stream();
                while let Some(Ok(b)) = body.next().await {
                    if conn.chunk(&b).await.is_err() {
                        return;
                    }
                }
                let _ = conn.finish().await;
            }
            Err(e) => {
                self.failed.store(true, Ordering::SeqCst);
                let _ = conn.json(502, &json!({"error": {"message": e.to_string()}}), &[]).await;
            }
        }
    }

    async fn relay_one(self: Arc<Self>, req: Request, mut conn: Conn, upstream: &str) {
        if self.is_completion(&req) && self.answer_from_prelude(&req, &mut conn).await {
            return;
        }
        if self.name != "anthropic" {
            self.pass(req, conn, upstream).await;
            return;
        }
        // the model's own limits (`GET /v1/models/<id>`, read once for the context window):
        // passed through with the agent's headers, outside the cap and the recorded bodies
        // the relay is addressed by the upstream's own path (a meter's `/m/<tag>` prefix
        // included), so the request's path is the upstream's
        if req.method == "GET" && req.path.contains("/v1/models/") {
            let url = format!("{}{}", origin_of(upstream), req.path);
            let mut rb = reqwest::Client::new().get(url);
            for (k, v) in &req.headers {
                if ["x-api-key", "anthropic-version", "anthropic-beta"].contains(&k.as_str()) {
                    rb = rb.header(k, v);
                }
            }
            match rb.send().await {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    let body = resp.bytes().await.map(|b| b.to_vec()).unwrap_or_default();
                    let _ = conn.bytes(status, Some("application/json"), &body, &[]).await;
                }
                Err(e) => {
                    let _ = conn.json(502, &json!({"type": "error", "error": {"type": "api_error", "message": e.to_string()}}), &[]).await;
                }
            }
            return;
        }
        if req.method != "POST" {
            let _ = conn.json(404, &json!({"type": "error", "error": {"type": "not_found_error", "message": "no"}}), &[]).await;
            return;
        }
        let n = self.served.fetch_add(1, Ordering::SeqCst) + 1;
        if n > self.cap {
            self.capped.store(true, Ordering::SeqCst);
            let _ = conn.json(429, &json!({"type": "error", "error": {"type": "rate_limit_error", "message": "E2E_MAX_REQUESTS reached"}}), &[]).await;
            return;
        }
        {
            let mut s = self.seen.lock().expect("seen");
            s.bodies
                .push(String::from_utf8_lossy(&req.body).to_string());
            s.keys.push(req.header("x-api-key").map(str::to_string));
        }
        let client = reqwest::Client::new();
        let mut rb = client.post(upstream).body(req.body.clone());
        for (k, v) in &req.headers {
            if ![
                "host",
                "content-length",
                "connection",
                "transfer-encoding",
                "accept-encoding",
            ]
            .contains(&k.as_str())
            {
                rb = rb.header(k, v);
            }
        }
        match rb.send().await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                let ctype = resp
                    .headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("application/json")
                    .to_string();
                let body = resp.bytes().await.map(|b| b.to_vec()).unwrap_or_default();
                if status >= 400 {
                    self.failed.store(true, Ordering::SeqCst);
                }
                self.count_usage(&String::from_utf8_lossy(&body));
                let _ = conn.bytes(status, Some(&ctype), &body, &[]).await;
            }
            Err(e) => {
                self.failed.store(true, Ordering::SeqCst);
                let _ = conn.json(502, &json!({"type": "error", "error": {"type": "api_error", "message": e.to_string()}}), &[]).await;
            }
        }
    }

    fn count_usage(&self, sse: &str) {
        let mut s = self.seen.lock().expect("seen");
        for line in sse.lines() {
            let Some(d) = line.strip_prefix("data: ") else {
                continue;
            };
            let Ok(v) = serde_json::from_str::<Value>(d) else {
                continue;
            };
            if v["type"] == "message_start" {
                s.input += v["message"]["usage"]["input_tokens"].as_u64().unwrap_or(0);
            } else if v["type"] == "message_delta" {
                s.output += v["usage"]["output_tokens"].as_u64().unwrap_or(0);
            }
        }
    }

    /// The fields of an AI record on this plug.
    #[must_use]
    pub fn ai_record(&self) -> Map<String, Value> {
        self.record.clone()
    }
    /// Requests the plug saw (relay) or the agents counted (poller).
    #[must_use]
    pub fn served(&self) -> u64 {
        self.served.load(Ordering::SeqCst)
    }
    /// The cap ended the run.
    #[must_use]
    pub fn capped(&self) -> bool {
        self.capped.load(Ordering::SeqCst)
    }
    /// Capped, or an upstream error.
    #[must_use]
    pub fn errored(&self) -> bool {
        self.capped() || self.failed.load(Ordering::SeqCst)
    }
    /// The relay's request bodies (none on a direct plug).
    #[must_use]
    pub fn raw_bodies(&self) -> Option<Vec<String>> {
        (self.name == "anthropic").then(|| self.seen.lock().expect("seen").bodies.clone())
    }
    /// The relay's `x-api-key`s.
    #[must_use]
    pub fn keys(&self) -> Vec<Option<String>> {
        self.seen.lock().expect("seen").keys.clone()
    }

    /// Count the agents' own `usage` while the run goes; past the cap, stop the team.
    pub fn watch(self: &Arc<Self>, team: &Team) {
        let state = team.state();
        let pid = team.pid();
        let me = self.clone();
        let task = tokio::spawn(async move {
            loop {
                // NO EVENT: the agents' `usage` is kept by the provider agent and pushed to
                // nobody (a vllm/openai model is reached directly, past the harness), so the
                // count is read on a 5 s grain; the cap it guards is a failure bound
                crate::sleep(5.0).await;
                let total = me.read_usage(&state).await;
                if me.name != "anthropic" {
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

    /// requests, tokens, the model, the USD estimate when priced, the agents' own usage.
    #[must_use]
    pub fn totals(&self) -> Value {
        let s = self.seen.lock().expect("seen");
        let price = |k: &str| crate::env(k).and_then(|v| v.parse::<f64>().ok());
        #[allow(clippy::cast_precision_loss)]
        let usd = match (
            price("E2E_PRICE_IN_PER_MTOK"),
            price("E2E_PRICE_OUT_PER_MTOK"),
        ) {
            (Some(i), Some(o)) => json!((s.input as f64 * i + s.output as f64 * o) / 1e6),
            _ => Value::Null,
        };
        json!({"model": self.model, "requests": self.served(), "replies": s.bodies.len(), "input_tokens": s.input,
               "output_tokens": s.output, "usd_estimate": usd, "agents": s.agents})
    }

    /// Stop the relay and the poller.
    pub fn stop(&self) {
        if let Some(s) = self.relay.lock().expect("relay").take() {
            s.stop();
        }
        self.end_prelude();
        if let Some(p) = self.poller.lock().expect("poller").take() {
            p.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A prelude is answered in each plug's wire form, then the request goes upstream.
    #[tokio::test]
    async fn the_prelude_answers_then_the_upstream_does() {
        let up = fantastic_e2e::mocks::Mock::vllm("m").await.expect("mock");
        up.reply(&["from upstream"]);
        for name in ["vllm", "anthropic"] {
            let (path, upstream) = if name == "vllm" {
                ("/v1/chat/completions", format!("{}/v1", up.url()))
            } else {
                ("/v1/messages", format!("{}/v1/messages", up.url()))
            };
            let dir = std::env::temp_dir();
            let me = RealPlug::assemble(name, "m".into(), Map::new(), upstream, None, 60, &dir, true).await.expect("plug");
            let script = vec![json!({"calls": [{"name": "done"}]})];
            me.set_prelude(Scripted::start(script, Map::new()).await.expect("script"));
            let body = json!({"model": "m", "stream": true, "messages": [{"role": "user", "content": "hi"}]});
            let url = format!("http://127.0.0.1:{}{path}", me.relay.lock().unwrap().as_ref().unwrap().port);
            let post = || reqwest::Client::new().post(&url).body(body.to_string()).send();
            let first = post().await.expect("first").text().await.expect("text");
            assert!(first.contains("done"), "{name}: {first}");
            me.end_prelude();
            if name == "vllm" {
                let second = post().await.expect("second").text().await.expect("text");
                assert!(second.contains("pstream"), "{second}");
            }
            me.stop();
        }
        up.stop();
    }
}

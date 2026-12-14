//! WHAT A TEAM PROBE GETS: its run folder, the plug that answers the model, the fake forge,
//! the team it starts, the fake keys. Made once per probe from base's [`Ctx`]; [`run`] closes
//! it (team, plug, forge) whatever the probe's end.

use crate::check::V;
use crate::forge::{self, Forge};
use crate::real::RealPlug;
use crate::scripted::{self, Scripted};
use crate::team::Team;
use crate::Result;
use fantastic_e2e::probe::Ctx;
use fantastic_e2e::verdict::Outcome;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

/// What answers the team's model calls.
#[derive(Clone)]
pub enum Plug {
    /// A script (free).
    Scripted(Arc<Scripted>),
    /// A real model (by hand only).
    Real(Arc<RealPlug>),
}

impl Plug {
    /// The fields of an AI record that talks to this plug.
    #[must_use]
    pub fn ai_record(&self) -> Map<String, Value> {
        match self {
            Self::Scripted(s) => {
                let mut m = Map::new();
                m.insert("handler_module".into(), json!("anthropic_backend.tools"));
                m.insert("model".into(), json!(scripted::MODEL));
                m.insert("endpoint".into(), json!(s.endpoint()));
                // the call form the script's turns are written in (scripted.rs renders them in it)
                if let Some(f) = crate::env("CALL_FORM") {
                    m.insert("call_form".into(), json!(f));
                }
                m
            }
            Self::Real(r) => r.ai_record(),
        }
    }
    /// What the lead's `model` field takes.
    #[must_use]
    pub fn model_name(&self) -> String {
        match self {
            Self::Scripted(_) => scripted::MODEL.into(),
            Self::Real(r) => r.model.clone(),
        }
    }
    /// The endpoint the AI records name.
    #[must_use]
    pub fn endpoint(&self) -> String {
        match self {
            Self::Scripted(s) => s.endpoint(),
            Self::Real(r) => r.endpoint.clone(),
        }
    }
    /// The endpoint's `host:port` (the credential ref's host).
    #[must_use]
    pub fn host(&self) -> String {
        match self {
            Self::Scripted(s) => s.host(),
            Self::Real(r) => r.host.clone(),
        }
    }
    /// Do the agents read a key from the credential store?
    #[must_use]
    pub fn keyed(&self) -> bool {
        match self {
            Self::Scripted(_) => true,
            Self::Real(r) => r.key_env.is_some(),
        }
    }
    /// A real model answers.
    #[must_use]
    pub fn real(&self) -> bool {
        matches!(self, Self::Real(_))
    }
    /// The variable holding the real key (none for a script or a keyless server).
    #[must_use]
    pub fn key_env(&self) -> Option<String> {
        match self {
            Self::Scripted(_) => None,
            Self::Real(r) => r.key_env.clone(),
        }
    }
    /// The run went wrong on the plug's side (a script overrun, a capped or failed model).
    #[must_use]
    pub fn errored(&self) -> bool {
        match self {
            Self::Scripted(s) => s.errored(),
            Self::Real(r) => r.errored(),
        }
    }
    /// Stop serving.
    pub fn stop(&self) {
        match self {
            Self::Scripted(s) => s.stop(),
            Self::Real(r) => r.stop(),
        }
    }
}

/// The request knobs (fantastic#632): a CHAT's own; a provider record refuses them.
pub const KNOBS: [&str; 12] = [
    "temperature",
    "top_p",
    "top_k",
    "min_p",
    "effort",
    "presence_penalty",
    "frequency_penalty",
    "repetition_penalty",
    "no_repeat_ngram_size",
    "seed",
    "stop",
    "max_tokens",
];

/// A plug's AI record as (the provider's fields, the chat's request knobs).
#[must_use]
pub fn split_knobs(rec: &Map<String, Value>) -> (Map<String, Value>, Map<String, Value>) {
    let mut p = Map::new();
    let mut k = Map::new();
    for (a, b) in rec {
        if KNOBS.contains(&a.as_str()) {
            k.insert(a.clone(), b.clone());
        } else {
            p.insert(a.clone(), b.clone());
        }
    }
    (p, k)
}

/// The fake keys of a run: the model key, an app id, a throwaway app PEM.
#[derive(Debug, Clone, Default)]
pub struct Keys {
    pub model_key: String,
    pub app_id: String,
    pub pem: String,
    pub pem_chunk: String,
}

/// One team probe's world.
pub struct TeamCtx {
    /// `group/id`.
    pub name: String,
    /// The test dir.
    pub dir: PathBuf,
    /// The `test.yaml`.
    pub doc: Map<String, Value>,
    /// The run folder (gitignored: it holds model output).
    pub run_dir: PathBuf,
    /// The team binary.
    pub binary: PathBuf,
    pub plug: Plug,
    pub forge: Forge,
    /// The marks a setup step and a script are filled with.
    pub vars: BTreeMap<String, String>,
    pub team: Option<Team>,
    pub secrets: Keys,
    /// The lead the test drives, under a fixed id.
    pub lead: String,
    /// The team's folder (the run folder, or its `sub` folder).
    pub work: PathBuf,
    /// The fixture repo (`cli::start`).
    pub repo: PathBuf,
    /// The leads whose records carry the check-ins paragraph (a model test).
    pub check_in_leads: Vec<String>,
    /// Seconds the real model took (the report).
    pub elapsed: f64,
}

/// The variables a plug gives a test: its model name, the shape of its provider (a fleet
/// layer's name), the provider's fields and the chats' request knobs as JSON text.
#[must_use]
pub fn provides_vars(plug: &Plug) -> BTreeMap<String, String> {
    let rec = plug.ai_record();
    let mut shape = match rec["handler_module"].as_str().unwrap_or("") {
        "vllm_backend.tools" => "vllm",
        "openai_backend.tools" => "openai",
        _ => "anthropic",
    }
    .to_string();
    if (shape == "vllm" || shape == "openai") && plug.keyed() {
        shape = format!("{shape}_keyed");
    }
    let mut out = BTreeMap::new();
    out.insert("model_name".into(), plug.model_name());
    out.insert("provider_shape".into(), shape);
    out.insert(
        "kv_overflow".into(),
        rec.get("kv_overflow")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    );
    for f in [
        "caching",
        "max_tokens",
        "kv_slots",
        "no_repeat_ngram_size",
        "repetition_penalty",
        "temperature",
        "stop",
    ] {
        out.insert(
            f.into(),
            rec.get(f).cloned().unwrap_or(Value::Null).to_string(),
        );
    }
    out
}

impl TeamCtx {
    /// The world of the probe in `ctx`: its run folder, the forge (a bare repo with one seed
    /// commit), the plug its `test.yaml` names (a model test takes `BACKEND`).
    ///
    /// # Errors
    /// A test.yaml that does not read, a plug that cannot start, a forge that cannot be made.
    pub async fn new(ctx: &Ctx) -> Result<Self> {
        let tests = crate::e2e_dir().join("tests");
        let name = ctx
            .dir
            .strip_prefix(&tests)
            .unwrap_or(&ctx.dir)
            .to_string_lossy()
            .replace('\\', "/");
        let doc: Value =
            serde_yaml::from_str(&std::fs::read_to_string(ctx.dir.join("test.yaml"))?)?;
        let doc = doc.as_object().cloned().unwrap_or_default();
        let base = match crate::env("E2E_RUN_DIR") {
            Some(d) => PathBuf::from(d),
            None => crate::e2e_dir()
                .join("runs")
                .join(fantastic_e2e::oslayer::stamp()),
        };
        let run_dir = fresh_dir(&base, &name)?;
        println!("\n=== {name}\n    run dir: {}", run_dir.display());
        let spec = fantastic_e2e::host::ensure_runtime(&ctx.repo, &ctx.runtime)?;
        let binary = spec.cmd[0].clone();
        let bare = forge::make_bare(&run_dir.join("forge"))?;
        forge::seed_clone(&bare, &run_dir.join("clone"))?;
        let forge = Forge::start(&run_dir.join("forge")).await?;
        let mut vars = BTreeMap::new();
        vars.insert("run_dir".to_string(), run_dir.display().to_string());
        vars.insert("forge_url".to_string(), forge.url());
        vars.insert("forge_host".to_string(), forge.host());
        // base's default (suite.rs): no `costs` is a paid test, never a free one
        let costs = doc.get("costs").and_then(Value::as_str).unwrap_or("passes");
        let mut plug_name = doc
            .get("plug")
            .and_then(Value::as_str)
            .unwrap_or("scripted")
            .to_string();
        // a real-model test (gpu or turns) runs on the BACKEND the run names
        if costs == "gpu" || costs == "turns" {
            if let Some(b) = crate::env("BACKEND") {
                if !crate::real::BACKENDS.contains(&b.as_str()) {
                    return Err(format!(
                        "BACKEND must be one of {}, got {b:?}",
                        crate::real::BACKENDS.join(" | ")
                    )
                    .into());
                }
                plug_name = b;
            }
        }
        let plug = if plug_name == "scripted" {
            let v: Map<String, Value> = vars.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
            Plug::Scripted(Scripted::load(&ctx.dir.join("script.json"), v).await?)
        } else {
            let setup = doc.get("setup").and_then(Value::as_str).unwrap_or("");
            Plug::Real(RealPlug::start(&plug_name, &run_dir, crate::setup::lead_makes_agents(setup)).await?)
        };
        vars.extend(provides_vars(&plug));
        let default = plug
            .ai_record()
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_string);
        let worker = crate::cli::worker_model();
        vars.insert(
            "worker_model".into(),
            worker
                .clone()
                .or_else(|| default.clone())
                .unwrap_or_default(),
        );
        let mut models: Vec<String> = Vec::new();
        for m in [default, worker].into_iter().flatten() {
            if !models.contains(&m) {
                models.push(m);
            }
        }
        vars.insert("models".into(), json!(models).to_string());
        vars.insert("model_endpoint".into(), plug.endpoint());
        vars.insert("model_host".into(), plug.host());
        Ok(Self {
            name,
            dir: ctx.dir.clone(),
            doc,
            work: run_dir.clone(),
            repo: run_dir.join("repo"),
            run_dir,
            binary,
            plug,
            forge,
            vars,
            team: None,
            secrets: Keys::default(),
            lead: "lead".into(),
            check_in_leads: Vec::new(),
            elapsed: 0.0,
        })
    }

    /// A fresh scratch folder of this run ([`scratch_dir`]). The caller removes it.
    ///
    /// # Errors
    /// The folder cannot be made.
    pub fn scratch(&self, name: &str) -> Result<PathBuf> {
        scratch_dir(&self.run_dir, name)
    }

    /// The scripted plug (a free test's).
    ///
    /// # Panics
    /// On a real plug: a free probe never runs on one.
    #[must_use]
    pub fn model(&self) -> &Arc<Scripted> {
        match &self.plug {
            Plug::Scripted(s) => s,
            Plug::Real(_) => panic!("{}: a scripted probe on a real plug", self.name),
        }
    }

    /// The real plug (a model test's).
    ///
    /// # Panics
    /// On the scripted plug.
    #[must_use]
    pub fn real(&self) -> &Arc<RealPlug> {
        match &self.plug {
            Plug::Real(r) => r,
            Plug::Scripted(_) => panic!("{}: a real-model probe on the scripted plug", self.name),
        }
    }

    /// The started team.
    ///
    /// # Panics
    /// Before a start.
    #[must_use]
    pub fn team(&self) -> &Team {
        self.team.as_ref().expect("the team is started")
    }

    /// The started team, to stop or restart it.
    ///
    /// # Panics
    /// Before a start.
    pub fn team_mut(&mut self) -> &mut Team {
        self.team.as_mut().expect("the team is started")
    }

    /// The test's `costs`.
    #[must_use]
    pub fn costs(&self) -> String {
        self.doc
            .get("costs")
            .and_then(Value::as_str)
            .unwrap_or("free")
            .to_string()
    }

    /// The test's `timeout` (seconds).
    #[must_use]
    pub fn timeout(&self) -> f64 {
        self.doc
            .get("timeout")
            .and_then(Value::as_f64)
            .unwrap_or(180.0)
    }

    /// A `test.yaml` key as text (`setup`, `setup_<name>`).
    #[must_use]
    pub fn key(&self, k: &str) -> String {
        self.doc
            .get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }

    /// The model key, an app id and a throwaway app PEM. A fake plug gets a fake model key
    /// (built from pieces); a real plug its key from the environment (none for a keyless
    /// server): it goes into the team's environment only. The keys sit in `secrets/`, which
    /// the run's `.gitignore` keeps out of scans.
    ///
    /// # Errors
    /// No openssl, or a real plug without its key.
    pub fn fake_keys(&mut self) -> Result<Keys> {
        let sdir = self.run_dir.join("secrets");
        std::fs::create_dir_all(&sdir)?;
        std::fs::write(self.run_dir.join(".gitignore"), "secrets/\n")?;
        let pem = sdir.join("app.pem");
        if !forge::make_app_key(&pem) {
            return Err("openssl cannot make the throwaway app key".into());
        }
        let pem_text = std::fs::read_to_string(&pem)?;
        let body: Vec<&str> = pem_text
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with("-----"))
            .collect();
        let model_key = match (self.plug.real(), self.plug.key_env()) {
            (true, None) => String::new(),
            (true, Some(k)) => {
                crate::env(&k).ok_or("a real plug needs its key in the environment")?
            }
            (false, _) => ["sk-", "ant-", &fantastic_e2e::fixtures::token_hex(20)].concat(),
        };
        let chunk = if body.len() > 1 {
            body[1]
        } else {
            body.first().copied().unwrap_or("")
        };
        let keys = Keys {
            model_key,
            app_id: "123".into(),
            pem: pem_text.clone(),
            pem_chunk: crate::cut(chunk, 48),
        };
        self.secrets = keys.clone();
        Ok(keys)
    }

    /// Close everything this probe started: the team (the real plug reads its usage first),
    /// the plug, the forge.
    pub async fn close(&mut self, ok: bool) {
        if let Plug::Scripted(m) = &self.plug {
            // the plug's requests (lane, body), to read a failed run by
            let rows: Vec<Value> = m
                .request_lanes()
                .into_iter()
                .zip(m.raw_bodies())
                .zip(m.times())
                .map(|((l, b), at)| json!({"lane": l, "at": at, "body": b}))
                .collect();
            let _ = std::fs::write(
                self.run_dir.join("model-requests.json"),
                serde_json::to_string_pretty(&rows).unwrap_or_default(),
            );
            let _ = std::fs::write(
                self.run_dir.join("model-notices.json"),
                serde_json::to_string_pretty(&m.outside()).unwrap_or_default(),
            );
        }
        if let Some(mut team) = self.team.take() {
            if let Plug::Real(r) = &self.plug {
                r.finish(&team).await;
            }
            let code = team.stop().await;
            println!("  team stopped (exit {code:?})");
            if !ok {
                println!(
                    "  --- team log (tail) ---\n{}",
                    crate::tail(&team.log(), 3000)
                );
            }
        }
        self.plug.stop();
        self.forge.stop();
    }
}

/// A team probe's body.
pub type Body =
    for<'a> fn(&'a mut TeamCtx, &'a mut V) -> Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>>;

/// Run a team probe: make its world, play `body` with a fresh tally, close the world, the
/// verdict. A body that errs is a failed check (its trace printed), never a lost verdict.
///
/// # Errors
/// The world could not be made.
pub async fn run(ctx: Ctx, body: Body) -> Result<Outcome> {
    let mut t = TeamCtx::new(&ctx).await?;
    let mut v = V::new(&t.name);
    let end = t.timeout();
    let played = tokio::time::timeout(
        std::time::Duration::from_secs_f64(end),
        body(&mut t, &mut v),
    )
    .await;
    match played {
        Ok(Ok(())) => {}
        // a resource this machine lacks (no podman): the probe's SKIP, never a failure
        Ok(Err(e)) if e.to_string().starts_with("SKIP: ") => {
            t.close(true).await;
            return Ok(Outcome::Skip(
                e.to_string().trim_start_matches("SKIP: ").to_string(),
            ));
        }
        Ok(Err(e)) => v.fail(format!("the probe raised: {e}")),
        Err(_) => v.fail(format!("{} ran past its {end}s timeout", t.name)),
    }
    t.close(v.ok()).await;
    Ok(v.finish())
}

/// A folder made new under `base`: `<name>`, else the first free `<name>.<n>` (n from 2). Each
/// name is taken by one `create_dir`, so two runs that ask at once get two folders.
///
/// # Errors
/// A folder that cannot be made for a reason other than its name being taken.
pub fn fresh_dir(base: &Path, name: &str) -> Result<PathBuf> {
    let first = base.join(name);
    if let Some(parent) = first.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut n = 1;
    loop {
        let d = if n == 1 {
            first.clone()
        } else {
            base.join(format!("{name}.{n}"))
        };
        match std::fs::create_dir(&d) {
            Ok(()) => return Ok(d),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e.into()),
        }
    }
}

/// A fresh scratch folder of the run folder `run_dir`: [`fresh_dir`] of `name` under its temp
/// folder ([`crate::team::tmp_path`]: beside the run folder, outside the team's files root).
///
/// # Errors
/// The folder cannot be made.
pub fn scratch_dir(run_dir: &Path, name: &str) -> Result<PathBuf> {
    fresh_dir(&crate::team::tmp_path(run_dir), name)
}

/// A probe that cannot run here: its reason.
pub async fn skip(reason: &str) -> Result<Outcome> {
    Ok(Outcome::Skip(reason.to_string()))
}

/// Files under `root` (not under a top-level folder in `skip`, not a top-level file in
/// `skip_files`) whose bytes hold `needle`.
#[must_use]
pub fn files_holding(root: &Path, needle: &str, skip: &[&str], skip_files: &[&str]) -> Vec<String> {
    let mut hits = Vec::new();
    let n = needle.as_bytes();
    if n.is_empty() {
        return hits;
    }
    for p in fantastic_e2e::oslayer::walk(root) {
        let rel = p.strip_prefix(root).unwrap_or(&p).to_path_buf();
        let mut comps = rel.components();
        let first = comps
            .next()
            .map(|c| c.as_os_str().to_string_lossy().to_string())
            .unwrap_or_default();
        let top_file = rel.components().count() == 1;
        if (!top_file && skip.contains(&first.as_str()))
            || (top_file && skip_files.contains(&first.as_str()))
        {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        if let Ok(bytes) = std::fs::read(&p) {
            if bytes.windows(n.len()).any(|w| w == n) {
                hits.push(rel.display().to_string());
            }
        }
    }
    hits
}

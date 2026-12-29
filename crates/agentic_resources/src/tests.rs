//! Unit tests: every one is driven through `kernel.send`, as production is. A
//! `caller.tools` agent stands for any agent that makes calls (a lead, a worker).

use super::*;
use fantastic_kernel::{Agent, Asker};
use tempfile::TempDir;

/// An agent that makes the call it is told to (`call {target, payload}`) AS ITSELF,
/// so the gate and `create`'s caller see a real agent. Every other verb answers ok.
/// Every `send` a caller agent received: (agent, text).
static SENT: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

struct CallerBundle;

fantastic_kernel::stand_in_verbs!(caller_verbs {
    SendV "send" { text: Option<String>, client_id: String },
    HistoryV "history" {},
    PauseV "pause" {},
    ResumeV "resume" {},
    StopV "stop" {},
    ReadV "read" {},
    WriteV "write" {},
});

/// The `Handler` boilerplate of a stand-in: its name, verbs and an open record.
macro_rules! stand_in {
    ($ty:ty, $name:literal, $verbs:ident) => {
        type Call = $verbs::Call;
        fn name(&self) -> &str {
            $name
        }
        fn man(&self) -> &'static str {
            "A test stand-in."
        }
        fn verbs(&self) -> &'static [fantastic_kernel::Verb] {
            $verbs::VERBS
        }
        fn record(&self) -> &'static fantastic_kernel::RecordDecl {
            fantastic_kernel::fixture_record!()
        }
    };
}

#[async_trait]
impl Handler for CallerBundle {
    stand_in!(CallerBundle, "caller", caller_verbs);
    async fn handle(
        &self,
        agent_id: &AgentId,
        call: Self::Call,
        _kernel: &Arc<Kernel>,
    ) -> Result<Reply, BundleError> {
        let payload = call.payload();
        let verb = payload.get("type").and_then(Value::as_str).unwrap_or("");
        match verb {
            "reflect" => Ok(Some(
                json!({"id": agent_id.as_str(), "sentence": "a caller"}),
            )),
            "send" => {
                let text = payload["text"].as_str().unwrap_or("").to_string();
                SENT.lock()
                    .unwrap()
                    .push((agent_id.as_str().to_string(), text));
                Ok(Some(json!({"ok": true, "verb": "send"})))
            }
            other => Ok(Some(json!({"ok": true, "verb": other}))),
        }
    }
}

/// Stands for ai_core without the dependency: `subagent {id?, fields?, fork?, at?}` makes a
/// CHILD of the agent with its record minus the parent's own keys, `fields` set over it, as
/// ai_core's subagent does; with `fork` it also marks `forked_from`. `at` 99
/// is refused `cuts_turn`, 98 `no_such_row`.
struct ForkBundle;

fantastic_kernel::stand_in_verbs!(fork_verbs {
    SendV "send" { text: Option<String>, client_id: String },
    HistoryV "history" {},
    PauseV "pause" {},
    ResumeV "resume" {},
    StopV "stop" {},
    SubagentV "subagent" {
        id: Option<String>, name: Option<String>, parent_id: Option<String>, fields: Option<serde_json::Map<String, serde_json::Value>>,
        fork: Option<bool>, at: Option<i64>,
    },
});

#[async_trait]
impl Handler for ForkBundle {
    stand_in!(ForkBundle, "forkable", fork_verbs);
    async fn handle(
        &self,
        agent_id: &AgentId,
        call: Self::Call,
        kernel: &Arc<Kernel>,
    ) -> Result<Reply, BundleError> {
        let payload = &call.payload();
        let verb = payload.get("type").and_then(Value::as_str).unwrap_or("");
        if verb == "send" {
            let text = payload["text"].as_str().unwrap_or("").to_string();
            SENT.lock()
                .unwrap()
                .push((agent_id.as_str().to_string(), text));
            return Ok(Some(json!({"ok": true, "verb": "send"})));
        }
        if verb != "subagent" {
            return Ok(Some(json!({"ok": true, "verb": verb})));
        }
        let fork = payload.get("fork").and_then(Value::as_bool) == Some(true);
        let at = payload.get("at").and_then(Value::as_i64).unwrap_or(0);
        let refuse = |reason: &str| {
            Ok(Some(json!({
                "error": format!("fork: refused ({reason})"), "reason": reason,
                "hint": "a hint", "at": at,
            })))
        };
        if fork && at == 99 {
            return refuse("cuts_turn");
        }
        if fork && at == 98 {
            return refuse("no_such_row");
        }
        let src = kernel.resolve_target(agent_id.as_str()).unwrap();
        let mut meta = src.record().meta;
        for k in [
            "id",
            "parent_id",
            "handler_module",
            "display_name",
            "delete_lock",
            "type",
        ] {
            meta.remove(k);
        }
        if let Some(Value::Object(f)) = payload.get("fields") {
            for (k, v) in f {
                meta.insert(k.clone(), v.clone());
            }
        }
        if let Some(id) = payload.get("id").and_then(Value::as_str) {
            meta.insert("id".into(), json!(id));
        }
        if fork {
            meta.insert("forked_from".into(), json!(agent_id.as_str()));
        }
        meta.insert("type".into(), json!("create_agent"));
        let hm = payload
            .get("fields")
            .and_then(|f| f.get("handler_module"))
            .and_then(Value::as_str)
            .map(String::from)
            .or_else(|| src.handler_module.clone())
            .unwrap_or_default();
        meta.insert("handler_module".into(), json!(hm));
        let under = payload
            .get("parent_id")
            .and_then(Value::as_str)
            .unwrap_or(agent_id.as_str());
        meta.insert("parent_id".into(), json!(under));
        // the child is made for the asker, as ai_core's subagent makes it
        let d = kernel.defer().unwrap();
        let k = Arc::clone(kernel);
        let asker = Asker::current().unwrap();
        kernel
            .call_for_then(
                &asker,
                Item::new("kernel", Value::Object(meta)),
                move |out| async move {
                    let reply = match out.result.get("id") {
                        Some(id) if fork => json!({"id": id, "copied": 3, "at": at}),
                        Some(id) => json!({"id": id}),
                        None => out.result,
                    };
                    k.settle_deferred(d.pid(), Outcome::of_reply(Some(d.pid()), reply));
                },
            )
            .await;
        Ok(None)
    }
}

/// The cards of these tests, each a `bundle.yaml` as a bundle's folder holds it (the registry
/// ships none).
const WRITER: &str = include_str!("../testdata/writer/bundle.yaml");
const REVIEWER: &str = include_str!("../testdata/reviewer/bundle.yaml");
/// A generic lead card.
const PROJECT_LEAD: &str = include_str!("../testdata/project_lead/bundle.yaml");
/// A card that may create in its turn: a create line (the registry moves it onto the agent
/// made, beside `send` on itself: the source of its own children's `$parent` line).
const SUBLEAD: &str = include_str!("../testdata/sublead/bundle.yaml");

/// The cards of these tests, each a name and its `bundle.yaml`, loaded as what cards are: META
/// BUNDLES over `forkable.tools`, their directive and lines in `record`. A text the kernel
/// refuses is a bundle that failed to load (listed with its error). A card names the registry
/// `$registry` and the first caller `$lead`: the test's ids are written in (a bundle's record
/// holds real ids only).
fn write_cards(kernel: &Kernel, ids: &[(&str, &str)], cards: &[(&str, &str)]) {
    for (name, text) in cards {
        let mut text = text.to_string();
        for (token, id) in ids {
            text = text.replace(token, id);
        }
        if let Err(why) = kernel.bundles.register_meta_yaml(name, &text) {
            kernel.bundles.refuse_folder(
                name,
                json!({"name": name, "handler_module": name, "error": why}),
            );
        }
    }
}

fn new_kernel() -> Kernel {
    let mut kernel = Kernel::new();
    kernel.bundles.register(
        fantastic_core::HANDLER_MODULE,
        fantastic_core::KernelStateBundle::default(),
    );
    kernel.bundles.register("caller.tools", CallerBundle);
    kernel.bundles.register("forkable.tools", ForkBundle);
    kernel
        .bundles
        .register(HANDLER_MODULE, AgenticResourcesBundle::default());
    kernel
}

fn root_of(kernel: &Kernel, tmp: &TempDir) -> Arc<Agent> {
    let root = Agent::new(
        AgentId::from("kernel_state"),
        Some(fantastic_core::HANDLER_MODULE.to_string()),
        None,
        Map::new(),
        tmp.path().join(".fantastic"),
        false,
    );
    fantastic_kernel::test_support::register(kernel, Arc::clone(&root));
    kernel.set_root(Arc::clone(&root));
    root
}

async fn send(kernel: &Arc<Kernel>, target: &str, payload: Value) -> Value {
    fantastic_kernel::test_support::send_settled(
        kernel,
        vec![Item::new(AgentId::from(target), payload)],
    )
    .await
    .remove(0)
    .result
}

async fn create(kernel: &Arc<Kernel>, payload: Value) -> Value {
    let mut p = payload;
    p["type"] = json!("create_agent");
    if p.get("parent_id").is_none() {
        p["parent_id"] = json!("kernel");
    }
    let r = send(kernel, "kernel_state", p).await;
    assert!(r.get("error").is_none(), "create: {r}");
    r
}

/// Per-test ids (the tempdir name is unique): the bundle keeps no state, but ids
/// stay unique across parallel tests anyway.
fn uid(tmp: &TempDir, base: &str) -> String {
    let n = tmp
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .replace('.', "_");
    format!("{base}_{n}")
}

/// The provider every caller completes through, and the tool the cards grant.
const PROV: &str = "prov";
const NOTES: &str = "notes";

struct Rig {
    kernel: Arc<Kernel>,
    reg: String,
    callers: Vec<String>,
    /// A watcher of the registry: each make's end (`agent_done`) lands here.
    ends: tokio::sync::Mutex<fantastic_kernel::inbox::InboxReceiver>,
}

/// A kernel with `callers` (caller.tools agents under the root: each holds a line on the
/// registry, the tool `notes` and its provider) and a registry over `cards`. THE REGISTRY
/// MAKES EVERY CHILD, as itself: it holds the one create line (on the root, any bundle: the
/// rules say which), `send` on each caller's tree (every child's `$parent` line), the lines it hands
/// out, and the root's `reflect` (who runs). Its `rules` come from the cards: a caller starts
/// every card, a card's create line names what an agent of it starts, and a card's other lines
/// (with `send` on its parent and lines on its provider and store) are its child's lines.
async fn rig(tmp: &TempDir, callers: &[&str], cards: &[(&str, &str)]) -> Rig {
    let kernel = Arc::new(new_kernel());
    root_of(&kernel, tmp);
    let reg = uid(tmp, "ar");
    let ids: Vec<String> = callers.iter().map(|c| uid(tmp, c)).collect();
    let lead = ids.first().cloned().unwrap_or_default();
    let names: Vec<String> = cards.iter().map(|(n, _)| n.to_string()).collect();
    write_cards(&kernel, &[("$registry", &reg), ("$lead", &lead)], cards);
    for id in [PROV, NOTES] {
        create(&kernel, json!({"handler_module": "caller.tools", "id": id})).await;
    }
    for c in &ids {
        create(
            &kernel,
            json!({"handler_module": "caller.tools", "id": c, "model": "m1", "provider_id": PROV,
                   "can": {reg.clone(): {"call": ["*"]}, NOTES: {"call": ["*"]},
                           PROV: {"call": ["complete", "watch", "models"]}}}),
        )
        .await;
    }
    let mut starts = Map::new();
    starts.insert("caller.tools".into(), json!(names));
    let mut lines = Map::new();
    for n in &names {
        let card = kernel.bundles.defaults(n);
        let mut l = Map::new();
        for (target, line) in card
            .get("can")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default()
        {
            match line.get("create") {
                Some(c) => {
                    let kinds: Vec<String> = c["what"]
                        .as_object()
                        .map(|w| w.keys().cloned().collect())
                        .unwrap_or_default();
                    starts.insert(n.clone(), json!(kinds));
                }
                None => {
                    l.insert(target, line);
                }
            }
        }
        l.insert("$parent".into(), json!({"call": ["send"]}));
        l.insert(
            "$provider".into(),
            json!({"call": ["complete", "watch", "models"]}),
        );
        l.insert(
            "$store".into(),
            json!({"call": ["append", "read", "search"]}),
        );
        lines.insert(n.clone(), Value::Object(l));
    }
    let mut can = json!({PROV: {"call": ["complete", "watch", "models"]}, NOTES: {"call": ["*"]},
                         reg.clone(): {"call": ["*"]},
                         "kernel_state": {"call": ["reflect"], "create": {"who": ["*"], "what": "*"}}});
    for c in &ids {
        can[c.as_str()] = json!({"call": ["send", "subagent"]});
    }
    create(
        &kernel,
        json!({"handler_module": HANDLER_MODULE, "id": reg, "can": can,
               "rules": {"create": starts, "lines": lines}}),
    )
    .await;
    let w = AgentId::from(format!("_t_ends_{reg}"));
    let ends = tokio::sync::Mutex::new(kernel.ensure_inbox(&w));
    assert!(
        fantastic_kernel::send::as_operator(kernel.watch(&AgentId::from(reg.as_str()), w))
            .await
            .is_none()
    );
    Rig {
        kernel,
        reg,
        callers: ids,
        ends,
    }
}

impl Rig {
    async fn op(&self, payload: Value) -> Value {
        send(&self.kernel, &self.reg, payload).await
    }
    /// `who` calls the registry (or any `target`) as itself.
    async fn call(&self, who: &str, target: &str, payload: Value) -> Value {
        fantastic_kernel::test_support::as_agent(who, send(&self.kernel, target, payload)).await
    }
    /// `create` as `who`, and the make's END: the ack (`status: running`) is followed by the
    /// registry's `agent_done`, whose result this returns; a refusal at the start is the answer.
    async fn create_as(&self, who: &str, payload: Value) -> Value {
        let mut p = payload;
        p["type"] = json!("create");
        let ack = self.call(who, &self.reg, p).await;
        if ack["status"] != "running" {
            return ack;
        }
        self.next_end().await
    }
    /// The next `agent_done` on the registry (5 s at most): its result.
    async fn next_end(&self) -> Value {
        let mut rx = self.ends.lock().await;
        loop {
            let item = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv())
                .await
                .expect("no agent_done within 5 s")
                .expect("inbox open");
            if item.payload["type"] == crate::AGENT_DONE {
                return item.payload["result"].clone();
            }
        }
    }
    fn meta(&self, id: &str) -> Map<String, Value> {
        self.kernel.resolve_target(id).unwrap().record().meta
    }
    fn parent(&self, id: &str) -> Option<String> {
        self.kernel
            .resolve_target(id)
            .unwrap()
            .parent_id
            .as_ref()
            .map(|p| p.as_str().to_string())
    }
    /// Who runs on `bundles`: the view's read, a web `reflect` naming them (the root's reflect).
    async fn running(&self, bundles: &[&str]) -> Vec<String> {
        running_on(&self.kernel, bundles).await
    }
}

/// Who runs on `bundles`: the root's `reflect` naming them, sorted.
async fn running_on(kernel: &Arc<Kernel>, bundles: &[&str]) -> Vec<String> {
    let root = kernel.root().expect("a root").id.as_str().to_string();
    let r = send(
        kernel,
        &root,
        json!({"type": "reflect", "tree": "ids", "handler_modules": bundles}),
    )
    .await;
    let mut ids: Vec<String> = r["tree"]
        .as_array()
        .unwrap_or_else(|| panic!("{r}"))
        .iter()
        .map(|x| x.as_str().unwrap_or_else(|| panic!("{r}")).to_string())
        .collect();
    ids.sort();
    ids
}

fn id_of(v: &Value) -> String {
    v["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{v}"))
        .to_string()
}

/// Did `who` receive a `send` with `text`?
fn got_send(who: &str, text: &str) -> bool {
    SENT.lock()
        .unwrap()
        .iter()
        .any(|(a, t)| a == who && t == text)
}

// ── bundles ───────────────────────────────────────────────────────────

/// A bundle's own card as base's reflect lists it (`bundles: all` with `bundle_names`): `Null`
/// when no bundle of that name is listed.
async fn card(r: &Rig, name: &str) -> Value {
    let out = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "reflect", "tree": "none", "bundles": "all", "bundle_names": [name]}),
    )
    .await;
    out["bundles"]
        .as_array()
        .and_then(|b| b.first().cloned())
        .unwrap_or(Value::Null)
}

#[tokio::test]
async fn bundles_lists_every_card_with_purpose() {
    let tmp = TempDir::new().unwrap();
    let r = rig(
        &tmp,
        &[],
        &[("writer", WRITER), ("reviewer", REVIEWER), ("bad", "x")],
    )
    .await;
    assert_eq!(
        card(&r, "writer").await["sentence"],
        "Writes the first draft of a text."
    );
    assert_eq!(
        card(&r, "reviewer").await["sentence"],
        "Reads a draft and says what to fix."
    );
    assert_eq!(
        card(&r, "project_lead").await,
        Value::Null,
        "no card is built in"
    );
    // a bundle loaded later is a bundle added
    write_cards(
        &r.kernel,
        &[],
        &[("extra", include_str!("../testdata/extra/bundle.yaml"))],
    );
    assert_eq!(card(&r, "extra").await["sentence"], "Added later.");
}

#[tokio::test]
async fn reflect_lists_a_bundles_own_card_and_no_unknown_name() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &[], &[("writer", WRITER)]).await;
    let c = card(&r, "writer").await;
    assert_eq!(c["name"], "writer");
    assert!(
        c["record"].get("tier").is_none() && c["record"].get("model").is_none(),
        "a bundle names no model and no tier: {c}"
    );
    assert_eq!(
        c["record"]["post_system_prompt"],
        "You write clearly and briefly."
    );
    assert_eq!(c["record"]["can"][NOTES], json!({"call": ["read"]}));
    assert_eq!(card(&r, "ghost").await, Value::Null);
    // the registry has no card verb of its own
    let n = r.op(json!({"type": "bundle", "name": "writer"})).await;
    assert!(n["error"].is_string(), "{n}");
}

#[tokio::test]
async fn no_card_is_built_in() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["boss"], &[]).await;
    assert_eq!(card(&r, "project_lead").await, Value::Null);
    let out = r
        .create_as(&r.callers[0], json!({"bundle": "project_lead"}))
        .await;
    assert!(out.get("id").is_none(), "{out}");
    // a lead card given to the kernel is a card like any other
    let tmp2 = TempDir::new().unwrap();
    let lead = rig(&tmp2, &["boss"], &[("project_lead", PROJECT_LEAD)]).await;
    let c = card(&lead, "project_lead").await;
    let grants = c["record"]["can"][lead.reg.as_str()]["call"]
        .as_array()
        .unwrap_or_else(|| panic!("{c}"))
        .clone();
    assert!(grants.contains(&json!("create")), "grants create: {c}");
    let made = lead
        .create_as(&lead.callers[0], json!({"bundle": "project_lead"}))
        .await;
    assert!(made.get("id").is_some(), "{made}");
}

// ── create ───────────────────────────────────────────────────────────

#[tokio::test]
async fn create_creates_a_child_of_the_caller_with_the_cards_lines_on_its_provider() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("writer", WRITER)]).await;
    let lead = &r.callers[0];
    let out = r
        .create_as(lead, json!({"bundle": "writer", "name": "scribe"}))
        .await;
    assert_eq!(out["bundle"], "writer", "{out}");
    assert_eq!(
        out["model"], "m1",
        "the asker's model when the create names none"
    );
    let id = id_of(&out);
    assert_eq!(
        r.parent(&id).as_deref(),
        Some(lead.as_str()),
        "a child of the caller"
    );
    let a = r.kernel.resolve_target(&id).unwrap();
    assert_eq!(
        a.handler_module.as_deref(),
        Some("writer"),
        "an instance of the bundle"
    );
    let m = a.record().meta;
    assert_eq!(m["post_system_prompt"], "You write clearly and briefly.");
    assert_eq!(m["model"], "m1", "the asker's model; a bundle names none");
    assert_eq!(m["provider_id"], PROV, "the asker's provider");
    assert!(
        m.get("endpoint").is_none(),
        "no provider field on a chat: {m:?}"
    );
    assert_eq!(m["display_name"], "scribe");
    // the card's lines with `$registry` made real, its parent line and its provider's
    assert_eq!(
        Value::Object(m["can"].as_object().unwrap().clone()),
        json!({
            r.reg.as_str(): {"call": ["bundle"]},
            NOTES: {"call": ["read"]},
            "$parent": {"call": ["send"]},
            PROV: {"call": ["complete", "watch", "models"]},
        })
    );
}

#[tokio::test]
async fn create_gives_the_child_a_line_on_the_askers_memory_store() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("writer", WRITER)]).await;
    let mem = uid(&tmp, "mem");
    create(
        &r.kernel,
        json!({"handler_module": "caller.tools", "id": mem}),
    )
    .await;
    let lead = &r.callers[0];
    let mut patch = Map::new();
    patch.insert("memory_store_id".to_string(), json!(mem));
    fantastic_kernel::test_support::update(&r.kernel, &AgentId::from(lead.as_str()), patch);
    // the registry hands the store line out (it holds it), within the lead's own (the cap)
    for who in [r.reg.as_str(), lead.as_str()] {
        fantastic_kernel::test_support::grant(
            &r.kernel,
            who,
            &mem,
            json!({"call": ["append", "read", "search"]}),
        );
    }
    let id = id_of(&r.create_as(lead, json!({"bundle": "writer"})).await);
    assert_eq!(r.meta(&id)["memory_store_id"], json!(mem));
    assert_eq!(
        r.meta(&id)["can"][&mem],
        json!({"call": ["append", "read", "search"]})
    );
}

#[tokio::test]
async fn create_runs_the_model_the_asker_names() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("writer", WRITER)]).await;
    let out = r
        .create_as(&r.callers[0], json!({"bundle": "writer", "model": "m2"}))
        .await;
    assert_eq!(out["model"], "m2", "{out}");
    let id = id_of(&out);
    assert_eq!(r.meta(&id)["model"], "m2");
    assert_eq!(r.meta(&id)["provider_id"], PROV, "on the asker's provider");
    let bad = r
        .create_as(&r.callers[0], json!({"bundle": "writer", "model": 5}))
        .await;
    assert_eq!(bad["reason"], "bad_arg", "{bad}");
}

/// The form a chat's model writes its calls in goes with the model: a child on its asker's model
/// takes the asker's form, and so does that child's own child; one on another model does not. A
/// lead is a chat, so its children are made by its own `subagent`, which copies its whole record
/// (#519): the asker here is one (`sub`), beside the plain caller.
#[tokio::test]
async fn a_child_on_its_askers_model_writes_its_calls_in_the_askers_form() {
    let tmp = TempDir::new().unwrap();
    // a card that names a form of its own
    let formed = format!("{WRITER}\n  call_form: json\n");
    let sublead = SUBLEAD.replace("writer: ", "formed: {'*': '*'}, writer: ");
    let cards = [
        ("sublead", sublead.as_str()),
        ("writer", WRITER),
        ("formed", formed.as_str()),
    ];
    let r = rig(&tmp, &["lead"], &cards).await;
    let lead = &r.callers[0];
    // the form the child's record names; none (absent or null): base picks it by the model
    let form = |id: &str| {
        r.meta(id)
            .get(fantastic_ai::dialect::CALL_FORM)
            .and_then(Value::as_str)
            .map(String::from)
    };
    let xml = Some("xml".to_string());
    let plain = id_of(&r.create_as(lead, json!({"bundle": "writer"})).await);
    assert_eq!(form(&plain), None, "the asker names none");
    let mut patch = Map::new();
    patch.insert(fantastic_ai::dialect::CALL_FORM.into(), json!("xml"));
    fantastic_kernel::test_support::update(&r.kernel, &AgentId::from(lead.as_str()), patch);
    let sub = id_of(&r.create_as(lead, json!({"bundle": "sublead"})).await);
    assert_eq!(form(&sub), xml);
    assert!(
        is_chat_of_kind(&r.kernel, &AgentId::from(sub.as_str()), "writer"),
        "the asker is a chat of its child's kind, as a lead is"
    );
    assert!(
        !is_chat_of_kind(&r.kernel, &AgentId::from(lead.as_str()), "writer"),
        "and the plain caller is none: both paths are taken"
    );
    for asker in [&sub, lead] {
        let under = id_of(&r.create_as(asker, json!({"bundle": "writer"})).await);
        assert_eq!(form(&under), xml, "{asker}: its own model, not named");
        let named = json!({"bundle": "writer", "model": "m1"});
        let named = id_of(&r.create_as(asker, named).await);
        assert_eq!(form(&named), xml, "{asker}: its own model, named");
        for other in [
            json!({"bundle": "writer", "model": "m2"}),
            json!({"bundle": "writer", "fields": {"model": "m2"}}),
        ] {
            let id = id_of(&r.create_as(asker, other.clone()).await);
            assert_eq!(r.meta(&id)["model"], "m2", "{asker}: {other}");
            assert_eq!(form(&id), None, "{asker}: another model's own: {other}");
        }
        // a form the call names is the child's, on any model
        let said = json!({"bundle": "writer", "model": "m2", "fields": {"call_form": "json"}});
        let said = id_of(&r.create_as(asker, said).await);
        assert_eq!(form(&said).as_deref(), Some("json"), "{asker}: named");
        // and so is its bundle's on another model
        let its = json!({"bundle": "formed", "model": "m2"});
        let its = id_of(&r.create_as(asker, its).await);
        assert_eq!(form(&its).as_deref(), Some("json"), "{asker}: the bundle's");
    }
}

#[tokio::test]
async fn a_created_lead_starts_what_the_rules_let_its_bundle_start() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("sublead", SUBLEAD), ("writer", WRITER)]).await;
    let lead = &r.callers[0];
    let sub = id_of(&r.create_as(lead, json!({"bundle": "sublead"})).await);
    let can = r.meta(&sub)["can"].clone();
    assert_eq!(can["$parent"], json!({"call": ["send"]}));
    // no create line anywhere: the registry makes its children
    assert!(
        can.as_object()
            .unwrap()
            .values()
            .all(|l| l.get("create").is_none()),
        "{can}"
    );
    let w = id_of(&r.create_as(&sub, json!({"bundle": "writer"})).await);
    assert_eq!(
        r.parent(&w).as_deref(),
        Some(sub.as_str()),
        "a child of the sub-lead"
    );
    // the writer's bundle starts nothing
    let out = r.create_as(&w, json!({"bundle": "writer"})).await;
    assert_eq!(out["reason"], "not_allowed", "{out}");
}

/// `create` ANSWERS AT ONCE (as exec's `start`): the id it will make and `running`; the make's
/// end is published on the registry (`agent_done`) and reaches the asker as one message.
#[tokio::test]
async fn create_answers_at_once_and_messages_the_asker_the_end() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("writer", WRITER)]).await;
    let lead = &r.callers[0];
    let ack = r
        .call(
            lead,
            &r.reg,
            json!({"type": "create", "bundle": "writer", "id": "w_ack"}),
        )
        .await;
    assert_eq!(
        ack,
        json!({"id": "w_ack", "bundle": "writer", "status": "running"})
    );
    let end = r.next_end().await;
    assert_eq!(end["id"], "w_ack", "{end}");
    assert!(r.kernel.exists("w_ack"));
    // the asker's message: from the registry, the end in it
    let mut got = None;
    for _ in 0..50 {
        got = SENT
            .lock()
            .unwrap()
            .iter()
            .find(|(to, t)| to == lead && t.contains("w_ack"))
            .cloned();
        if got.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let (_, text) = got.expect("the asker got the end as a message");
    assert!(text.starts_with("[bundles create done] "), "{text}");
    // a make the kernel refuses ends as `error`, after its ack: a rule line its parent lacks
    let mut rules = r.meta(&r.reg)["rules"].clone();
    rules["lines"]["writer"]["kernel_state"] = json!({"call": ["reflect"]});
    let up = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "update_agent", "id": r.reg, "rules": rules}),
    )
    .await;
    assert!(up.get("error").is_none(), "{up}");
    let ack = r
        .call(
            lead,
            &r.reg,
            json!({"type": "create", "bundle": "writer", "id": "w_capped"}),
        )
        .await;
    assert_eq!(ack["status"], "running", "{ack}");
    let end = r.next_end().await;
    assert!(end.get("error").is_some(), "over the parent's cap: {end}");
    assert!(!r.kernel.exists("w_capped"));
}

/// The next `agent_started` or `agent_done` a watcher of the registry got, waiting up to 5 s.
async fn next_make(rx: &mut fantastic_kernel::inbox::InboxReceiver) -> Value {
    loop {
        let item = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv())
            .await
            .expect("no event of a make within 5 s")
            .expect("inbox open");
        if [AGENT_STARTED, AGENT_DONE].contains(&item.payload["type"].as_str().unwrap_or("")) {
            return (*item.payload).clone();
        }
    }
}

/// The message `who` got that opens with `head` and holds `part`, waiting up to 1 s.
async fn told(who: &str, head: &str, part: &str) -> Option<String> {
    for _ in 0..50 {
        let got = SENT
            .lock()
            .unwrap()
            .iter()
            .find(|(to, t)| to == who && t.starts_with(head) && t.contains(part))
            .map(|(_, t)| t.clone());
        if got.is_some() {
            return got;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    None
}

/// Every make a watcher of the registry follows has two events: `agent_started`, which holds what
/// the asker's ack held, then `agent_done` with its status. A fresh child, a make that ends
/// refused and a clone each publish both, and the asker reads each end as its own message; a
/// create refused at its start publishes nothing.
#[tokio::test]
async fn every_make_publishes_its_start_and_its_end_and_tells_the_asker() {
    let tmp = TempDir::new().unwrap();
    let (r, src) = fork_rig(&tmp, &["lead"], &[("writer", WRITER)]).await;
    let lead = &r.callers[0];
    let w = AgentId::from("_t_view");
    let mut rx = r.kernel.ensure_inbox(&w);
    assert!(
        fantastic_kernel::send::as_operator(r.kernel.watch(&AgentId::from(r.reg.as_str()), w))
            .await
            .is_none()
    );
    let refused = r
        .call(
            lead,
            &r.reg,
            json!({"type": "create", "bundle": "no_such_card"}),
        )
        .await;
    assert_eq!(refused["reason"], "not_found", "{refused}");
    let fresh = json!({"type": "create", "bundle": "writer", "id": "w_told"});
    let clone = json!({"type": "create", "from": from(&src, 5)});
    // the second create of one id is acked and ends refused
    for (call, status) in [(&fresh, "done"), (&fresh, "error"), (&clone, "done")] {
        let mut ack = r.call(lead, &r.reg, call.clone()).await;
        assert_eq!(ack["status"], "running", "{ack}");
        assert_eq!(ack["bundle"], "writer", "{ack}");
        ack["type"] = json!(AGENT_STARTED);
        assert_eq!(next_make(&mut rx).await, ack, "its start");
        let end = next_make(&mut rx).await;
        assert_eq!(end["type"], AGENT_DONE, "{end}");
        assert_eq!(end["status"], status, "{end}");
        let result = &end["result"];
        assert_eq!(
            result.get("error").is_some(),
            status == "error",
            "the end says it: {end}"
        );
        let head = format!("[bundles create {status}] ");
        let text = told(lead, &head, &result.to_string()).await;
        assert!(text.is_some(), "the asker read `{head}` with {result}");
    }
}

/// A `create` of an id that exists is refused in its end (#514), and the agent that exists is
/// left as it is: a `$self` card writes nothing on it.
#[tokio::test]
async fn a_create_of_an_id_that_exists_ends_as_its_refusal() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("sublead", SUBLEAD), ("writer", WRITER)]).await;
    let lead = &r.callers[0];
    let mut rules = r.meta(&r.reg)["rules"].clone();
    rules["lines"]["sublead"]["$self"] = json!({"update": ["can"]});
    let up = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "update_agent", "id": r.reg, "rules": rules}),
    )
    .await;
    assert!(up.get("error").is_none(), "{up}");
    for bundle in ["writer", "sublead"] {
        let id = format!("twice_{bundle}");
        let make = json!({"type": "create", "bundle": bundle, "id": id});
        r.call(lead, &r.reg, make.clone()).await;
        let end = r.next_end().await;
        assert!(end.get("error").is_none(), "{end}");
        // what a person set on it since
        let own = json!({"type": "update_agent", "id": id, "can": {"notes": {"call": ["read"]}}});
        let up = send(&r.kernel, "kernel_state", own).await;
        assert!(up.get("error").is_none(), "{up}");
        let before = r.meta(&id);
        r.call(lead, &r.reg, make).await;
        let end = r.next_end().await;
        assert!(end.get("error").is_some(), "{bundle}: {end}");
        assert_eq!(end["reason"], "exists", "{bundle}: {end}");
        assert_eq!(r.meta(&id), before, "{bundle}: left as it is");
    }
}

/// `$self` in the rules is the child's own id: a sub-lead holding `update can` there writes the
/// `can` of what the registry starts under it (it admits it), and of no agent outside it.
#[tokio::test]
async fn a_self_line_lets_a_sub_lead_admit_what_it_started() {
    let tmp = TempDir::new().unwrap();
    let r = rig(
        &tmp,
        &["lead", "other"],
        &[("sublead", SUBLEAD), ("writer", WRITER)],
    )
    .await;
    let (lead, other) = (&r.callers[0], &r.callers[1]);
    let mut rules = r.meta(&r.reg)["rules"].clone();
    rules["lines"]["sublead"]["$self"] = json!({"update": ["can"]});
    let up = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "update_agent", "id": r.reg, "rules": rules}),
    )
    .await;
    assert!(up.get("error").is_none(), "{up}");
    let made = r.create_as(lead, json!({"bundle": "sublead"})).await;
    let sub = id_of(&made);
    assert_eq!(
        r.meta(&sub)["can"][sub.as_str()],
        json!({"update": ["can"]}),
        "{made}"
    );
    let w = id_of(&r.create_as(&sub, json!({"bundle": "writer"})).await);
    let can = r.meta(&w)["can"].clone();
    let admit = |id: &str| json!({"type": "update_agent", "id": id, "can": can.clone()});
    let out = r.call(&sub, "kernel_state", admit(&w)).await;
    assert!(out.get("error").is_none(), "its own child: {out}");
    let elsewhere = id_of(&r.create_as(other, json!({"bundle": "writer"})).await);
    let out = r.call(&sub, "kernel_state", admit(&elsewhere)).await;
    assert!(out.get("error").is_some(), "outside its tree: {out}");
}

/// A rig whose writer's rules name its exec by KIND, `bundle:exec_bridge.tools` (team #491 U4):
/// `exec_bridge.tools` (a stand-in over `caller.tools`) runs `worker_exec` and `team2_exec`, the
/// registry holds every exec verb on both (it hands out only what it holds), and a writer may
/// have `allowed` on an exec. Callers: `lead`, `lead2` and `bare`, none holding an exec line yet.
async fn exec_rig(tmp: &TempDir, allowed: &[&str]) -> (Rig, String, String) {
    let r = rig(tmp, &["lead", "lead2", "bare"], &[("writer", WRITER)]).await;
    r.kernel.bundles.register_meta(
        "exec_bridge.tools",
        json!({"name": "exec_bridge.tools", "handler_module": "exec_bridge.tools",
               "base": "caller.tools", "record": {}}),
    );
    let (worker_exec, team2_exec) = (uid(tmp, "worker_exec"), uid(tmp, "team2_exec"));
    for id in [&worker_exec, &team2_exec] {
        create(
            &r.kernel,
            json!({"handler_module": "exec_bridge.tools", "id": id}),
        )
        .await;
    }
    let mut can = r.meta(&r.reg)["can"].clone();
    let mut rules = r.meta(&r.reg)["rules"].clone();
    for id in [&worker_exec, &team2_exec] {
        can[id.as_str()] = json!({"call": ["run", "tail", "stop", "write"]});
    }
    rules["lines"]["writer"]["bundle:exec_bridge.tools"] = json!({"call": allowed});
    let up = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "update_agent", "id": r.reg, "can": can, "rules": rules}),
    )
    .await;
    assert!(up.get("error").is_none(), "{up}");
    (r, worker_exec, team2_exec)
}

/// `who` holds `line` on `exec`, beside its other lines.
async fn hold(r: &Rig, who: &str, exec: &str, line: Value) {
    let mut can = r.meta(who)["can"].clone();
    can[exec] = line;
    let up = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "update_agent", "id": who, "can": can}),
    )
    .await;
    assert!(up.get("error").is_none(), "{up}");
}

/// The rules of `r`'s writer give it `line` on `exec` by id, beside its line by kind; the
/// registry holds `held` there.
async fn rule_on(r: &Rig, exec: &str, held: Value, line: Value) {
    let reg = r.meta(&r.reg);
    let (mut can, mut rules) = (reg["can"].clone(), reg["rules"].clone());
    can[exec] = held;
    rules["lines"]["writer"][exec] = line;
    let up = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "update_agent", "id": r.reg, "can": can, "rules": rules}),
    )
    .await;
    assert!(up.get("error").is_none(), "{up}");
}

/// An asker whose line calls every verb (`*`, or an `update` line, which holds every call) gives
/// its child all the verbs the rules allow there, and none past them.
#[tokio::test]
async fn an_asker_holding_every_verb_gives_the_child_all_the_rules_allow() {
    let tmp = TempDir::new().unwrap();
    let (r, worker_exec, _) = exec_rig(&tmp, &["run", "tail", "stop"]).await;
    let lead = &r.callers[0];
    for line in [json!({"call": ["*"]}), json!({"update": ["can"]})] {
        hold(&r, lead, &worker_exec, line.clone()).await;
        let w = id_of(&r.create_as(lead, json!({"bundle": "writer"})).await);
        assert_eq!(
            r.meta(&w)["can"][worker_exec.as_str()],
            json!({"call": ["run", "tail", "stop"]}),
            "its asker holds {line}"
        );
    }
}

/// The rules may give a child a line on an exec by id and by kind: the asker's verbs join the
/// line given by id, each once, and an `update` line stays as it is (it calls every verb).
#[tokio::test]
async fn an_askers_verbs_join_the_line_the_rules_give_on_the_same_agent() {
    let tmp = TempDir::new().unwrap();
    let (r, worker_exec, _) = exec_rig(&tmp, &["run", "tail"]).await;
    let lead = &r.callers[0];
    let every = json!({"call": ["run", "tail", "write"]});
    let update = json!({"update": ["can"]});
    for (held, given, want) in [
        (
            every,
            json!({"call": ["write", "run"]}),
            json!({"call": ["write", "run", "tail"]}),
        ),
        (update.clone(), update.clone(), update),
    ] {
        rule_on(&r, &worker_exec, held.clone(), given).await;
        hold(&r, lead, &worker_exec, held).await;
        let w = id_of(&r.create_as(lead, json!({"bundle": "writer"})).await);
        assert_eq!(r.meta(&w)["can"][worker_exec.as_str()], want);
    }
}

/// Team #491 U4, the owner's case: a second team's lead holding a line on `team2_exec` makes
/// a worker whose line is on `team2_exec`, not on `worker_exec`; the first team's lead, on
/// `worker_exec`. The child copies its asker's line; no record field names the exec.
#[tokio::test]
async fn a_second_leads_worker_gets_its_exec_not_the_first_teams() {
    let tmp = TempDir::new().unwrap();
    let (r, worker_exec, team2_exec) = exec_rig(&tmp, &["run", "tail", "stop"]).await;
    let (lead, lead2) = (&r.callers[0], &r.callers[1]);
    let line = json!({"call": ["run", "tail", "stop"]});
    hold(&r, lead, &worker_exec, line.clone()).await;
    hold(&r, lead2, &team2_exec, line.clone()).await;
    for (who, mine, other) in [
        (lead2, &team2_exec, &worker_exec),
        (lead, &worker_exec, &team2_exec),
    ] {
        let w = id_of(&r.create_as(who, json!({"bundle": "writer"})).await);
        let meta = r.meta(&w);
        let can = &meta["can"];
        assert_eq!(can[mine.as_str()], line, "{w}: {can}");
        assert!(can.get(other.as_str()).is_none(), "{w}: {can}");
        assert!(can.get("bundle:exec_bridge.tools").is_none(), "{w}: {can}");
        assert!(meta.get("exec_id").is_none(), "no record field: {meta:?}");
        let may = |t: &str| {
            r.kernel
                .may_call(&AgentId::from(w.as_str()), "run", &AgentId::from(t))
        };
        assert!(may(mine) && !may(other), "{w} runs on {mine} only");
    }
}

/// The child's line is its asker's, narrowed to the verbs its rules allow there: an asker
/// holding `[run, tail, stop, write]` and rules allowing `[run, tail, stop]` give exactly those.
#[tokio::test]
async fn the_copied_line_is_narrowed_to_the_verbs_the_rules_allow() {
    let tmp = TempDir::new().unwrap();
    let (r, worker_exec, _) = exec_rig(&tmp, &["run", "tail", "stop"]).await;
    let lead = &r.callers[0];
    hold(
        &r,
        lead,
        &worker_exec,
        json!({"call": ["run", "tail", "stop", "write"]}),
    )
    .await;
    let w = id_of(&r.create_as(lead, json!({"bundle": "writer"})).await);
    assert_eq!(
        r.meta(&w)["can"][worker_exec.as_str()],
        json!({"call": ["run", "tail", "stop"]})
    );
    assert!(!r.kernel.may_call(
        &AgentId::from(w.as_str()),
        "write",
        &AgentId::from(worker_exec.as_str())
    ));
}

/// A template `*` allows every verb: the child gets exactly the verbs its asker holds there.
#[tokio::test]
async fn a_star_template_gives_the_child_exactly_its_askers_verbs() {
    let tmp = TempDir::new().unwrap();
    let (r, worker_exec, _) = exec_rig(&tmp, &["*"]).await;
    let lead = &r.callers[0];
    let line = json!({"call": ["run", "tail"]});
    hold(&r, lead, &worker_exec, line.clone()).await;
    let w = id_of(&r.create_as(lead, json!({"bundle": "writer"})).await);
    assert_eq!(r.meta(&w)["can"][worker_exec.as_str()], line);
}

/// An asker holding no line on any exec gives its child none: nothing is invented.
#[tokio::test]
async fn an_asker_with_no_exec_line_gives_its_child_none() {
    let tmp = TempDir::new().unwrap();
    let (r, worker_exec, team2_exec) = exec_rig(&tmp, &["run", "tail", "stop"]).await;
    let bare = &r.callers[2];
    let w = id_of(&r.create_as(bare, json!({"bundle": "writer"})).await);
    let can = r.meta(&w)["can"].clone();
    for id in [
        worker_exec.as_str(),
        team2_exec.as_str(),
        "bundle:exec_bridge.tools",
    ] {
        assert!(can.get(id).is_none(), "{w}: {can}");
    }
}

/// The registry hands out only a line its own written lines hold: an exec of the same bundle
/// that its create line on the root merely reaches (a stock one) is not handed out, though the
/// asker holds a line on it; its line on the team's exec is.
#[tokio::test]
async fn a_line_on_an_exec_the_registry_holds_no_line_on_is_not_handed_out() {
    let tmp = TempDir::new().unwrap();
    let (r, worker_exec, _) = exec_rig(&tmp, &["run", "tail", "stop"]).await;
    let stock = uid(&tmp, "stock_exec");
    create(
        &r.kernel,
        json!({"handler_module": "exec_bridge.tools", "id": stock}),
    )
    .await;
    let lead = &r.callers[0];
    let line = json!({"call": ["run", "tail", "stop"]});
    hold(&r, lead, &worker_exec, line.clone()).await;
    hold(&r, lead, &stock, line.clone()).await;
    let w = id_of(&r.create_as(lead, json!({"bundle": "writer"})).await);
    let can = r.meta(&w)["can"].clone();
    assert_eq!(can[worker_exec.as_str()], line, "{w}: {can}");
    assert!(can.get(stock.as_str()).is_none(), "{w}: {can}");
}

/// Two sub-leads of one lead: each makes, calls and deletes in its own subtree only.
#[tokio::test]
async fn a_sub_lead_reaches_no_sibling_nor_its_children() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("sublead", SUBLEAD), ("writer", WRITER)]).await;
    let lead = &r.callers[0];
    let s1 = id_of(&r.create_as(lead, json!({"bundle": "sublead"})).await);
    let s2 = id_of(&r.create_as(lead, json!({"bundle": "sublead"})).await);
    let w2 = id_of(&r.create_as(&s2, json!({"bundle": "writer"})).await);
    let k = &r.kernel;
    let may = |verb: &str, target: &str| {
        k.may_call(&AgentId::from(s1.as_str()), verb, &AgentId::from(target))
    };
    for target in [s2.as_str(), w2.as_str()] {
        assert!(!may("send", target), "s1 sends nothing to {target}");
        let upd = r
            .call(
                &s1,
                "kernel_state",
                json!({"type": "update_agent", "id": target, "can": {}}),
            )
            .await;
        assert!(
            upd.get("error").is_some(),
            "s1 rewrites no can of {target}: {upd}"
        );
        let del = r
            .call(
                &s1,
                "kernel_state",
                json!({"type": "delete_agent", "id": target}),
            )
            .await;
        assert!(del.get("error").is_some(), "s1 deletes no {target}: {del}");
        assert!(
            k.resolve_target(target).is_some(),
            "{target} is still there"
        );
    }
}

#[tokio::test]
async fn create_refuses_a_bundle_the_rules_do_not_name_and_makes_nothing() {
    let tmp = TempDir::new().unwrap();
    let r = rig(
        &tmp,
        &["lead"],
        &[("writer", WRITER), ("reviewer", REVIEWER)],
    )
    .await;
    let lead = &r.callers[0];
    let mut rules = r.meta(&r.reg)["rules"].clone();
    rules["create"]["caller.tools"] = json!(["writer"]);
    rules["lines"].as_object_mut().unwrap().remove("writer");
    let up = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "update_agent", "id": r.reg, "rules": rules}),
    )
    .await;
    assert!(up.get("error").is_none(), "{up}");
    let before = r.kernel.agent_ids().len();
    for bundle in ["reviewer", "writer"] {
        let out = r.create_as(lead, json!({"bundle": bundle})).await;
        assert_eq!(out["reason"], "not_allowed", "{bundle}: {out}");
        assert!(out.get("id").is_none(), "{out}");
    }
    assert_eq!(r.kernel.agent_ids().len(), before, "nothing was created");
}

/// A refused start names the way that works (team #540): the bundles the asker starts, the agent
/// of the refused bundle it already calls, and with none whom to ask for it. An asker the rules
/// name none for is told it starts no agent.
#[tokio::test]
async fn a_refused_start_names_the_way_that_works() {
    let tmp = TempDir::new().unwrap();
    let (r, worker_exec, _) = exec_rig(&tmp, &["run"]).await;
    let (lead, bare) = (&r.callers[0], &r.callers[2]);
    hold(&r, lead, &worker_exec, json!({"call": ["run"]})).await;
    let ask = json!({"bundle": "exec_bridge.tools"});
    let hint = |out: &Value| {
        assert_eq!(out["reason"], "not_allowed", "{out}");
        out["hint"]
            .as_str()
            .unwrap_or_else(|| panic!("no hint: {out}"))
            .to_string()
    };
    let held = hint(&r.create_as(lead, ask.clone()).await);
    assert!(held.contains("you start: `writer`"), "{held}");
    assert!(
        held.contains(&format!("a line on `{worker_exec}`")),
        "{held}"
    );
    assert!(!held.contains("ask your parent"), "{held}");
    let none = hint(&r.create_as(bare, ask.clone()).await);
    assert!(none.contains("ask your parent"), "{none}");
    assert!(
        none.contains(&format!("`rules.create.caller.tools` of `{}`", r.reg)),
        "{none}"
    );
    let w = id_of(&r.create_as(bare, json!({"bundle": "writer"})).await);
    hold(&r, &w, &r.reg, json!({"call": ["create"]})).await;
    let starts_none = hint(&r.create_as(&w, ask).await);
    assert!(
        starts_none.starts_with("you start no agent"),
        "{starts_none}"
    );
}

/// The asker holds no create line, yet makes an agent of a card it is not ruled to start
/// only through the registry: the registry refuses it, whatever the asker's own lines.
#[tokio::test]
async fn an_asker_starts_through_the_registry_only_what_the_rules_name() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("writer", WRITER)]).await;
    let lead = &r.callers[0];
    let can = r.meta(lead)["can"].clone();
    assert!(
        can.as_object()
            .unwrap()
            .values()
            .all(|l| l.get("create").is_none()),
        "{can}"
    );
    let made = r.create_as(lead, json!({"bundle": "writer"})).await;
    assert!(made.get("error").is_none(), "{made}");
    assert_eq!(r.parent(&id_of(&made)).as_deref(), Some(lead.as_str()));
}

/// `parent_id`: the asker or an agent in its tree; anywhere else is refused.
#[tokio::test]
async fn parent_id_places_the_child_in_the_askers_tree_only() {
    let tmp = TempDir::new().unwrap();
    let r = rig(
        &tmp,
        &["lead", "other"],
        &[("sublead", SUBLEAD), ("writer", WRITER)],
    )
    .await;
    let (lead, other) = (&r.callers[0], &r.callers[1]);
    let sub = id_of(&r.create_as(lead, json!({"bundle": "sublead"})).await);
    let w = id_of(
        &r.create_as(lead, json!({"bundle": "writer", "parent_id": sub}))
            .await,
    );
    assert_eq!(r.parent(&w).as_deref(), Some(sub.as_str()));
    let out = r
        .create_as(other, json!({"bundle": "writer", "parent_id": sub}))
        .await;
    assert_eq!(out["reason"], "bad_arg", "{out}");
    assert_eq!(out["arg"], "parent_id", "{out}");
}

/// `fields` set record fields over the bundle's; the lines are never theirs to name.
#[tokio::test]
async fn fields_set_the_record_and_never_the_lines() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("writer", WRITER)]).await;
    let lead = &r.callers[0];
    let w = id_of(
        &r.create_as(
            lead,
            json!({"bundle": "writer", "id": "w_named", "fields": {"temperature": 0.4}}),
        )
        .await,
    );
    assert_eq!(w, "w_named");
    assert_eq!(r.meta(&w)["temperature"], json!(0.4));
    // `agents` would make more agents in the same call, of bundles the rules never judged
    for (k, v) in [
        ("can", json!({})),
        ("parent_id", json!({})),
        ("handler_module", json!({})),
        (
            "agents",
            json!([{"id": "nested", "handler_module": "caller.tools"}]),
        ),
    ] {
        let mut f = Map::new();
        f.insert(k.into(), v);
        let out = r
            .create_as(lead, json!({"bundle": "writer", "fields": f}))
            .await;
        assert_eq!(out["reason"], "bad_arg", "{k}: {out}");
        assert_eq!(
            out["error"]
                .as_str()
                .is_some_and(|e| e.contains("`update_agent`")),
            k == "can",
            "a line is added after the create: {out}"
        );
    }
    assert!(!r.kernel.exists("nested"), "no agent past the rules");
}

/// The ledger: per parent, how many agents run on each card.
#[tokio::test]
async fn reflect_counts_each_parents_agents_per_bundle() {
    let tmp = TempDir::new().unwrap();
    let r = rig(
        &tmp,
        &["lead"],
        &[("writer", WRITER), ("reviewer", REVIEWER)],
    )
    .await;
    let lead = &r.callers[0];
    for b in ["writer", "writer", "reviewer"] {
        r.create_as(lead, json!({"bundle": b})).await;
    }
    let out = r.op(json!({"type": "reflect"})).await;
    assert_eq!(
        out["ledger"][lead.as_str()],
        json!({"reviewer": 1, "writer": 2}),
        "{out}"
    );
}

#[tokio::test]
async fn create_takes_no_task_creates_and_sends_nothing() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("writer", WRITER)]).await;
    let lead = &r.callers[0];
    // `task` is not a field of either shape: refused, nothing created
    let before = r.kernel.agent_ids().len();
    let bad = r
        .create_as(lead, json!({"bundle": "writer", "task": "do it"}))
        .await;
    assert_eq!(bad["reason"], "bad_arg", "{bad}");
    assert_eq!(r.kernel.agent_ids().len(), before, "nothing was created");
    // a create sends nothing to the child
    let cid = id_of(&r.create_as(lead, json!({"bundle": "writer"})).await);
    assert!(
        !SENT.lock().unwrap().iter().any(|(a, _)| *a == cid),
        "the child got no message from the create"
    );
    // the caller kick-starts it itself: its child, by position
    let text = format!("start {cid}");
    let out = r
        .call(
            lead,
            &cid,
            json!({"type": "send", "client_id": lead, "text": text}),
        )
        .await;
    assert_eq!(out, json!({"ok": true, "verb": "send"}), "{out}");
    assert!(got_send(&cid, &text), "the child got the caller's send");
}

#[tokio::test]
async fn created_child_sends_its_parent_and_nobody_else() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead", "other"], &[("writer", WRITER)]).await;
    let (lead, other) = (&r.callers[0], &r.callers[1]);
    let id = id_of(&r.create_as(lead, json!({"bundle": "writer"})).await);
    let text = format!("{id}: done, 120 words");
    let out = r
        .call(
            &id,
            lead,
            json!({"type": "send", "client_id": id, "text": text}),
        )
        .await;
    assert_eq!(out, json!({"ok": true, "verb": "send"}), "{out}");
    assert!(got_send(lead, &text), "the parent got the message");
    // only `send`: the child does not control its parent
    assert!(r
        .call(&id, lead, json!({"type": "pause"}))
        .await
        .get("error")
        .is_some());
    // the line is the child's own: the child to a non-parent, and another agent with no
    // line on it, are refused
    assert!(r
        .call(
            &id,
            other,
            json!({"type": "send", "client_id": id, "text": "x"})
        )
        .await
        .get("error")
        .is_some());
    assert!(r
        .call(
            other,
            &id,
            json!({"type": "send", "client_id": other, "text": "x"})
        )
        .await
        .get("error")
        .is_some());
}

#[tokio::test]
async fn operator_create_makes_a_child_of_the_registry() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &[], &[("reviewer", REVIEWER)]).await;
    let id = id_of(
        &r.op(json!({"type": "create", "bundle": "reviewer", "provider": PROV, "model": "m1"}))
            .await,
    );
    assert_eq!(r.parent(&id).as_deref(), Some(r.reg.as_str()));
    assert_eq!(
        r.meta(&id)["can"][PROV],
        json!({"call": ["complete", "watch", "models"]})
    );
}

/// The operator is no chat: a create of its own that names no `provider` is refused, says which
/// argument is missing, and makes nothing.
#[tokio::test]
async fn an_operators_create_with_no_provider_is_refused() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &[], &[("reviewer", REVIEWER)]).await;
    let before = r.kernel.agent_ids().len();
    let out = r
        .op(json!({"type": "create", "bundle": "reviewer", "model": "m1"}))
        .await;
    assert_eq!(out["reason"], "missing_arg", "{out}");
    assert!(
        out["error"]
            .as_str()
            .is_some_and(|e| e.contains("provider")),
        "{out}"
    );
    assert_eq!(r.kernel.agent_ids().len(), before, "nothing was made");
}

#[tokio::test]
async fn who_runs_after_create_delete_restart() {
    let tmp = TempDir::new().unwrap();
    let r = rig(
        &tmp,
        &["lead"],
        &[("writer", WRITER), ("reviewer", REVIEWER)],
    )
    .await;
    let lead = &r.callers[0];
    let a = id_of(&r.create_as(lead, json!({"bundle": "writer"})).await);
    let b = id_of(&r.create_as(lead, json!({"bundle": "writer"})).await);
    let mut both = vec![a.clone(), b.clone()];
    both.sort();
    assert_eq!(r.running(&["writer"]).await, both);
    // a done message to the parent frees nothing; only delete_agent does
    r.call(
        &a,
        lead,
        json!({"type": "send", "client_id": a, "text": "done"}),
    )
    .await;
    assert_eq!(
        r.running(&["writer", "reviewer"]).await,
        both,
        "done frees nothing"
    );
    let gone = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "delete_agent", "id": a}),
    )
    .await;
    assert_eq!(gone["deleted"], true, "{gone}");
    assert_eq!(r.running(&["writer"]).await, vec![b.clone()]);
    // a restart: a second kernel loaded from the persisted records
    let state = r.kernel.save();
    let k2 = Arc::new(new_kernel());
    write_cards(
        &k2,
        &[("$registry", &r.reg)],
        &[("writer", WRITER), ("reviewer", REVIEWER)],
    ); // the bundles load before the tree
    k2.load(state).unwrap();
    assert_eq!(
        running_on(&k2, &["writer"]).await,
        vec![b],
        "rebuilt from the records"
    );
}

#[tokio::test]
async fn who_runs_lists_each_bundles_agents_and_no_stray_one() {
    let tmp = TempDir::new().unwrap();
    let r = rig(
        &tmp,
        &["lead"],
        &[("writer", WRITER), ("reviewer", REVIEWER)],
    )
    .await;
    let lead = &r.callers[0];
    let w1 = id_of(&r.create_as(lead, json!({"bundle": "writer"})).await);
    let w2 = id_of(&r.create_as(lead, json!({"bundle": "writer"})).await);
    let v1 = id_of(&r.create_as(lead, json!({"bundle": "reviewer"})).await);
    create(
        &r.kernel,
        json!({"handler_module": "caller.tools", "id": uid(&tmp, "stray")}),
    )
    .await;
    let mut want = vec![w1, w2];
    want.sort();
    assert_eq!(
        r.running(&["writer"]).await,
        want,
        "the stray agent is not listed"
    );
    assert_eq!(r.running(&["reviewer"]).await, vec![v1]);
    // the registry's own reflect names its kinds
    let own = send(&r.kernel, &r.reg, json!({"type": "reflect"})).await;
    let names: Vec<&str> = own["bundles"]
        .as_array()
        .unwrap_or_else(|| panic!("{own}"))
        .iter()
        .filter_map(|b| b["name"].as_str())
        .collect();
    assert!(
        names.contains(&"writer") && names.contains(&"reviewer"),
        "{own}"
    );
}

// ── create from a fork point ─────────────────────────────────────────

/// A rig, plus a source agent under the first caller that stands for an agent with
/// history: its own prompt, store and task.
async fn fork_rig(tmp: &TempDir, callers: &[&str], cards: &[(&str, &str)]) -> (Rig, String) {
    let r = rig(tmp, callers, cards).await;
    let src = uid(tmp, "src");
    // the source runs on the first card's bundle: a clone is of its own bundle
    let bundle = cards[0].0;
    create(
        &r.kernel,
        json!({"handler_module": bundle, "id": src, "parent_id": r.callers[0],
               "system_prompt": "SOURCE PROMPT", "model": "src-model",
               "task": {"label": "old task", "state": "done", "waits_on": [], "result": null}}),
    )
    .await;
    (r, src)
}

fn forks_of(r: &Rig, src: &str) -> Vec<String> {
    r.kernel
        .agent_ids()
        .into_iter()
        .filter(|id| {
            r.meta(id.as_str())
                .get("forked_from")
                .and_then(Value::as_str)
                == Some(src)
        })
        .map(|id| id.as_str().to_string())
        .collect()
}

fn from(src: &str, at: i64) -> Value {
    json!({"agent": src, "at": at})
}

#[tokio::test]
async fn create_from_makes_a_clone_of_its_source() {
    let tmp = TempDir::new().unwrap();
    let (r, src) = fork_rig(&tmp, &["lead"], &[("writer", WRITER)]).await;
    let lead = &r.callers[0];
    let out = r.create_as(lead, json!({"from": from(&src, 5)})).await;
    assert_eq!(out["bundle"], "writer", "{out}");
    assert_eq!(
        out["model"], "src-model",
        "the clone's own model: the source's"
    );
    assert_eq!(out["from"], from(&src, 5));
    assert_eq!(out["copied"], 3);
    let id = id_of(&out);
    assert_eq!(
        forks_of(&r, &src),
        std::slice::from_ref(&id),
        "made by fork"
    );
    let rest = |who: &str| {
        let mut m = r.meta(who);
        m.remove("forked_from");
        m.remove("can");
        m
    };
    assert_eq!(rest(&id), rest(&src), "the record is the source's");
    // its lines are the rules' for its bundle (no provider or store on this source), not a copy
    let mut want = r.meta(&r.reg)["rules"]["lines"]["writer"]
        .as_object()
        .cloned()
        .unwrap();
    want.remove("$provider");
    want.remove("$store");
    assert_eq!(r.meta(&id)["can"], Value::Object(want));
    // it sits at the source's level, under the caller
    assert_eq!(r.parent(&id), r.parent(&src));
    // the source is untouched
    assert_eq!(r.meta(&src)["task"]["label"], "old task");
}

/// The registry makes a child as itself; who asked for it is known when the kernel says the child
/// is added (a clone too), and forgotten once the make ended.
#[tokio::test]
async fn who_asked_is_known_while_a_child_is_made() {
    let tmp = TempDir::new().unwrap();
    let (r, src) = fork_rig(&tmp, &["lead"], &[("writer", WRITER)]).await;
    let lead = r.callers[0].as_str();
    let makes = Makes::of(&r.kernel);
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (keep, at) = (Arc::clone(&seen), Arc::clone(&makes));
    let _tap = r.kernel.add_state_subscriber(Arc::new(move |ev, _| {
        if ev["kind"] == "added" {
            let id = ev["agent_id"].as_str().unwrap_or("").to_string();
            let asker = at.asker(&id);
            keep.lock().unwrap().push((id, asker));
        }
    }));
    let fresh = id_of(&r.create_as(lead, json!({"bundle": "writer"})).await);
    let clone = id_of(&r.create_as(lead, json!({"from": from(&src, 5)})).await);
    let by = Some(AgentId::from(lead));
    assert_eq!(
        *seen.lock().unwrap(),
        [(fresh.clone(), by.clone()), (clone.clone(), by)]
    );
    assert_eq!(makes.asker(&fresh), None);
    assert_eq!(makes.asker(&clone), None);
}

/// A clone meets the rules as a fresh child does: its bundle must be one the asker may start,
/// and a line the source holds on its own id is no line of the clone (it would reach the
/// source's tree from below); a `$self` rule line names the clone.
#[tokio::test]
async fn create_from_meets_the_rules_and_never_copies_the_sources_lines() {
    let tmp = TempDir::new().unwrap();
    let (r, src) = fork_rig(
        &tmp,
        &["lead"],
        &[("writer", WRITER), ("reviewer", REVIEWER)],
    )
    .await;
    let lead = &r.callers[0];
    let up = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "update_agent", "id": src, "can": {src.as_str(): {"update": ["can"]}}}),
    )
    .await;
    assert!(up.get("error").is_none(), "{up}");
    let mut rules = r.meta(&r.reg)["rules"].clone();
    rules["lines"]["writer"]["$self"] = json!({"update": ["can"]});
    let up = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "update_agent", "id": r.reg, "rules": rules.clone()}),
    )
    .await;
    assert!(up.get("error").is_none(), "{up}");
    let id = id_of(&r.create_as(lead, json!({"from": from(&src, 5)})).await);
    let can = r.meta(&id)["can"].clone();
    assert!(
        can.get(src.as_str()).is_none(),
        "no line on its source: {can}"
    );
    assert_eq!(can[id.as_str()], json!({"update": ["can"]}), "{can}");
    // the rules no longer let the lead start a writer: no clone of one either
    rules["create"]["caller.tools"] = json!(["reviewer"]);
    let up = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "update_agent", "id": r.reg, "rules": rules}),
    )
    .await;
    assert!(up.get("error").is_none(), "{up}");
    let before = forks_of(&r, &src).len();
    let out = r.create_as(lead, json!({"from": from(&src, 5)})).await;
    assert_eq!(out["reason"], "not_allowed", "{out}");
    assert_eq!(forks_of(&r, &src).len(), before, "nothing forked");
}

/// An agent that clones itself gives the clone, made beside it, no line it does not hold now:
/// a line taken from it stays off the clone, a narrowed one stays narrowed.
#[tokio::test]
async fn a_clone_of_the_asker_gets_only_the_lines_the_asker_still_holds() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("sublead", SUBLEAD), ("writer", WRITER)]).await;
    let lead = &r.callers[0];
    let mut rules = r.meta(&r.reg)["rules"].clone();
    rules["lines"]["sublead"]["$self"] = json!({"update": ["can"]});
    let sub = {
        let up = json!({"type": "update_agent", "id": r.reg, "rules": rules});
        let up = send(&r.kernel, "kernel_state", up).await;
        assert!(up.get("error").is_none(), "{up}");
        id_of(&r.create_as(lead, json!({"bundle": "sublead"})).await)
    };
    let whole = r.meta(&sub)["can"].clone();
    assert!(whole.get(NOTES).is_some(), "the rules give it: {whole}");
    // its lead takes the notes away and leaves the registry's `create` alone
    let mut can = whole.clone();
    can.as_object_mut().unwrap().remove(NOTES);
    can[r.reg.as_str()] = json!({"call": ["create"]});
    let up = json!({"type": "update_agent", "id": sub, "can": can.clone()});
    let up = send(&r.kernel, "kernel_state", up).await;
    assert!(up.get("error").is_none(), "{up}");
    let id = id_of(&r.create_as(&sub, json!({"from": from(&sub, 5)})).await);
    assert_eq!(r.parent(&id), r.parent(&sub), "beside it");
    // its own lines, the one on itself made the clone's
    let own = can.as_object_mut().unwrap().remove(sub.as_str()).unwrap();
    can[id.as_str()] = own;
    assert_eq!(r.meta(&id)["can"], can);
}

/// A value the rules give a create line as text (`"true"`) is, on the child's own record, the
/// value the named bundle's record declares (aisixteen/fantastic#1313). It is still the same line:
/// an agent made with it that clones itself gives it to the clone.
#[tokio::test]
async fn a_clone_of_the_asker_keeps_a_create_line_the_rules_give_as_text() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("sublead", SUBLEAD), ("writer", WRITER)]).await;
    // `daemon` is the bundle's own field, `delete_lock` every record's, `root` declared as text
    let hm = fantastic_core::HANDLER_MODULE;
    let line = |fields: Value| json!({"create": {"who": ["*"], "what": {hm: fields}}});
    let text = line(json!({"daemon": "true", "delete_lock": "false", "root": "7"}));
    let typed = line(json!({"daemon": true, "delete_lock": false, "root": "7"}));
    let mut rules = r.meta(&r.reg)["rules"].clone();
    rules["lines"]["sublead"]["$self"] = text.clone();
    let up = json!({"type": "update_agent", "id": r.reg, "rules": rules});
    let up = send(&r.kernel, "kernel_state", up).await;
    assert!(up.get("error").is_none(), "{up}");
    assert_eq!(
        r.meta(&r.reg)["rules"]["lines"]["sublead"]["$self"],
        text,
        "the rules keep the line as written"
    );
    let sub = id_of(
        &r.create_as(&r.callers[0], json!({"bundle": "sublead"}))
            .await,
    );
    assert_eq!(r.meta(&sub)["can"][sub.as_str()], typed, "the child's line");
    let id = id_of(&r.create_as(&sub, json!({"from": from(&sub, 5)})).await);
    assert_eq!(r.meta(&id)["can"][id.as_str()], typed, "the clone's line");
}

#[tokio::test]
async fn create_from_with_a_bundle_is_refused_by_the_declaration() {
    let tmp = TempDir::new().unwrap();
    let (r, src) = fork_rig(
        &tmp,
        &["lead"],
        &[("writer", WRITER), ("reviewer", REVIEWER)],
    )
    .await;
    let before = r.meta(&src);
    for bundle in ["writer", "reviewer"] {
        let out = r
            .create_as(
                &r.callers[0],
                json!({"bundle": bundle, "from": from(&src, 5)}),
            )
            .await;
        assert_eq!(out["reason"], "bad_arg", "{out}");
        assert!(
            out["error"]
                .as_str()
                .unwrap()
                .contains("only one of bundle | from may be given"),
            "{out}"
        );
    }
    assert!(forks_of(&r, &src).is_empty(), "nothing forked");
    assert_eq!(r.meta(&src), before);
}

#[tokio::test]
async fn create_from_passes_fork_refusals_through() {
    let tmp = TempDir::new().unwrap();
    let (r, src) = fork_rig(&tmp, &["lead"], &[("writer", WRITER)]).await;
    let lead = &r.callers[0];
    for (at, reason) in [(99, "cuts_turn"), (98, "no_such_row")] {
        let out = r.create_as(lead, json!({"from": from(&src, at)})).await;
        assert_eq!(out["reason"], reason, "{out}");
        assert_eq!(out["at"], at);
        assert_eq!(out["hint"], "a hint");
        assert!(out["error"].as_str().unwrap().starts_with("fork:"), "{out}");
        assert!(forks_of(&r, &src).is_empty());
        assert_eq!(
            r.running(&["writer"]).await,
            vec![src.clone()],
            "only the source runs"
        );
    }
}

#[tokio::test]
async fn create_from_an_agent_outside_the_callers_reach_is_refused() {
    let tmp = TempDir::new().unwrap();
    let (r, src) = fork_rig(&tmp, &["lead", "other"], &[("writer", WRITER)]).await;
    // the source is the lead's child: outside `other`'s tree
    let out = r
        .create_as(&r.callers[1], json!({"from": from(&src, 5)}))
        .await;
    assert!(out.get("error").is_some(), "{out}");
    assert!(forks_of(&r, &src).is_empty());
}

#[tokio::test]
async fn create_from_unknown_source_is_not_found() {
    let tmp = TempDir::new().unwrap();
    let (r, _src) = fork_rig(&tmp, &["lead"], &[("writer", WRITER)]).await;
    let out = r
        .create_as(&r.callers[0], json!({"from": from("ghost", 5)}))
        .await;
    assert_eq!(out["reason"], "not_found", "{out}");
}

#[tokio::test]
async fn the_registry_is_drawn_by_its_renderer_and_reads_its_cards() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("writer", WRITER)]).await;
    let out = send(&r.kernel, &r.reg, json!({"type": "reflect"})).await;
    assert!(out.get("view").is_none(), "{out}");
    // its view reads the cards through base's reflect flags on the registry's own reflect
    let cards = send(
        &r.kernel,
        &r.reg,
        json!({"type": "reflect", "bundles": "all", "bundle_names": ["writer"]}),
    )
    .await;
    assert_eq!(
        cards["bundles"][0]["record"]["post_system_prompt"], "You write clearly and briefly.",
        "{cards}"
    );
    assert_eq!(
        cards["bundles"].as_array().map(Vec::len),
        Some(1),
        "{cards}"
    );
    let html = team_agent_view::renderer(crate::VIEW, crate::VIEW_MODEL, &[]);
    assert!(html.contains("export function mount(ctx)"));
    assert!(!html.contains("{{"), "every placeholder is filled");
}

// ── what the registry publishes (one model, many view-models) ────────

/// The next `fleet_changed` a watcher of the registry got, waiting up to 5 s.
async fn next_fleet(rx: &mut fantastic_kernel::inbox::InboxReceiver) -> Value {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let left = deadline
            .checked_duration_since(tokio::time::Instant::now())
            .expect("no fleet_changed within 5 s");
        let item = tokio::time::timeout(left, rx.recv())
            .await
            .expect("no fleet_changed within 5 s")
            .expect("inbox open");
        if item.payload["type"] == FLEET_CHANGED {
            return (*item.payload).clone();
        }
    }
}

/// Every `fleet_changed` that landed so far, after the tap had a moment to run.
async fn fleet_so_far(rx: &mut fantastic_kernel::inbox::InboxReceiver) -> Vec<Value> {
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let mut out = Vec::new();
    while let Some(item) = rx.try_recv() {
        if item.payload["type"] == FLEET_CHANGED {
            out.push((*item.payload).clone());
        }
    }
    out
}

#[tokio::test]
async fn a_create_and_a_delete_each_publish_fleet_changed_on_the_registry() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("writer", WRITER)]).await;
    let lead = r.callers[0].clone();
    let w = AgentId::from("_t_view");
    let mut rx = r.kernel.ensure_inbox(&w);
    assert!(
        fantastic_kernel::send::as_operator(r.kernel.watch(&AgentId::from(r.reg.as_str()), w))
            .await
            .is_none()
    );
    // the registry follows from its create on (its `boot`): no call to it comes first
    let id = id_of(&r.create_as(&lead, json!({"bundle": "writer"})).await);
    assert_eq!(
        next_fleet(&mut rx).await,
        json!({"type": FLEET_CHANGED, "change": "added", "agent": id, "bundle": "writer"})
    );
    let gone = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "delete_agent", "id": id}),
    )
    .await;
    assert_eq!(gone["deleted"], true, "{gone}");
    assert_eq!(
        next_fleet(&mut rx).await,
        json!({"type": FLEET_CHANGED, "change": "removed", "agent": id, "bundle": "writer"})
    );
}

#[tokio::test]
async fn an_agent_on_no_card_changes_no_fleet_and_the_tap_starts_once() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("writer", WRITER)]).await;
    let w = AgentId::from("_t_view");
    let mut rx = r.kernel.ensure_inbox(&w);
    assert!(
        fantastic_kernel::send::as_operator(r.kernel.watch(&AgentId::from(r.reg.as_str()), w))
            .await
            .is_none()
    );
    r.running(&["writer"]).await;
    card(&r, "writer").await;
    create(
        &r.kernel,
        json!({"handler_module": "caller.tools", "id": "plain"}),
    )
    .await;
    send(
        &r.kernel,
        "kernel_state",
        json!({"type": "delete_agent", "id": "plain"}),
    )
    .await;
    assert_eq!(fleet_so_far(&mut rx).await, Vec::<Value>::new());
    // two calls, one tap: a create is published once
    let id = id_of(
        &r.create_as(&r.callers[0], json!({"bundle": "writer"}))
            .await,
    );
    let got = fleet_so_far(&mut rx).await;
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0]["agent"], json!(id));
}

#[tokio::test]
async fn a_tool_bundle_the_rules_hand_lines_to_is_in_the_fleet() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("writer", WRITER)]).await;
    // the rules hand a tool bundle lines (a program agent, a scheduler): its agents are fleet
    let mut cur = r
        .kernel
        .resolve_target(r.reg.as_str())
        .unwrap()
        .record()
        .meta
        .get("rules")
        .cloned()
        .unwrap();
    cur["lines"]["caller.tools"] = json!({});
    let rules = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "update_agent", "id": r.reg, "rules": cur}),
    )
    .await;
    assert!(rules.get("error").is_none(), "{rules}");
    let w = AgentId::from("_t_view");
    let mut rx = r.kernel.ensure_inbox(&w);
    assert!(
        fantastic_kernel::send::as_operator(r.kernel.watch(&AgentId::from(r.reg.as_str()), w))
            .await
            .is_none()
    );
    create(
        &r.kernel,
        json!({"handler_module": "caller.tools", "id": "prog"}),
    )
    .await;
    assert_eq!(
        next_fleet(&mut rx).await,
        json!({"type": FLEET_CHANGED, "change": "added", "agent": "prog", "bundle": "caller.tools"})
    );
    let gone = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "delete_agent", "id": "prog"}),
    )
    .await;
    assert_eq!(gone["deleted"], true, "{gone}");
    assert_eq!(
        next_fleet(&mut rx).await,
        json!({"type": FLEET_CHANGED, "change": "removed", "agent": "prog", "bundle": "caller.tools"})
    );
}

#[tokio::test]
async fn the_registrys_delete_removes_its_fleet_tap_from_the_kernel() {
    let tmp = TempDir::new().unwrap();
    // a card with no `$registry` grant: an agent made on it directly is a plain create
    let plain = include_str!("../testdata/plainer/bundle.yaml");
    let r = rig(&tmp, &["lead"], &[("plainer", plain)]).await;
    let me = AgentId::from(r.reg.as_str());
    let w = AgentId::from("_t_view");
    let mut rx = r.kernel.ensure_inbox(&w);
    assert!(
        fantastic_kernel::send::as_operator(r.kernel.watch(&me, w.clone()))
            .await
            .is_none()
    );
    // the registry follows from its create on (its boot)
    create(
        &r.kernel,
        json!({"handler_module": "plainer", "id": "w_one"}),
    )
    .await;
    assert_eq!(next_fleet(&mut rx).await["agent"], "w_one");
    // the registry's delete removes its tap; made again under that id, it follows again, once
    let gone = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "delete_agent", "id": r.reg}),
    )
    .await;
    assert_eq!(gone["deleted"], true, "{gone}");
    create(
        &r.kernel,
        json!({"handler_module": HANDLER_MODULE, "id": r.reg}),
    )
    .await;
    let _ = fleet_so_far(&mut rx).await;
    assert!(fantastic_kernel::send::as_operator(r.kernel.watch(&me, w))
        .await
        .is_none());
    create(
        &r.kernel,
        json!({"handler_module": "plainer", "id": "w_two"}),
    )
    .await;
    let got = fleet_so_far(&mut rx).await;
    let two: Vec<&Value> = got.iter().filter(|e| e["agent"] == "w_two").collect();
    assert_eq!(
        two.len(),
        1,
        "one tap, the deleted registry's is gone: {got:?}"
    );
    // the shutdown hook drops the tap too
    let b = AgenticResourcesBundle::default();
    b.follow_once(&me, &r.kernel);
    assert_eq!(b.taps.lock().unwrap().len(), 1);
    Handler::on_shutdown(&b, &me, &r.kernel).await.unwrap();
    assert!(b.taps.lock().unwrap().is_empty());
}

/// The registry's `reflect`: an agent whose bundle the rules name sees only the cards it may
/// start, each with its purpose; the operator sees every card, its directive too (the view
/// draws it), which an agent's context would only carry along.
#[tokio::test]
async fn reflect_lists_the_cards_the_asker_may_start() {
    let tmp = TempDir::new().unwrap();
    let r = rig(
        &tmp,
        &["lead"],
        &[
            ("writer", WRITER),
            ("reviewer", REVIEWER),
            ("sublead", SUBLEAD),
        ],
    )
    .await;
    let lead = &r.callers[0];
    let sub = id_of(&r.create_as(lead, json!({"bundle": "sublead"})).await);
    let names = |v: &Value| -> Vec<String> {
        v["bundles"]
            .as_array()
            .unwrap_or_else(|| panic!("{v}"))
            .iter()
            .filter_map(|b| b["name"].as_str().map(str::to_string))
            .collect()
    };
    let all = r.op(json!({"type": "reflect"})).await;
    assert_eq!(names(&all), vec!["reviewer", "sublead", "writer"]);
    // the sub-lead's card starts writers and sub-leads only
    let mine = r.call(&sub, &r.reg, json!({"type": "reflect"})).await;
    assert_eq!(names(&mine), vec!["sublead", "writer"], "{mine}");
    let w = mine["bundles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == "writer")
        .unwrap();
    assert_eq!(w["purpose"], "Writes the first draft of a text.");
    assert!(w.get("directive").is_none(), "{w}");
    assert!(all["bundles"][0]["directive"].is_string(), "{all}");
}

/// A folder's bundle that failed to load is a row of the page's list with its `error`, as base's
/// own catalog lists it: a broken one of a name nobody else has, and one that would override a
/// bundle of the kernel's own, which stays live. An agent the rules name is told of neither.
#[tokio::test]
async fn reflect_lists_a_bundle_that_failed_to_load_with_its_error() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp, &["lead"], &[("writer", WRITER), ("bad", "x")]).await;
    let own = "base: forkable.tools\nsentence: Shipped.\nrecord:\n  post_system_prompt: shipped\n";
    r.kernel.bundles.register_meta_yaml("own", own).unwrap();
    write_cards(&r.kernel, &[], &[("own", "x")]);
    let failed = |v: &Value| -> Vec<Value> {
        let rows = v["bundles"].as_array().unwrap_or_else(|| panic!("{v}"));
        let bad = rows.iter().filter(|b| b.get("error").is_some());
        bad.cloned().collect()
    };
    // the kernel's own words for a text that is no bundle
    let why = |name: &str| r.kernel.bundles.register_meta_yaml(name, "x").unwrap_err();
    let all = r.op(json!({"type": "reflect"})).await;
    assert_eq!(
        failed(&all),
        [
            json!({"name": "bad", "error": why("bad")}),
            json!({"name": "own", "error": why("own")}),
        ],
        "{all}"
    );
    let live = |b: &Value| b["name"] == "own" && b["directive"] == "shipped";
    assert!(all["bundles"].as_array().unwrap().iter().any(live), "{all}");
    let mine = r
        .call(&r.callers[0], &r.reg, json!({"type": "reflect"}))
        .await;
    assert!(failed(&mine).is_empty(), "{mine}");
}

/// The crate's refusal texts load, every call names a key the file holds with exactly its
/// parameters, and the file holds no key that no call names (#760).
#[test]
fn the_refusal_texts_match_their_calls() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let problems = fantastic_kernel::refusal::check::check_sources(&crate::REFUSAL_TEXTS, &root);
    assert!(problems.is_empty(), "{problems:#?}");
}

/// No refusal prose stays inline in the crate's error calls (#760).
#[test]
fn no_refusal_prose_stays_in_the_code() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let problems = fantastic_kernel::refusal::check::inline_prose(&root);
    assert!(problems.is_empty(), "{problems:#?}");
}

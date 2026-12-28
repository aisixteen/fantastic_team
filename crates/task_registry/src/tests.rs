//! Unit tests: every one is driven through `kernel.send`, as production is. A
//! `caller.tools` agent stands for any agent that makes calls (a lead, a worker); the
//! store is a real `ram_store`.

use super::*;
use fantastic_kernel::Agent;
use tempfile::TempDir;

/// Every call a `spy.tools` agent received: (agent, verb).
static SPIED: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

struct CallerBundle;

fantastic_kernel::stand_in_verbs!(caller_verbs { PingV "ping" {} });

/// The `Handler` boilerplate of a stand-in: its name, verbs and an open record.
macro_rules! stand_in {
    ($name:literal, $verbs:ident) => {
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
    stand_in!("caller", caller_verbs);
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
            other => Ok(Some(json!({"ok": true, "verb": other}))),
        }
    }
}

/// Records every verb it is sent.
struct SpyBundle;

fantastic_kernel::stand_in_verbs!(spy_verbs { PingV "ping" {} });

#[async_trait]
impl Handler for SpyBundle {
    stand_in!("spy", spy_verbs);
    async fn handle(
        &self,
        agent_id: &AgentId,
        call: Self::Call,
        _kernel: &Arc<Kernel>,
    ) -> Result<Reply, BundleError> {
        let payload = call.payload();
        let verb = payload.get("type").and_then(Value::as_str).unwrap_or("");
        SPIED
            .lock()
            .unwrap()
            .push((agent_id.as_str().to_string(), verb.to_string()));
        Ok(Some(json!({"ok": true})))
    }
}

mod errors;

const WRITE_VERBS: [&str; 7] = ["add", "assign", "status", "report", "list", "get", "pull"];

/// A complete call of `verb` (the entry refuses an incomplete one before the registry
/// is asked anything).
fn whole(verb: &str) -> Value {
    let mut p = json!({"type": verb, "id": "t"});
    if verb == "list" || verb == "pull" {
        p = json!({"type": verb});
    }
    match verb {
        "add" => p["source"] = json!("gh:o/r#1"),
        "assign" => p["holder"] = json!("lead"),
        "status" => p["status"] = json!("done"),
        _ => {}
    }
    p
}

fn new_kernel() -> Kernel {
    let mut kernel = Kernel::new();
    kernel.bundles.register(
        fantastic_core::HANDLER_MODULE,
        fantastic_core::KernelStateBundle::default(),
    );
    kernel.bundles.register("caller.tools", CallerBundle);
    kernel.bundles.register("spy.tools", SpyBundle);
    kernel.bundles.register(
        fantastic_ram_store::HANDLER_MODULE,
        fantastic_ram_store::RamStoreBundle::default(),
    );
    kernel
        .bundles
        .register(HANDLER_MODULE, TaskRegistryBundle::default());
    kernel.bundles.register("tracker.tools", TrackerBundle);
    kernel
        .bundles
        .register("odd_store.tools", errors::OddStoreBundle);
    kernel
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

struct Rig {
    kernel: Arc<Kernel>,
    reg: String,
    store: String,
}

/// `lead` -> `sublead` -> `worker`, a `ram_store`, and a registry on it. The leads may
/// call the registry; the worker holds no grant on it.
async fn rig(tmp: &TempDir) -> Rig {
    let kernel = Arc::new(new_kernel());
    let root = Agent::new(
        AgentId::from("kernel_state"),
        Some(fantastic_core::HANDLER_MODULE.to_string()),
        None,
        Map::new(),
        tmp.path().join(".fantastic"),
        false,
    );
    fantastic_kernel::test_support::register(&kernel, Arc::clone(&root));
    kernel.set_root(Arc::clone(&root));
    let store = fantastic_ram_store::test_support::ensure_memory(&kernel)
        .await
        .as_str()
        .to_string();
    let reg = "tr".to_string();
    create(
        &kernel,
        json!({"handler_module": "caller.tools", "id": "lead"}),
    )
    .await;
    create(
        &kernel,
        json!({"handler_module": "caller.tools", "id": "sublead", "parent_id": "lead"}),
    )
    .await;
    create(
        &kernel,
        json!({"handler_module": "caller.tools", "id": "worker", "parent_id": "sublead"}),
    )
    .await;
    let r = Rig { kernel, reg, store };
    r.make_registry("tr").await;
    r
}

impl Rig {
    /// A registry agent `id` on the rig's store, wired both ends.
    async fn make_registry(&self, id: &str) {
        create(
            &self.kernel,
            json!({"handler_module": HANDLER_MODULE, "id": id,
                   "task_store_id": self.store,
                   "can": {self.store.clone(): {"call": ["append", "read", "prune"]}}}),
        )
        .await;
        // the leads may call every registry made here
        for who in ["lead", "sublead"] {
            fantastic_kernel::test_support::grant(
                &self.kernel,
                who,
                id,
                json!({"call": WRITE_VERBS}),
            );
        }
    }

    /// The operator calls the registry.
    async fn op(&self, payload: Value) -> Value {
        send(&self.kernel, &self.reg, payload).await
    }

    /// `who` calls the registry as itself.
    async fn call(&self, who: &str, payload: Value) -> Value {
        self.call_on(who, &self.reg, payload).await
    }

    async fn call_on(&self, who: &str, target: &str, payload: Value) -> Value {
        fantastic_kernel::test_support::as_agent(who, send(&self.kernel, target, payload)).await
    }

    async fn dump_rows(&self) -> Vec<Value> {
        let d = send(&self.kernel, &self.store, json!({"type": "dump"})).await;
        d["tables"]["rows"].as_array().cloned().unwrap_or_default()
    }

    async fn add(&self, who: &str, id: &str, extra: Value) -> Value {
        let mut p = json!({"type": "add", "id": id, "source": format!("src:{id}")});
        for (k, v) in extra.as_object().cloned().unwrap_or_default() {
            p[k] = v;
        }
        self.call(who, p).await
    }
}

#[tokio::test]
async fn refuses_every_verb_without_task_store_id() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    create(
        &r.kernel,
        json!({"handler_module": HANDLER_MODULE, "id": "bare"}),
    )
    .await;
    let refl = send(&r.kernel, "bare", json!({"type": "reflect"})).await;
    assert_eq!(refl["enabled"], false, "{refl}");
    for verb in WRITE_VERBS {
        let out = send(&r.kernel, "bare", whole(verb)).await;
        assert_eq!(out["reason"], "disabled", "{verb}: {out}");
    }
}

#[tokio::test]
async fn add_appends_one_row_to_the_store_agent() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    let added = r
        .add(
            "lead",
            "t1",
            json!({"source": "gh:o/r#12", "holder": "sublead"}),
        )
        .await;
    assert_eq!(added["id"], "t1", "{added}");
    let rows = r.dump_rows().await;
    let tasks: Vec<&Value> = rows.iter().filter(|x| x["row"]["kind"] == "task").collect();
    assert_eq!(tasks.len(), 1, "{rows:?}");
    assert!(
        tasks[0]["owner"].as_str().unwrap().ends_with("|tr"),
        "owned by the registry: {}",
        tasks[0]["owner"]
    );
    assert_eq!(tasks[0]["row"]["task_id"], "t1");
    assert_eq!(tasks[0]["row"]["content"], added);
    assert_eq!(added["source"], "gh:o/r#12");
    assert_eq!(added["status"], "waiting");
    assert_eq!(added["holder"], "sublead");
    let got = r.call("lead", json!({"type": "get", "id": "t1"})).await;
    let mut want = added.clone();
    want["children"] = json!([]);
    assert_eq!(got, want);
}

#[tokio::test]
async fn add_refuses_duplicate_id_and_unknown_parent() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    assert_eq!(r.add("lead", "t1", json!({})).await["id"], "t1");
    let dup = r.add("lead", "t1", json!({})).await;
    assert_eq!(dup["reason"], "exists", "{dup}");
    let orphan = r.add("lead", "t2", json!({"parent": "nope"})).await;
    assert_eq!(orphan["reason"], "not_found", "{orphan}");
    let none = r.call("lead", json!({"type": "list"})).await;
    assert_eq!(none["tasks"].as_array().unwrap().len(), 1, "{none}");
}

#[tokio::test]
async fn get_unknown_is_not_found() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    let out = r.call("lead", json!({"type": "get", "id": "ghost"})).await;
    assert_eq!(out["reason"], "not_found", "{out}");
}

#[tokio::test]
async fn source_is_opaque_and_nothing_is_pushed() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    // a spy the registry could call if it wanted to: it is wired both ends
    create(
        &r.kernel,
        json!({"handler_module": "spy.tools", "id": "spy"}),
    )
    .await;
    fantastic_kernel::test_support::grant(&r.kernel, "tr", "spy", json!({"call": ["*"]}));
    for (i, src) in ["gh:o/r#12", "jira:KEY-5", "9f3 !? random \u{1F600}"]
        .iter()
        .enumerate()
    {
        let id = format!("t{i}");
        let out = r.add("lead", &id, json!({"source": src})).await;
        assert_eq!(out["source"], *src, "verbatim: {out}");
        assert_eq!(out["update_to"], *src, "update_to defaults to source");
    }
    let own = r
        .add(
            "lead",
            "t9",
            json!({"source": "gh:o/r#1", "update_to": "jira:KEY-9"}),
        )
        .await;
    assert_eq!(own["update_to"], "jira:KEY-9");
    r.call(
        "lead",
        json!({"type": "status", "id": "t0", "status": "done"}),
    )
    .await;
    r.call(
        "lead",
        json!({"type": "assign", "id": "t0", "holder": "worker"}),
    )
    .await;
    assert!(
        SPIED.lock().unwrap().iter().all(|(a, _)| a != "spy"),
        "the registry called a source agent"
    );
    // all its traffic went to the store: one row per task
    let rows = r.dump_rows().await;
    assert_eq!(rows.len(), 4, "4 adds; status + assign replaced t0's: {rows:?}");
}

#[tokio::test]
async fn assign_sets_holder_and_history() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    let a = r
        .call(
            "lead",
            json!({"type": "assign", "id": "t1", "holder": "sublead"}),
        )
        .await;
    assert_eq!(a["holder"], "sublead", "{a}");
    let h = a["history"].as_array().unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(
        (h[0]["from"].clone(), h[0]["to"].clone(), h[0]["by"].clone()),
        (Value::Null, json!("sublead"), json!("lead"))
    );
    assert!(h[0]["at"].as_f64().unwrap() > 0.0);
    // a held task: assign replaces its holder, and the change goes to the history
    let again = r
        .call(
            "lead",
            json!({"type": "assign", "id": "t1", "holder": "worker"}),
        )
        .await;
    assert_eq!(again["holder"], "worker", "{again}");
    let got = r.call("lead", json!({"type": "get", "id": "t1"})).await;
    assert_eq!(got["holder"], "worker");
    let h = got["history"].as_array().unwrap();
    assert_eq!(h.len(), 2);
    assert_eq!(
        (h[1]["from"].clone(), h[1]["to"].clone(), h[1]["by"].clone()),
        (json!("sublead"), json!("worker"), json!("lead"))
    );
    // the operator assigns as null
    r.add("lead", "t2", json!({})).await;
    let op = r
        .op(json!({"type": "assign", "id": "t2", "holder": "worker"}))
        .await;
    assert_eq!(op["history"][0]["by"], Value::Null, "{op}");
}

#[tokio::test]
async fn assign_agent_to_agent_and_to_subtree_and_back_keeps_history() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    r.call(
        "lead",
        json!({"type": "assign", "id": "t1", "holder": "sublead"}),
    )
    .await;
    let two = r
        .call(
            "sublead",
            json!({"type": "assign", "id": "t1", "holder": {"subtree": "lead"}}),
        )
        .await;
    assert_eq!(two["holder"], json!({"subtree": "lead"}), "{two}");
    let three = r
        .call(
            "lead",
            json!({"type": "assign", "id": "t1", "holder": "worker"}),
        )
        .await;
    assert_eq!(three["holder"], "worker", "{three}");
    let h = three["history"].as_array().unwrap();
    assert_eq!(h.len(), 3);
    let steps: Vec<(Value, Value, Value)> = h
        .iter()
        .map(|x| (x["from"].clone(), x["to"].clone(), x["by"].clone()))
        .collect();
    assert_eq!(
        steps,
        vec![
            (Value::Null, json!("sublead"), json!("lead")),
            (
                json!("sublead"),
                json!({"subtree": "lead"}),
                json!("sublead")
            ),
            (json!({"subtree": "lead"}), json!("worker"), json!("lead")),
        ]
    );
}

#[tokio::test]
async fn holder_must_exist() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    let add = r.add("lead", "t0", json!({"holder": "nobody"})).await;
    assert_eq!(add["reason"], "not_found", "{add}");
    r.add("lead", "t1", json!({})).await;
    let a = r
        .call(
            "lead",
            json!({"type": "assign", "id": "t1", "holder": "nobody"}),
        )
        .await;
    assert_eq!(a["reason"], "not_found", "{a}");
    let sub = r
        .call(
            "lead",
            json!({"type": "assign", "id": "t1", "holder": {"subtree": "nobody"}}),
        )
        .await;
    assert_eq!(sub["reason"], "not_found", "{sub}");
    r.call(
        "lead",
        json!({"type": "assign", "id": "t1", "holder": "worker"}),
    )
    .await;
    let re = r
        .call(
            "lead",
            json!({"type": "assign", "id": "t1", "holder": "nobody"}),
        )
        .await;
    assert_eq!(re["reason"], "not_found", "{re}");
    let got = r.call("lead", json!({"type": "get", "id": "t1"})).await;
    assert_eq!(got["holder"], "worker", "unchanged");
}

#[tokio::test]
async fn status_sets_and_rejects_unknown() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    for s in ["waiting", "running", "blocked", "done", "failed", "paused"] {
        let out = r
            .call("lead", json!({"type": "status", "id": "t1", "status": s}))
            .await;
        assert_eq!(out["status"], s, "{out}");
    }
    let bad = r
        .call(
            "lead",
            json!({"type": "status", "id": "t1", "status": "finished"}),
        )
        .await;
    assert_eq!(bad["reason"], "bad_arg", "{bad}");
    let got = r.call("lead", json!({"type": "get", "id": "t1"})).await;
    assert_eq!(got["status"], "paused", "unchanged by the bad one");
    let bad_add = r.add("lead", "t2", json!({"status": "nope"})).await;
    assert_eq!(bad_add["reason"], "bad_arg", "{bad_add}");
    let ghost = r
        .call(
            "lead",
            json!({"type": "status", "id": "ghost", "status": "done"}),
        )
        .await;
    assert_eq!(ghost["reason"], "not_found");
}

#[tokio::test]
async fn report_records_last_report_from_own_subtree() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({"holder": "worker"})).await;
    let one = r
        .call(
            "lead",
            json!({"type": "report", "id": "t1", "from": "worker", "state": "running",
                   "result": {"pct": 40}}),
        )
        .await;
    let rep = &one["report"];
    assert_eq!(
        (
            rep["from"].clone(),
            rep["state"].clone(),
            rep["result"].clone()
        ),
        (json!("worker"), json!("running"), json!({"pct": 40})),
        "{one}"
    );
    assert!(rep["at"].as_f64().unwrap() > 0.0);
    // the default `from` is the caller; a second report replaces the first
    let two = r
        .call(
            "sublead",
            json!({"type": "report", "id": "t1", "state": "done", "result": "ok"}),
        )
        .await;
    assert_eq!(two["report"]["from"], "sublead", "{two}");
    let got = r.call("lead", json!({"type": "get", "id": "t1"})).await;
    assert_eq!(got["report"], two["report"]);
    assert_eq!(got["report"]["state"], "done");
    let bad = r
        .call(
            "lead",
            json!({"type": "report", "id": "t1", "state": "finished"}),
        )
        .await;
    assert_eq!(bad["reason"], "bad_arg", "{bad}");
}

#[tokio::test]
async fn report_for_an_agent_outside_the_callers_subtree_is_refused() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    // sublead reports for its parent: not its subtree
    let up = r
        .call(
            "sublead",
            json!({"type": "report", "id": "t1", "from": "lead", "state": "done"}),
        )
        .await;
    assert_eq!(up["reason"], "not_in_subtree", "{up}");
    // worker is below sublead but a sibling-free check: lead -> sublead is fine, the
    // reverse is not
    let ghost = r
        .call(
            "lead",
            json!({"type": "report", "id": "t1", "from": "nobody", "state": "done"}),
        )
        .await;
    assert_eq!(ghost["reason"], "not_found", "{ghost}");
    let got = r.call("lead", json!({"type": "get", "id": "t1"})).await;
    assert_eq!(got["report"], Value::Null, "the entry is unchanged");
    let rows = r.dump_rows().await;
    assert_eq!(rows.len(), 1, "no row was written: {rows:?}");
}

#[tokio::test]
async fn list_filters_by_parent_holder_and_status() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "b", json!({"holder": "sublead"})).await;
    r.add(
        "lead",
        "a",
        json!({"parent": "b", "holder": {"subtree": "sublead"}}),
    )
    .await;
    r.add("lead", "c", json!({"parent": "b", "status": "running"}))
        .await;
    let ids = |v: &Value| -> Vec<String> {
        v["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap().to_string())
            .collect()
    };
    let all = r.call("lead", json!({"type": "list"})).await;
    assert_eq!(ids(&all), ["a", "b", "c"], "sorted by id");
    let by_parent = r.call("lead", json!({"type": "list", "parent": "b"})).await;
    assert_eq!(ids(&by_parent), ["a", "c"]);
    let by_holder = r
        .call("lead", json!({"type": "list", "holder": "sublead"}))
        .await;
    assert_eq!(ids(&by_holder), ["b"]);
    let by_subtree = r
        .call(
            "lead",
            json!({"type": "list", "holder": {"subtree": "sublead"}}),
        )
        .await;
    assert_eq!(ids(&by_subtree), ["a"]);
    let by_status = r
        .call("lead", json!({"type": "list", "status": "running"}))
        .await;
    assert_eq!(ids(&by_status), ["c"]);
    let both = r
        .call(
            "lead",
            json!({"type": "list", "parent": "b", "status": "waiting"}),
        )
        .await;
    assert_eq!(ids(&both), ["a"]);
}

#[tokio::test]
async fn get_lists_children_and_history() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "top", json!({})).await;
    r.add("lead", "mid", json!({"parent": "top"})).await;
    r.add("lead", "leaf", json!({"parent": "mid"})).await;
    r.add("lead", "mid2", json!({"parent": "top"})).await;
    r.call(
        "lead",
        json!({"type": "assign", "id": "mid", "holder": "sublead"}),
    )
    .await;
    r.call(
        "lead",
        json!({"type": "assign", "id": "mid", "holder": "worker"}),
    )
    .await;
    let top = r.call("lead", json!({"type": "get", "id": "top"})).await;
    assert_eq!(top["children"], json!(["mid", "mid2"]), "{top}");
    let mid = r.call("lead", json!({"type": "get", "id": "mid"})).await;
    assert_eq!(mid["children"], json!(["leaf"]));
    assert_eq!(mid["parent"], "top");
    assert_eq!(mid["history"].as_array().unwrap().len(), 2);
    let leaf = r.call("lead", json!({"type": "get", "id": "leaf"})).await;
    assert_eq!(leaf["children"], json!([]));
    assert_eq!(leaf["parent"], "mid");
}

#[tokio::test]
async fn state_survives_a_registry_restart() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    r.add("lead", "t2", json!({"parent": "t1"})).await;
    r.call(
        "lead",
        json!({"type": "assign", "id": "t2", "holder": "worker"}),
    )
    .await;
    let before = r.call("lead", json!({"type": "list"})).await;
    let gone = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "delete_agent", "id": "tr"}),
    )
    .await;
    assert_eq!(gone["deleted"], true, "{gone}");
    r.make_registry("tr").await;
    let after = r.call("lead", json!({"type": "list"})).await;
    assert_eq!(after, before);
    assert_eq!(after["tasks"].as_array().unwrap().len(), 2);
}

/// Every change is a new copy of the task, so its newest state is on the last page of a long
/// history: a read goes on past the first page.
#[tokio::test]
async fn a_task_changed_more_often_than_one_page_reads_its_last_state() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    let first = r.add("lead", "t1", json!({})).await;
    // a page of earlier changes, written as the registry writes each one
    let row = json!({"kind": "task", "task_id": "t1", "content": first});
    let wrote = r
        .call_on(
            &r.reg,
            &r.store,
            json!({"type": "append", "rows": vec![row; PAGE as usize]}),
        )
        .await;
    assert!(wrote.get("error").is_none(), "{wrote}");
    r.call(
        "lead",
        json!({"type": "assign", "id": "t1", "holder": "worker"}),
    )
    .await;
    r.call(
        "lead",
        json!({"type": "status", "id": "t1", "status": "blocked"}),
    )
    .await;
    let one = r.call("lead", json!({"type": "get", "id": "t1"})).await;
    let all = r.call("lead", json!({"type": "list"})).await;
    for t in [&one, &all["tasks"][0]] {
        assert_eq!(t["holder"], "worker", "{t}");
        assert_eq!(t["status"], "blocked", "{t}");
    }
}

#[tokio::test]
async fn two_registries_on_one_store_do_not_mix() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.make_registry("tr2").await;
    r.add("lead", "mine", json!({})).await;
    let other = r
        .call_on(
            "lead",
            "tr2",
            json!({"type": "add", "id": "theirs", "source": "s"}),
        )
        .await;
    assert_eq!(other["id"], "theirs", "{other}");
    let ids = |v: &Value| -> Vec<String> {
        v["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap().to_string())
            .collect()
    };
    let one = r.call("lead", json!({"type": "list"})).await;
    let two = r.call_on("lead", "tr2", json!({"type": "list"})).await;
    assert_eq!(ids(&one), ["mine"]);
    assert_eq!(ids(&two), ["theirs"]);
    // the same id may exist in both
    assert_eq!(
        r.call_on(
            "lead",
            "tr2",
            json!({"type": "add", "id": "mine", "source": "s"})
        )
        .await["id"],
        "mine"
    );
    assert_eq!(r.dump_rows().await.len(), 3);
}

#[tokio::test]
async fn store_refusal_passes_through() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    assert!(fantastic_kernel::test_support::revoke(
        &r.kernel, "tr", &r.store
    ));
    let out = r.add("lead", "t2", json!({})).await;
    assert_eq!(out["reason"], "store_refused", "{out}");
    assert!(
        out["store_error"].as_str().is_some_and(|e| !e.is_empty()),
        "carries the store's own error: {out}"
    );
    // v9: a caller with no line on the store is a stranger to it
    assert_eq!(out["store_reason"], "unknown_agent", "{out}");
    let read = r.call("lead", json!({"type": "list"})).await;
    assert_eq!(
        read["reason"], "store_refused",
        "reads pass it through too: {read}"
    );
    // reopen the store: nothing was created by the refused add
    fantastic_kernel::test_support::grant(
        &r.kernel,
        "tr",
        &r.store,
        json!({"call": ["append", "read", "prune"]}),
    );
    let list = r.call("lead", json!({"type": "list"})).await;
    assert_eq!(list["tasks"].as_array().unwrap().len(), 1, "{list}");
}

// ── older copies of a task go once the new one is stored (team #524) ────────

/// The stored rows of task `id`.
async fn rows_of(r: &Rig, id: &str) -> Vec<Value> {
    r.dump_rows()
        .await
        .into_iter()
        .filter(|x| x["row"]["kind"] == "task" && x["row"]["task_id"] == id)
        .collect()
}

/// `n` earlier copies of `entry`, written as an older version of the registry left them.
async fn old_copies(r: &Rig, entry: &Value, n: usize) {
    let row = json!({"kind": "task", "task_id": entry["id"], "content": entry});
    let wrote = r
        .call_on(
            &r.reg,
            &r.store,
            json!({"type": "append", "rows": vec![row; n]}),
        )
        .await;
    assert!(wrote.get("error").is_none(), "{wrote}");
}

/// One round of changes of task `id`: a holder, a state, a report.
async fn change(r: &Rig, id: &str, i: usize) {
    let holder = ["worker", "sublead"][i % 2];
    let state = ["running", "blocked"][i % 2];
    for p in [
        json!({"type": "assign", "id": id, "holder": holder}),
        json!({"type": "status", "id": id, "status": state}),
        json!({"type": "report", "id": id, "state": state, "result": format!("round {i}")}),
    ] {
        let out = r.call("lead", p).await;
        assert!(out.get("error").is_none(), "{out}");
    }
}

#[tokio::test]
async fn a_task_keeps_one_row_however_often_it_changes() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    r.add("lead", "t2", json!({})).await;
    for i in 0..20 {
        change(&r, "t1", i).await;
        change(&r, "t2", i).await;
        assert_eq!(task_rows(&r).await, 2, "after round {i}");
    }
    // the one row is the whole task: every step of its history and its last report
    let got = r.call("lead", json!({"type": "get", "id": "t1"})).await;
    assert_eq!(got["history"].as_array().unwrap().len(), 20, "{got}");
    assert_eq!(got["report"]["result"], "round 19", "{got}");
    assert_eq!(got["holder"], "sublead", "{got}");
    let rows = rows_of(&r, "t1").await;
    let mut want = got.clone();
    want.as_object_mut().unwrap().remove("children");
    assert_eq!(rows[0]["row"]["content"], want);
}

#[tokio::test]
async fn the_list_history_and_report_are_the_same_after_a_restart() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    r.add("lead", "t2", json!({"parent": "t1"})).await;
    for i in 0..3 {
        change(&r, "t1", i).await;
        change(&r, "t2", i).await;
    }
    let list = r.call("lead", json!({"type": "list"})).await;
    let one = r.call("lead", json!({"type": "get", "id": "t1"})).await;
    let two = r.call("lead", json!({"type": "get", "id": "t2"})).await;
    assert_eq!(one["history"].as_array().unwrap().len(), 3, "{one}");
    assert_eq!(two["report"]["result"], "round 2", "{two}");
    let gone = send(
        &r.kernel,
        "kernel_state",
        json!({"type": "delete_agent", "id": "tr"}),
    )
    .await;
    assert_eq!(gone["deleted"], true, "{gone}");
    r.make_registry("tr").await;
    assert_eq!(r.call("lead", json!({"type": "list"})).await, list);
    assert_eq!(r.call("lead", json!({"type": "get", "id": "t1"})).await, one);
    assert_eq!(r.call("lead", json!({"type": "get", "id": "t2"})).await, two);
    assert_eq!(task_rows(&r).await, 2);
}

/// Two changes of one task sent together: both are in the task, and the one row left is
/// the newest copy.
#[tokio::test]
async fn two_changes_of_one_task_at_once_keep_the_newest_copy() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    for i in 0..10 {
        let holder = ["worker", "sublead"][i % 2];
        let state = ["running", "blocked"][i % 2];
        let (a, b) = tokio::join!(
            r.call(
                "lead",
                json!({"type": "assign", "id": "t1", "holder": holder})
            ),
            r.call(
                "sublead",
                json!({"type": "status", "id": "t1", "status": state})
            ),
        );
        assert!(a.get("error").is_none() && b.get("error").is_none(), "{a} {b}");
        let got = r.call("lead", json!({"type": "get", "id": "t1"})).await;
        assert_eq!(got["holder"], holder, "round {i}: {got}");
        assert_eq!(got["status"], state, "round {i}: {got}");
        assert_eq!(got["history"].as_array().unwrap().len(), i + 1, "{got}");
        let rows = rows_of(&r, "t1").await;
        assert_eq!(rows.len(), 1, "round {i}: {rows:?}");
        let mut want = got.clone();
        want.as_object_mut().unwrap().remove("children");
        assert_eq!(rows[0]["row"]["content"], want, "round {i}");
    }
}

/// A registry whose line on the store has no `prune`: every change is stored and answered
/// as before, the older copies stay. With the line, the next change of a task takes them.
#[tokio::test]
async fn a_refused_prune_leaves_the_change_whole_and_the_older_copies() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    fantastic_kernel::test_support::grant(
        &r.kernel,
        "tr",
        &r.store,
        json!({"call": ["append", "read"]}),
    );
    let added = r.add("lead", "t1", json!({})).await;
    assert_eq!(added["id"], "t1", "{added}");
    let out = r
        .call(
            "lead",
            json!({"type": "assign", "id": "t1", "holder": "worker"}),
        )
        .await;
    assert_eq!(out["holder"], "worker", "the change's own answer: {out}");
    let out = r
        .call(
            "lead",
            json!({"type": "status", "id": "t1", "status": "blocked"}),
        )
        .await;
    assert_eq!(out["status"], "blocked", "the change's own answer: {out}");
    assert_eq!(rows_of(&r, "t1").await.len(), 3, "nothing was deleted");
    let got = r.call("lead", json!({"type": "get", "id": "t1"})).await;
    assert_eq!((got["holder"].as_str(), got["status"].as_str()), (Some("worker"), Some("blocked")));
    fantastic_kernel::test_support::grant(
        &r.kernel,
        "tr",
        &r.store,
        json!({"call": ["append", "read", "prune"]}),
    );
    let out = r
        .call(
            "lead",
            json!({"type": "status", "id": "t1", "status": "done"}),
        )
        .await;
    assert_eq!(out["status"], "done", "{out}");
    let rows = rows_of(&r, "t1").await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["row"]["content"], out);
}

/// Copies an older version of the program left: a task's go with its next change, every
/// other task's with the next `add`. What the tasks say does not change.
#[tokio::test]
async fn copies_left_by_an_older_version_go_the_same_way() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    let t1 = r.add("lead", "t1", json!({"holder": "worker"})).await;
    let t2 = r.add("lead", "t2", json!({"holder": "sublead"})).await;
    // the newest copy of each is the last one written
    old_copies(&r, &t1, 3).await;
    old_copies(&r, &t2, 3).await;
    assert_eq!(task_rows(&r).await, 8);
    let list = r.call("lead", json!({"type": "list"})).await;
    let out = r
        .call(
            "lead",
            json!({"type": "status", "id": "t1", "status": "running"}),
        )
        .await;
    assert_eq!(out["status"], "running", "{out}");
    assert_eq!(rows_of(&r, "t1").await.len(), 1);
    assert_eq!(rows_of(&r, "t2").await.len(), 4, "another task's rows are not read by a change");
    r.add("lead", "t3", json!({})).await;
    assert_eq!(task_rows(&r).await, 3);
    let after = r.call("lead", json!({"type": "list"})).await;
    assert_eq!(after["tasks"][1], list["tasks"][1], "t2 reads as before");
    assert_eq!(after["tasks"][0]["history"], list["tasks"][0]["history"]);
}

fn vers(n: u32) -> Value {
    json!([{"repo": format!("o/r{n}"), "branch": format!("b{n}"), "commit": format!("c{n}")}])
}

fn fork() -> Value {
    json!({"agent": "ghost_agent", "mark": "m1"})
}

fn usage(i: u64, cr: u64, cw: u64, o: u64) -> Value {
    json!({"input_tokens": i, "cache_read_tokens": cr, "cache_write_tokens": cw, "output_tokens": o})
}

async fn task_rows(r: &Rig) -> usize {
    r.dump_rows()
        .await
        .iter()
        .filter(|x| x["row"]["kind"] == "task")
        .count()
}

#[tokio::test]
async fn add_records_versions_source_version_and_fork_from() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    let added = r
        .add(
            "lead",
            "t1",
            json!({"versions": vers(1), "source_version": "2026-10-01T00:00:00Z", "fork_from": fork(),
                   "holder": "sublead"}),
        )
        .await;
    assert_eq!(added["versions"], vers(1), "{added}");
    assert_eq!(added["source_version"], "2026-10-01T00:00:00Z");
    assert_eq!(added["fork_from"], fork());
    assert_eq!(
        added["history"][0]["versions"],
        vers(1),
        "first history item"
    );
    let got = r.call("lead", json!({"type": "get", "id": "t1"})).await;
    assert_eq!(got["versions"], vers(1));
    assert_eq!(got["fork_from"], fork());
    let rows = r.dump_rows().await;
    let row = rows.iter().find(|x| x["row"]["kind"] == "task").unwrap();
    assert_eq!(row["row"]["content"]["versions"], vers(1));
    assert_eq!(
        row["row"]["content"]["source_version"],
        "2026-10-01T00:00:00Z"
    );
    assert_eq!(row["row"]["content"]["fork_from"], fork());
}

#[tokio::test]
async fn add_without_the_new_facts_has_empty_defaults() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    let added = r.add("lead", "t1", json!({"holder": "sublead"})).await;
    assert_eq!(added["versions"], json!([]), "{added}");
    assert_eq!(added["source_version"], Value::Null);
    assert_eq!(added["fork_from"], Value::Null);
    assert_eq!(added["usage"], Value::Null);
    let keys: Vec<&String> = added["history"][0].as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), 4, "{keys:?}");
}

#[tokio::test]
async fn versions_must_be_a_list_of_repo_branch_commit() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    for bad in [
        json!("o/r@main"),
        json!({"repo": "a", "branch": "b", "commit": "c"}),
        json!([{"repo": "a", "branch": "b"}]),
        json!([{"repo": "a", "branch": "b", "commit": "c", "extra": "d"}]),
        json!([{"repo": "a", "branch": "b", "commit": 7}]),
        json!(["a"]),
    ] {
        let out = r.add("lead", "t1", json!({"versions": bad})).await;
        assert!(
            ["bad_arg", "missing_arg"].contains(&out["reason"].as_str().unwrap_or("")),
            "{bad}: {out}"
        );
        assert!(
            out["arg"].is_null() || out["arg"].as_str().unwrap().starts_with("versions"),
            "{out}"
        );
    }
    assert_eq!(task_rows(&r).await, 0, "nothing was appended");
    r.add("lead", "t1", json!({})).await;
    let out = r
        .call(
            "lead",
            json!({"type": "assign", "id": "t1", "holder": "worker", "versions": "x"}),
        )
        .await;
    assert_eq!(out["reason"], "bad_arg", "{out}");
    assert_eq!(task_rows(&r).await, 1, "only the add");
    // an empty list is allowed
    let ok = r.add("lead", "t2", json!({"versions": []})).await;
    assert_eq!(ok["versions"], json!([]), "{ok}");
}

#[tokio::test]
async fn fork_from_needs_agent_and_mark() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    for bad in [
        json!({"agent": "a"}),
        json!("a:m"),
        json!({"agent": "a", "mark": ""}),
        json!({"agent": "a", "mark": "m", "x": 1}),
    ] {
        let out = r.add("lead", "t1", json!({"fork_from": bad})).await;
        assert!(
            ["bad_arg", "missing_arg"].contains(&out["reason"].as_str().unwrap_or("")),
            "{bad}: {out}"
        );
        assert!(
            out["arg"].is_null() || out["arg"].as_str().unwrap().starts_with("fork_from"),
            "{out}"
        );
    }
    assert_eq!(task_rows(&r).await, 0);
    let ok = r.add("lead", "t1", json!({"fork_from": fork()})).await;
    assert_eq!(
        ok["fork_from"],
        fork(),
        "an opaque agent that is not in the kernel: {ok}"
    );
}

#[tokio::test]
async fn assign_sets_the_facts_and_keeps_them_in_history() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    let a = r
        .call(
            "lead",
            json!({"type": "assign", "id": "t1", "holder": "sublead", "versions": vers(1),
                   "source_version": "v1", "fork_from": fork()}),
        )
        .await;
    assert_eq!(a["versions"], vers(1), "{a}");
    let b = r
        .call(
            "lead",
            json!({"type": "assign", "id": "t1", "holder": "worker", "versions": vers(2),
                   "source_version": "v2"}),
        )
        .await;
    assert_eq!(b["versions"], vers(2), "{b}");
    assert_eq!(b["source_version"], "v2");
    assert_eq!(b["fork_from"], fork(), "absent arg leaves it");
    let h = b["history"].as_array().unwrap();
    assert_eq!(h[0]["versions"], vers(1));
    assert_eq!(h[0]["source_version"], "v1");
    assert_eq!(h[0]["fork_from"], fork());
    assert_eq!(h[1]["versions"], vers(2));
    assert_eq!(h[1]["source_version"], "v2");
    // an explicit [] clears the list
    let c = r
        .call(
            "lead",
            json!({"type": "assign", "id": "t1", "holder": "sublead", "versions": []}),
        )
        .await;
    assert_eq!(c["versions"], json!([]), "{c}");
    assert!(c["history"][2].get("versions").is_none(), "{c}");
}

#[tokio::test]
async fn history_item_omits_facts_when_none_were_given() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    r.call(
        "lead",
        json!({"type": "assign", "id": "t1", "holder": "sublead"}),
    )
    .await;
    let b = r
        .call(
            "lead",
            json!({"type": "assign", "id": "t1", "holder": "worker"}),
        )
        .await;
    for item in b["history"].as_array().unwrap() {
        let mut keys: Vec<&str> = item
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["at", "by", "from", "to"], "{item}");
    }
}

#[tokio::test]
async fn lead_updates_the_facts_through_status() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({"status": "running"})).await;
    let out = r
        .call(
            "lead",
            json!({"type": "status", "id": "t1", "versions": vers(3), "source_version": "v9",
                   "fork_from": fork()}),
        )
        .await;
    assert!(out.get("error").is_none(), "{out}");
    assert_eq!(out["status"], "running", "unchanged");
    assert_eq!(out["versions"], vers(3));
    assert_eq!(out["source_version"], "v9");
    assert_eq!(out["fork_from"], fork());
    let got = r.call("lead", json!({"type": "get", "id": "t1"})).await;
    assert_eq!(got["versions"], vers(3));
    let both = r
        .call(
            "lead",
            json!({"type": "status", "id": "t1", "status": "done", "versions": []}),
        )
        .await;
    assert_eq!(
        (both["status"].clone(), both["versions"].clone()),
        (json!("done"), json!([]))
    );
}

#[tokio::test]
async fn status_needs_status_or_a_fact() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    let out = r.call("lead", json!({"type": "status", "id": "t1"})).await;
    assert_eq!(out["reason"], "missing_arg", "{out}");
    assert_eq!(out["arg"], "status", "{out}");
    let bad = r
        .call(
            "lead",
            json!({"type": "status", "id": "t1", "status": "nope", "versions": vers(1)}),
        )
        .await;
    assert_eq!(bad["reason"], "bad_arg", "{bad}");
    assert_eq!(task_rows(&r).await, 1);
}

#[tokio::test]
async fn report_records_usage_and_keeps_the_last() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    let one = r
        .call(
            "lead",
            json!({"type": "report", "id": "t1", "state": "running",
                   "usage": {"input_tokens": 10, "cache_read_tokens": 20,
                             "cache_write_tokens": 30, "output_tokens": 40}}),
        )
        .await;
    assert_eq!(one["usage"], usage(10, 20, 30, 40), "{one}");
    assert_eq!(one["report"]["usage"], usage(10, 20, 30, 40));
    let two = r
        .call(
            "lead",
            json!({"type": "report", "id": "t1", "state": "done"}),
        )
        .await;
    assert_eq!(two["usage"], usage(10, 20, 30, 40), "kept: {two}");
    assert_eq!(two["report"]["usage"], Value::Null);
    let three = r
        .call(
            "lead",
            json!({"type": "report", "id": "t1", "usage": usage(1, 2, 3, 4)}),
        )
        .await;
    assert_eq!(three["usage"], usage(1, 2, 3, 4), "{three}");
}

#[tokio::test]
async fn report_usage_fills_missing_keys_with_zero() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    let out = r
        .call(
            "lead",
            json!({"type": "report", "id": "t1", "usage": {"input_tokens": 5}}),
        )
        .await;
    assert_eq!(out["usage"], usage(5, 0, 0, 0), "{out}");
    assert_eq!(out["report"]["usage"], usage(5, 0, 0, 0));
}

#[tokio::test]
async fn report_usage_rejects_unknown_keys_and_negatives_and_floats() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    for bad in [
        json!({"total_tokens": 5}),
        json!({"input_tokens": -1}),
        json!({"input_tokens": 1.5}),
        json!({"input_tokens": "five"}),
        json!(5),
        json!([1]),
    ] {
        let out = r
            .call("lead", json!({"type": "report", "id": "t1", "usage": bad}))
            .await;
        assert_eq!(out["reason"], "bad_arg", "{bad}: {out}");
        assert!(
            out["arg"].is_null() || out["arg"].as_str().unwrap().starts_with("usage"),
            "{out}"
        );
    }
    let got = r.call("lead", json!({"type": "get", "id": "t1"})).await;
    assert_eq!(got["usage"], Value::Null);
    assert_eq!(got["report"], Value::Null);
    assert_eq!(task_rows(&r).await, 1);
}

async fn report_usage(r: &Rig, id: &str, u: Value) {
    let out = r
        .call("lead", json!({"type": "report", "id": id, "usage": u}))
        .await;
    assert!(out.get("error").is_none(), "{out}");
}

#[tokio::test]
async fn list_sums_usage_over_the_given_task_ids() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    for id in ["a", "b", "c"] {
        r.add("lead", id, json!({})).await;
    }
    report_usage(&r, "a", usage(1, 2, 3, 4)).await;
    report_usage(&r, "b", usage(10, 20, 30, 40)).await;
    report_usage(&r, "c", usage(100, 200, 300, 400)).await;
    let out = r
        .call("lead", json!({"type": "list", "ids": ["a", "b"]}))
        .await;
    let ids: Vec<&str> = out["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["a", "b"], "{out}");
    assert_eq!(out["usage"], usage(11, 22, 33, 44), "{out}");
}

#[tokio::test]
async fn list_usage_counts_tasks_without_usage_as_zero() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "a", json!({})).await;
    r.add("lead", "b", json!({})).await;
    report_usage(&r, "a", usage(1, 2, 3, 4)).await;
    let out = r
        .call("lead", json!({"type": "list", "ids": ["a", "b"]}))
        .await;
    assert_eq!(out["usage"], usage(1, 2, 3, 4), "{out}");
    let none = r.call("lead", json!({"type": "list", "ids": ["b"]})).await;
    assert_eq!(none["usage"], usage(0, 0, 0, 0), "{none}");
}

#[tokio::test]
async fn list_ids_unknown_is_not_found() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "a", json!({})).await;
    let out = r
        .call("lead", json!({"type": "list", "ids": ["a", "ghost"]}))
        .await;
    assert_eq!(out["reason"], "not_found", "{out}");
    for bad in [json!("a"), json!([1]), json!([""])] {
        let out = r.call("lead", json!({"type": "list", "ids": bad})).await;
        assert_eq!(out["reason"], "bad_arg", "{bad}: {out}");
    }
}

#[tokio::test]
async fn list_usage_totals_all_returned_tasks_without_ids() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "a", json!({"holder": "worker"})).await;
    r.add("lead", "b", json!({"holder": "sublead"})).await;
    report_usage(&r, "a", usage(1, 1, 1, 1)).await;
    report_usage(&r, "b", usage(5, 5, 5, 5)).await;
    let all = r.call("lead", json!({"type": "list"})).await;
    assert_eq!(all["usage"], usage(6, 6, 6, 6), "{all}");
    let one = r
        .call("lead", json!({"type": "list", "holder": "worker"}))
        .await;
    assert_eq!(one["usage"], usage(1, 1, 1, 1), "{one}");
    let empty = r
        .call("lead", json!({"type": "list", "status": "done"}))
        .await;
    assert_eq!(empty["usage"], usage(0, 0, 0, 0), "{empty}");
}

#[tokio::test]
async fn facts_survive_a_registry_restart() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add(
        "lead",
        "t1",
        json!({"versions": vers(1), "fork_from": fork()}),
    )
    .await;
    report_usage(&r, "t1", usage(1, 2, 3, 4)).await;
    send(
        &r.kernel,
        "kernel_state",
        json!({"type": "delete_agent", "id": "tr"}),
    )
    .await;
    r.make_registry("tr").await;
    let got = r.call("lead", json!({"type": "get", "id": "t1"})).await;
    assert_eq!(got["versions"], vers(1), "{got}");
    assert_eq!(got["fork_from"], fork());
    assert_eq!(got["usage"], usage(1, 2, 3, 4));
}

// ── the refusal shape: `error` is a sentence, `reason` is the code ──────────

fn assert_shape(out: &Value, code: &str) {
    assert_eq!(out["reason"], code, "{out}");
    let sentence = out["error"].as_str().unwrap_or_else(|| panic!("{out}"));
    assert!(sentence.contains(' ') && sentence != code, "{out}");
}

#[tokio::test]
async fn disabled_refusal_reason_is_code_error_is_sentence() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    create(
        &r.kernel,
        json!({"handler_module": HANDLER_MODULE, "id": "bare"}),
    )
    .await;
    for verb in WRITE_VERBS {
        let out = send(&r.kernel, "bare", whole(verb)).await;
        assert_shape(&out, "disabled");
        assert!(
            out["error"]
                .as_str()
                .unwrap()
                .contains("task_registry is disabled"),
            "{out}"
        );
        assert!(out["hint"].is_string(), "{out}");
    }
}

#[tokio::test]
async fn not_in_subtree_refusal_reason_is_code() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    let up = r
        .call(
            "sublead",
            json!({"type": "report", "id": "t1", "from": "lead", "state": "done"}),
        )
        .await;
    assert_shape(&up, "not_in_subtree");
    assert!(
        up["error"].as_str().unwrap().contains("descendants"),
        "{up}"
    );
}

// ---- the registry's own html view (team#351) ----

#[tokio::test]
async fn reflect_carries_the_html_view_with_its_two_read_calls() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    for id in [r.reg.as_str(), "bare"] {
        if id == "bare" {
            create(
                &r.kernel,
                json!({"handler_module": HANDLER_MODULE, "id": "bare"}),
            )
            .await;
        }
        let refl = send(&r.kernel, id, json!({"type": "reflect"})).await;
        assert!(
            refl.get("view").is_none(),
            "the registry is drawn by its renderer: {refl}"
        );
        let bytes = team_agent_view::renderer(VIEW, VIEW_MODEL, &[]);
        assert!(
            bytes.contains("var ME = ctx.id;"),
            "the view knows its agent"
        );
        assert!(!bytes.contains("{{agent}}"), "the placeholder is filled");
    }
    // a disabled registry is drawn too: the view shows the refusal
    let bare = send(&r.kernel, "bare", json!({"type": "reflect"})).await;
    assert_eq!(bare["enabled"], false, "{bare}");
}

// ---- what the registry publishes (one model, many view-models) ----

/// A watcher of the registry: every payload its inbox got that is a `task_changed`.
fn changes(rx: &mut fantastic_kernel::inbox::InboxReceiver) -> Vec<Value> {
    let mut out = Vec::new();
    while let Some(item) = rx.try_recv() {
        if item.payload["type"] == CHANGED {
            out.push((*item.payload).clone());
        }
    }
    out
}

async fn watcher(r: &Rig, id: &str) -> fantastic_kernel::inbox::InboxReceiver {
    let w = AgentId::from(id);
    let rx = r.kernel.ensure_inbox(&w);
    assert!(
        fantastic_kernel::send::as_operator(r.kernel.watch(&AgentId::from(r.reg.as_str()), w))
            .await
            .is_none()
    );
    rx
}

#[tokio::test]
async fn every_write_publishes_task_changed_naming_the_task_and_the_change() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    let mut rx = watcher(&r, "_t_view").await;
    r.add("lead", "t1", json!({})).await;
    assert_eq!(
        changes(&mut rx),
        vec![json!({"type": CHANGED, "change": "add", "task": "t1"})]
    );
    r.call(
        "lead",
        json!({"type": "assign", "id": "t1", "holder": "worker"}),
    )
    .await;
    assert_eq!(
        changes(&mut rx),
        vec![json!({"type": CHANGED, "change": "assign", "task": "t1"})]
    );
    // a second assign (the holder replaced) is one more change
    r.call(
        "lead",
        json!({"type": "assign", "id": "t1", "holder": "sublead"}),
    )
    .await;
    assert_eq!(
        changes(&mut rx),
        vec![json!({"type": CHANGED, "change": "assign", "task": "t1"})]
    );
    r.call(
        "lead",
        json!({"type": "status", "id": "t1", "status": "running"}),
    )
    .await;
    assert_eq!(
        changes(&mut rx),
        vec![json!({"type": CHANGED, "change": "status", "task": "t1"})]
    );
    r.call(
        "lead",
        json!({"type": "report", "id": "t1", "result": "half"}),
    )
    .await;
    assert_eq!(
        changes(&mut rx),
        vec![json!({"type": CHANGED, "change": "report", "task": "t1"})]
    );
    // the reads publish nothing
    r.call("lead", json!({"type": "list"})).await;
    r.call("lead", json!({"type": "get", "id": "t1"})).await;
    assert_eq!(changes(&mut rx), Vec::<Value>::new());
}

#[tokio::test]
async fn a_refused_write_publishes_nothing() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t1", json!({})).await;
    let mut rx = watcher(&r, "_t_view").await;
    let again = r.add("lead", "t1", json!({})).await;
    assert_eq!(again["reason"], "exists", "{again}");
    let nobody = r
        .call(
            "lead",
            json!({"type": "status", "id": "nope", "status": "done"}),
        )
        .await;
    assert!(nobody.get("error").is_some(), "{nobody}");
    assert_eq!(changes(&mut rx), Vec::<Value>::new());
}

#[tokio::test]
async fn a_pull_that_creates_tasks_publishes_them_once_and_an_empty_one_nothing() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.make_tracker(
        "gh_pub",
        json!(["o/a"]),
        json!({"o/a": [{"number": 3, "title": "three"}, {"number": 4, "title": "four"}]}),
    )
    .await;
    let mut rx = watcher(&r, "_t_view").await;
    let out = r.call("lead", json!({"type": "pull"})).await;
    assert_eq!(out["created"], json!(["o/a#3", "o/a#4"]), "{out}");
    assert_eq!(
        changes(&mut rx),
        vec![json!({"type": CHANGED, "change": "pull", "tasks": ["o/a#3", "o/a#4"]})]
    );
    r.call("lead", json!({"type": "pull"})).await;
    assert_eq!(
        changes(&mut rx),
        Vec::<Value>::new(),
        "nothing new, nothing published"
    );
}

#[test]
fn every_colour_of_the_view_is_a_token() {
    // the page passes the skin: the renderer carries no token block, and the
    // registry's own stylesheet names only tokens, never a colour
    let page = team_agent_view::renderer(VIEW, VIEW_MODEL, &[]);
    assert!(!page.contains(":root"), "the page carries no token block");
    let own_end = VIEW.find("</style>").expect("the view has a stylesheet");
    let own = &VIEW[..own_end];
    for literal in ["rgb(", "rgba(", "hsl(", "#"] {
        assert!(
            !own.contains(literal),
            "a literal colour ({literal}) in the view's own rules: {own}"
        );
    }
    // the javascript's swatches are tokens too (the view-model holds them), and the shared helpers
    // are in the page
    let script = &VIEW[own_end..];
    assert!(!script.contains("rgb("), "a literal colour in the script");
    assert!(
        !VIEW_MODEL.contains("rgb(") && VIEW_MODEL.contains("var(--fc-color-status-ok)"),
        "the view-model's swatches are tokens"
    );
    assert!(page.contains("function resultClass") && !page.contains("{{helpers}}"));
}

// ── the tracker and `pull` ─────────────────────────────────────────

/// A tracker stand-in (what the github connector is to the registry): `reflect` answers
/// the `repos` its meta holds, `issues` the `issues` its meta holds for that repo (a repo
/// with none is an error), and it records every call it got as (tracker, caller, verb).
struct TrackerBundle;

fantastic_kernel::stand_in_verbs!(tracker_verbs {
    IssuesV "issues" { repo: String, label: Option<String>, state: Option<String> },
});

static TRACKER_CALLS: std::sync::Mutex<Vec<(String, String, String)>> =
    std::sync::Mutex::new(Vec::new());

#[async_trait]
impl Handler for TrackerBundle {
    stand_in!("tracker", tracker_verbs);
    async fn handle(
        &self,
        agent_id: &AgentId,
        call: Self::Call,
        kernel: &Arc<Kernel>,
    ) -> Result<Reply, BundleError> {
        let payload = call.payload();
        let verb = payload["type"].as_str().unwrap_or("").to_string();
        let by = current_origin()
            .map(|a| a.as_str().to_string())
            .unwrap_or_default();
        TRACKER_CALLS
            .lock()
            .unwrap()
            .push((agent_id.as_str().to_string(), by, verb.clone()));
        let meta = kernel
            .resolve_target(agent_id.as_str())
            .map(|a| a.record().meta)
            .unwrap_or_default();
        // a repo `o/slow` lists only after another agent's write went through
        if payload["repo"] == "o/slow" {
            let add = json!({"type": "add", "id": "meanwhile", "source": "src"});
            let k = Arc::clone(kernel);
            let write = fantastic_kernel::test_support::as_agent("lead", async move {
                send(&k, "tr", add).await
            });
            let wrote = tokio::time::timeout(std::time::Duration::from_secs(5), write).await;
            assert!(wrote.is_ok(), "a write waits for the tracker's answer");
        }
        Ok(Some(match verb.as_str() {
            "reflect" => {
                json!({"id": agent_id.as_str(), "repos": meta.get("repos").cloned().unwrap_or(json!([]))})
            }
            "issues" => {
                assert!(payload.get("label").is_none(), "pull sends no label");
                assert_eq!(payload["state"], "open", "pull asks for open issues");
                let repo = payload["repo"].as_str().unwrap_or("");
                match meta.get("issues").and_then(|i| i.get(repo)) {
                    Some(list) => json!({"repo": repo, "issues": list}),
                    None => json!({"error": format!("no such repo {repo}")}),
                }
            }
            other => json!({"ok": true, "verb": other}),
        }))
    }
}

impl Rig {
    /// A tracker `id` with `repos` and their `issues`, wired to the registry both ends,
    /// and the registry's record pointed at it. (The id is the test's own: the call log is
    /// one static for every test of this process.)
    async fn make_tracker(&self, id: &str, repos: Value, issues: Value) {
        create(
            &self.kernel,
            json!({"handler_module": "tracker.tools", "id": id, "repos": repos, "issues": issues}),
        )
        .await;
        fantastic_kernel::test_support::grant(
            &self.kernel,
            &self.reg,
            id,
            json!({"call": ["reflect", "issues"]}),
        );
        let r = send(
            &self.kernel,
            "kernel_state",
            json!({"type": "update_agent", "id": self.reg, "task_tracker_id": id}),
        )
        .await;
        assert!(r.get("error").is_none(), "{r}");
    }

    /// The (caller, verb) calls the tracker `id` got, in order.
    fn tracker_calls(id: &str) -> Vec<(String, String)> {
        TRACKER_CALLS
            .lock()
            .unwrap()
            .iter()
            .filter(|(t, _, _)| t == id)
            .map(|(_, by, verb)| (by.clone(), verb.clone()))
            .collect()
    }
}

#[tokio::test]
async fn pull_adds_each_ready_issue_as_a_waiting_task_and_skips_known_ones() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.make_tracker(
        "gh_two",
        json!(["o/a", "o/b"]),
        json!({"o/a": [{"number": 7, "title": "seven"}, {"number": 9, "title": "nine"}],
               "o/b": [{"number": 1, "title": "one"}]}),
    )
    .await;
    // the lead already recorded o/a#9 by hand
    r.add(
        "lead",
        "o/a#9",
        json!({"source": "gh:o/a#9", "holder": "sublead"}),
    )
    .await;
    let before = Rig::tracker_calls("gh_two").len();
    let out = r.call("lead", json!({"type": "pull"})).await;
    assert_eq!(out["created"], json!(["o/a#7", "o/b#1"]), "{out}");
    assert_eq!(
        out["skipped"],
        json!([["o/a#9", "already a task"]]),
        "{out}"
    );
    let seven = r.call("lead", json!({"type": "get", "id": "o/a#7"})).await;
    assert_eq!(seven["status"], "waiting", "{seven}");
    assert_eq!(seven["source"], "gh:o/a#7");
    assert_eq!(seven["update_to"], "gh:o/a#7");
    assert!(
        seven["holder"].is_null(),
        "nobody holds a pulled task: {seven}"
    );
    assert_eq!(seven["history"], json!([]));
    // the one the lead recorded keeps its holder
    let nine = r.call("lead", json!({"type": "get", "id": "o/a#9"})).await;
    assert_eq!(nine["holder"], "sublead", "{nine}");
    // the tracker was asked as the registry: its reflect, then one listing per repo
    let calls = Rig::tracker_calls("gh_two")[before..].to_vec();
    assert!(
        calls.iter().all(|(by, _)| by == "tr"),
        "every call is the registry's own: {calls:?}"
    );
    let verbs: Vec<&str> = calls.iter().map(|(_, v)| v.as_str()).collect();
    assert_eq!(
        verbs.iter().filter(|v| **v == "issues").count(),
        2,
        "one listing per repo: {calls:?}"
    );
    assert!(
        verbs.iter().position(|v| *v == "reflect") < verbs.iter().position(|v| *v == "issues"),
        "the repos are read before the listings: {calls:?}"
    );
    // a second pass adds nothing
    let again = r.call("lead", json!({"type": "pull"})).await;
    assert_eq!(again["created"], json!([]), "{again}");
    assert_eq!(again["skipped"].as_array().unwrap().len(), 3, "{again}");
    let all = r.call("lead", json!({"type": "list"})).await;
    assert_eq!(all["tasks"].as_array().unwrap().len(), 3, "{all}");
}

#[tokio::test]
async fn pull_skips_a_repo_whose_listing_fails_and_keeps_the_others() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.make_tracker(
        "gh_down",
        json!(["o/down", "o/up"]),
        json!({"o/up": [{"number": 2}]}),
    )
    .await;
    let out = r.call("lead", json!({"type": "pull"})).await;
    assert_eq!(out["created"], json!(["o/up#2"]), "{out}");
    let skipped = out["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 1, "{out}");
    assert_eq!(skipped[0][0], "o/down");
    assert!(
        skipped[0][1].as_str().unwrap().contains("no such repo"),
        "{out}"
    );
}

#[tokio::test]
async fn a_write_goes_through_while_a_pull_waits_for_the_tracker() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.make_tracker(
        "gh_slow",
        json!(["o/slow"]),
        json!({"o/slow": [{"number": 1}]}),
    )
    .await;
    let out = r.call("lead", json!({"type": "pull"})).await;
    assert_eq!(out["created"], json!(["o/slow#1"]), "{out}");
    let all = r.call("lead", json!({"type": "list"})).await;
    assert_eq!(all["tasks"].as_array().unwrap().len(), 2, "{all}");
}

#[tokio::test]
async fn pull_is_disabled_without_a_tracker_and_reflect_names_it() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    let refl = r.op(json!({"type": "reflect"})).await;
    assert_eq!(refl["enabled"], true, "{refl}");
    assert!(refl["tracker"].is_null(), "{refl}");
    let out = r.call("lead", json!({"type": "pull"})).await;
    assert_eq!(out["reason"], "disabled", "{out}");
    assert!(
        out["error"].as_str().unwrap().contains("task_tracker_id"),
        "{out}"
    );
    r.make_tracker("gh_empty", json!([]), json!({})).await;
    let refl = r.op(json!({"type": "reflect"})).await;
    assert_eq!(refl["tracker"], "gh_empty", "{refl}");
    let out = r.call("lead", json!({"type": "pull"})).await;
    assert_eq!(
        out,
        json!({"created": [], "skipped": []}),
        "no repo, nothing pulled"
    );
    // and no store, no pull either
    create(
        &r.kernel,
        json!({"handler_module": HANDLER_MODULE, "id": "bare", "task_tracker_id": "gh_empty"}),
    )
    .await;
    let out = send(&r.kernel, "bare", json!({"type": "pull"})).await;
    assert_eq!(out["reason"], "disabled", "{out}");
}

#[tokio::test]
async fn pull_is_refused_to_an_agent_without_the_grant() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.make_tracker("gh_gate", json!(["o/a"]), json!({"o/a": [{"number": 1}]}))
        .await;
    let out = r.call("worker", json!({"type": "pull"})).await;
    assert!(
        out.get("error").is_some(),
        "the worker holds no grant: {out}"
    );
    let all = r.call("lead", json!({"type": "list"})).await;
    assert_eq!(all["tasks"], json!([]), "{all}");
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

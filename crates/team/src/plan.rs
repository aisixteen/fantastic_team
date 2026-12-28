//! The plan: the created tree and the tasks it holds, read through public verbs (the root's
//! `reflect` of who runs on `project_lead` and of the project_lead's branch, the task
//! registry's `list`) and shaped for the
//! plan's section ([`read`], [`section`]), and the cadencer's digest rows of its scope (its
//! parent's subtree, [`tree_rows`], [`rows`], [`load`]). Pure functions over the replies; one read path, as steps (every
//! read is a call, fantastic#795). No created agent is called and nothing here writes.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::peers::{then, Fut, Peers, Then};

/// An agent's state from the statuses of the task_registry tasks it holds: `paused` when
/// any is paused; `active` when any is waiting, running or blocked, or when it holds no
/// task; `done` when all are done. A failed task with nothing live keeps it `active`.
fn state_of(statuses: &[&str]) -> &'static str {
    if statuses.contains(&"paused") {
        "paused"
    } else if !statuses.is_empty() && statuses.iter().all(|s| *s == "done") {
        "done"
    } else {
        "active"
    }
}

/// Who a registry task's `holder` names: an agent id, or `{subtree: id}` for a whole branch
/// (the agent itself or one of its `ancestors`).
pub fn holds(holder: &Value, id: &str, ancestors: &[String]) -> bool {
    match holder {
        Value::String(h) => h == id,
        other => other
            .get("subtree")
            .and_then(Value::as_str)
            .is_some_and(|r| r == id || ancestors.iter().any(|a| a == r)),
    }
}

/// Give `node` and everything below it a bundle (its `handler_module`) and a state; push each
/// descendant onto `flat`.
fn annotate(
    node: &Value,
    parent: Option<&str>,
    ancestors: &mut Vec<String>,
    tasks: &[Value],
    flat: &mut Vec<Value>,
) -> Value {
    let id = node["id"].as_str().unwrap_or("").to_string();
    let held: Vec<&str> = tasks
        .iter()
        .filter(|t| holds(&t["holder"], &id, ancestors))
        .filter_map(|t| t["status"].as_str())
        .collect();
    let bundle = node["handler_module"].as_str().unwrap_or("").to_string();
    let state = state_of(&held);
    let mut out = node.clone();
    out["bundle"] = json!(bundle);
    out["state"] = json!(state);
    if let Some(p) = parent {
        flat.push(json!({"id": id, "bundle": bundle, "state": state, "parent": p}));
    }
    ancestors.push(id.clone());
    let kids: Vec<Value> = node["children"]
        .as_array()
        .map(|c| {
            c.iter()
                .map(|k| annotate(k, Some(&id), ancestors, tasks, flat))
                .collect()
        })
        .unwrap_or_default();
    ancestors.pop();
    out["children"] = json!(kids);
    out
}

/// The first id a base `reflect {tree: "ids"}` reply lists: none for an error or an empty tree.
pub fn first_id(ids: &Value) -> Option<String> {
    ids["tree"]
        .as_array()
        .and_then(|l| l.first())
        .and_then(|e| e.as_str().or_else(|| e["id"].as_str()))
        .map(str::to_string)
}

/// The plan's section from the replies: `lead` (the first id the root's reflect lists on
/// `project_lead`), `tree` (the `reflect` node of the project_lead, each node with its bundle
/// and state), `agents` (the tree flat, the lead left out) and `tasks` (the task registry's
/// `list`, each as {id, source, holder, status}). An error reply leaves its part empty or null.
pub fn section(leads: &Value, tree: &Value, tasks: &Value) -> Value {
    let lead = first_id(leads);
    let rows: Vec<Value> = tasks
        .get("tasks")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut agents = Vec::new();
    let tree = if tree.get("id").is_some() {
        annotate(tree, None, &mut Vec::new(), &rows, &mut agents)
    } else {
        Value::Null
    };
    let tasks: Vec<Value> = rows
        .iter()
        .map(|t| {
            json!({"id": t["id"], "source": t["source"], "holder": t["holder"], "status": t["status"]})
        })
        .collect();
    json!({
        "lead": lead,
        "tree": tree,
        "agents": agents,
        "tasks": tasks,
    })
}

/// The node `id` in a `reflect` reply's `tree` (a list of branches under `show_subtrees`,
/// or one tree).
fn find_node(tree: &Value, id: &str) -> Option<Value> {
    if tree.get("id").and_then(Value::as_str) == Some(id) {
        return Some(tree.clone());
    }
    let list = tree.as_array().or_else(|| tree["children"].as_array())?;
    list.iter().find_map(|n| find_node(n, id))
}

/// The three reads, through public verbs only: the root's `reflect` of who runs on
/// `project_lead` (`tree: ids`), the root's `reflect` of the first one's branch (with the
/// wiring detail, so each node names its `handler_module`) and the `list` of the task registry
/// `task_registry` (the consumer's `task_registry_id`), one after the other. A peer that errors
/// leaves its part an error value (or `Null` for the tree), and no registry leaves the tasks
/// `Null`; nothing panics. `next` gets `(leads, tree, tasks)`.
fn reads(
    peers: Arc<dyn Peers>,
    task_registry: Option<String>,
    next: Then<(Value, Value, Value)>,
) -> Fut {
    Box::pin(async move {
        let p = Arc::clone(&peers);
        peers
            .ask(
                "kernel",
                json!({"type": "reflect", "tree": "ids", "handler_modules": ["project_lead"]}),
                then(move |leads: Value| async move {
                    let tasks_then = move |leads: Value, tree: Value, p3: Arc<dyn Peers>| -> Fut {
                        Box::pin(async move {
                            let Some(registry) = task_registry else {
                                return next((leads, tree, Value::Null)).await;
                            };
                            p3.ask(
                                &registry,
                                json!({"type": "list"}),
                                then(move |tasks: Value| async move {
                                    next((leads, tree, tasks)).await;
                                }),
                            )
                            .await;
                        })
                    };
                    match first_id(&leads) {
                        Some(pl) => {
                            let p2 = Arc::clone(&p);
                            p.ask(
                                "kernel",
                                json!({"type": "reflect", "show_subtrees": [pl], "tree": "all", "detail": "full"}),
                                then(move |r: Value| async move {
                                    let tree = find_node(&r["tree"], &pl).unwrap_or(Value::Null);
                                    tasks_then(leads, tree, p2).await;
                                }),
                            )
                            .await;
                        }
                        None => tasks_then(leads, Value::Null, p).await,
                    }
                }),
            )
            .await;
    })
}

/// The plan read through the public verbs only ([`reads`]), the tasks from the registry
/// `task_registry`, as [`section`] shapes it. A peer that errors leaves its part empty; nothing
/// panics. `next` gets it.
pub fn read(peers: Arc<dyn Peers>, task_registry: Option<String>, next: Then<Value>) -> Fut {
    reads(
        peers,
        task_registry,
        then(
            move |(leads, tree, tasks): (Value, Value, Value)| async move {
                next(section(&leads, &tree, &tasks)).await;
            },
        ),
    )
}

/// The oldest `at` of a task's history: when it was first held.
fn task_since(t: &Value) -> Option<f64> {
    t["history"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|h| h["at"].as_f64())
        .fold(None, |m: Option<f64>, a| Some(m.map_or(a, |m| m.min(a))))
}

/// Whether an agent of a bundle (its `handler_module`) has an AI: the reader's test, by the
/// bundle (the cadencer's: the bundle's base is the AI chat), never by an id.
pub type HasAi = Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// One row per agent of the created tree, in the shape `cadencer` reads (`id`, `parent`,
/// `has_ai`, `driver`, `state`, `task`, `own_task`, `time_on_task_s`, `bundle`): the tree's top node is the root
/// (`parent` null), every other
/// agent has its asker as parent; `has_ai` is `has_ai` of its bundle. From the registries'
/// replies and the clock in seconds.
/// An agent holding a running, waiting or blocked task (itself, or by `{subtree}` of an
/// ancestor) is `busy` with that task, one it holds itself first (`own_task`); one holding a paused task is `paused`; one whose tasks
/// are all done is `done`; the rest are `idle`. No tree, no rows.
pub fn rows(tree: &Value, tasks: &Value, now: u64, has_ai: &dyn Fn(&str) -> bool) -> Vec<Value> {
    let rows: &[Value] = tasks
        .get("tasks")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    let mut out = Vec::new();
    if tree.get("id").is_some() {
        rows_of(
            tree,
            None,
            &mut Vec::new(),
            rows,
            now as f64,
            has_ai,
            &mut out,
        );
    }
    out
}

fn rows_of(
    node: &Value,
    parent: Option<&str>,
    ancestors: &mut Vec<String>,
    tasks: &[Value],
    now: f64,
    has_ai: &dyn Fn(&str) -> bool,
    out: &mut Vec<Value>,
) {
    let id = node["id"].as_str().unwrap_or("").to_string();
    let bundle = node["handler_module"].as_str().unwrap_or("");
    let held: Vec<&Value> = tasks
        .iter()
        .filter(|t| holds(&t["holder"], &id, ancestors))
        .collect();
    let live: Vec<&Value> = held
        .iter()
        .copied()
        .filter(|t| {
            matches!(
                t["status"].as_str(),
                Some("running" | "waiting" | "blocked")
            )
        })
        .collect();
    let paused = held.iter().any(|t| t["status"] == "paused");
    // The task the agent is working on: one it holds itself (its id, or as a subtree's root)
    // before one of a subtree it is in; of either, a running one first.
    let (own, above): (Vec<&Value>, Vec<&Value>) =
        live.iter().partition(|t| holds(&t["holder"], &id, &[]));
    let first = |l: &[&Value]| {
        l.iter()
            .find(|t| t["status"] == "running")
            .or_else(|| l.first())
            .map(|t| (*t).clone())
    };
    let current = first(&own).or_else(|| first(&above));
    let current = current.as_ref();
    let statuses: Vec<&str> = held.iter().filter_map(|t| t["status"].as_str()).collect();
    let state = if !live.is_empty() {
        "busy"
    } else if paused {
        "paused"
    } else if !statuses.is_empty() && statuses.iter().all(|s| *s == "done") {
        "done"
    } else {
        "idle"
    };
    let secs = |from: Option<f64>| from.map_or(0, |a| (now - a).max(0.0) as u64);
    out.push(json!({
        "id": id,
        "parent": parent,
        "has_ai": has_ai(bundle),
        "driver": "",
        "state": state,
        "task": current.and_then(|t| t["id"].as_str()).unwrap_or(""),
        "own_task": !own.is_empty(),
        "time_on_task_s": secs(current.and_then(task_since)),
        "bundle": bundle,
    }));
    ancestors.push(id.clone());
    for k in node["children"].as_array().into_iter().flatten() {
        rows_of(k, Some(&id), ancestors, tasks, now, has_ai, out);
    }
    ancestors.pop();
}

/// The `load` object: the agents with an AI below the scope's root (workers and sub-leads;
/// a tool or a store is no worker) busy and idle, and the registry's tasks by
/// status, with `queued` the waiting ones, so the quiet heartbeat can fire.
pub fn load(rows: &[Value], tasks: &Value) -> Value {
    let workers: Vec<&Value> = rows
        .iter()
        .filter(|r| !r["parent"].is_null() && r["has_ai"] == true)
        .collect();
    let busy = workers.iter().filter(|r| r["state"] == "busy").count();
    let idle = workers.iter().filter(|r| r["state"] == "idle").count();
    let count = |st: &str| {
        tasks["tasks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["status"] == st)
            .count()
    };
    json!({
        "workers": {"busy": busy, "idle": idle},
        "tasks": {
            "held": count("running"),
            "blocked": count("blocked"),
            "done": count("done"),
            "queued": count("waiting"),
        },
    })
}

/// The scope of the agent `me` in a `reflect` reply's `tree`: the node `me` is a child of (its
/// parent, with that parent's whole subtree), `me` itself cut out. `None` when `me` is not in
/// the tree, or has no parent there.
pub fn scope_of(tree: &Value, me: &str) -> Option<Value> {
    let list = tree.as_array().or_else(|| tree["children"].as_array())?;
    let kids = tree["children"].as_array();
    if tree.get("id").is_some() && kids.is_some_and(|k| k.iter().any(|c| c["id"] == me)) {
        let mut scope = tree.clone();
        if let Some(k) = scope["children"].as_array_mut() {
            k.retain(|c| c["id"] != me);
        }
        return Some(scope);
    }
    list.iter().find_map(|n| scope_of(n, me))
}

/// The cadencer's scope for its digests (team #491): the rows ([`rows`]) and the load
/// ([`load`]) of its parent's subtree, the parent the root (`parent` null). Two public reads,
/// one after the other: the root's `reflect` of the whole tree with the wiring detail (each
/// node names its `handler_module`), where it finds itself (`me`), then the `list` of the task
/// registry `task_registry` (none, no tasks). `has_ai` says which bundles have an AI. A peer
/// that errors, or a tree without `me`, gives no rows. `next` gets `(rows, load)`.
pub fn tree_rows(
    peers: Arc<dyn Peers>,
    me: String,
    task_registry: Option<String>,
    has_ai: HasAi,
    now: u64,
    next: Then<(Vec<Value>, Value)>,
) -> Fut {
    Box::pin(async move {
        let p = Arc::clone(&peers);
        peers
            .ask(
                "kernel",
                json!({"type": "reflect", "tree": "all", "detail": "full"}),
                then(move |r: Value| async move {
                    let scope = scope_of(&r["tree"], &me).unwrap_or(Value::Null);
                    let shape = move |tasks: Value| {
                        let rows = rows(&scope, &tasks, now, &*has_ai);
                        let load = load(&rows, &tasks);
                        (rows, load)
                    };
                    let Some(registry) = task_registry else {
                        return next(shape(Value::Null)).await;
                    };
                    p.ask(
                        &registry,
                        json!({"type": "list"}),
                        then(move |tasks: Value| async move { next(shape(tasks)).await }),
                    )
                    .await;
                }),
            )
            .await;
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A scripted kernel reflect (who runs on a bundle, a branch) and task registry; records
    /// every call.
    struct BundlesPeers {
        leads: Value,
        reflect: Value,
        tasks: Value,
        calls: Mutex<Vec<(String, Value)>>,
    }

    impl Peers for BundlesPeers {
        fn ask(&self, to: &str, p: Value, next: Then<Value>) -> Fut {
            self.calls.lock().unwrap().push((to.to_string(), p.clone()));
            next(match (to, p["type"].as_str().unwrap_or("")) {
                ("kernel", "reflect") if p.get("handler_modules").is_some() => self.leads.clone(),
                ("kernel", "reflect") => self.reflect.clone(),
                ("tasks", "list") => self.tasks.clone(),
                _ => json!({"error": "unexpected"}),
            })
        }
    }

    fn bundles_peers() -> BundlesPeers {
        BundlesPeers {
            leads: leads_pl(),
            reflect: json!({"tree": [{"id": "pl", "handler_module": "project_lead", "children": [
                {"id": "w1", "handler_module": "worker", "children": []},
                {"id": "w2", "handler_module": "worker", "children": []}]}]}),
            tasks: json!({"tasks": [
                {"id": "t1", "source": "issue 7", "holder": "w1", "status": "running", "history": []}
            ]}),
            calls: Mutex::new(Vec::new()),
        }
    }

    /// Every agent of these trees has an AI.
    fn every(_: &str) -> bool {
        true
    }

    /// The AI test of these trees, by bundle (the cadencer's reads its bundle's base): the
    /// project lead and the workers have an AI; a tool, a store or the cadencer has none.
    fn ai() -> HasAi {
        Arc::new(|b: &str| matches!(b, "project_lead" | "worker"))
    }

    /// The task registry the reads name (the consumer's `task_registry_id`).
    fn tasks() -> Option<String> {
        Some("tasks".into())
    }

    /// [`bundles_peers`] with the cadencer `cad` under `pl` in the reflect: `pl`'s subtree is
    /// its scope.
    fn scoped_peers() -> BundlesPeers {
        let mut p = bundles_peers();
        p.reflect = json!({"tree": [{"id": crate::tree::ROOT_ID, "children": [
            {"id": "pl", "handler_module": "project_lead", "children": [
                {"id": "w1", "handler_module": "worker", "children": []},
                {"id": "cad", "handler_module": "team_cadencer.tools", "children": []},
                {"id": "w2", "handler_module": "worker", "children": []}]}]}]});
        p
    }

    fn down_peers() -> BundlesPeers {
        let e = json!({"error": "down"});
        BundlesPeers {
            leads: e.clone(),
            reflect: e.clone(),
            tasks: e,
            calls: Mutex::new(Vec::new()),
        }
    }

    /// The root's reflect of who runs on `project_lead`.
    fn leads_pl() -> Value {
        json!({"id": "kernel_state", "tree": ["pl"]})
    }

    fn tree_pl() -> Value {
        json!({"id": "pl", "handler_module": "project_lead", "children": [
            {"id": "w1", "handler_module": "worker", "children": []},
            {"id": "w2", "handler_module": "worker", "children": []}
        ]})
    }

    fn state_of_agent(v: &Value, id: &str) -> Value {
        v["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == id)
            .unwrap_or_else(|| panic!("no agent {id}"))["state"]
            .clone()
    }

    #[test]
    fn section_lists_the_tree_below_the_project_lead_with_bundles() {
        let v = section(&leads_pl(), &tree_pl(), &json!({"tasks": []}));
        assert_eq!(v["lead"], "pl");
        assert_eq!(v["tree"]["id"], "pl");
        assert_eq!(v["tree"]["bundle"], "project_lead");
        assert_eq!(v["tree"]["children"][0]["bundle"], "worker");
        let agents = v["agents"].as_array().unwrap();
        assert_eq!(agents.len(), 2, "the lead is the root, not listed again");
        for id in ["w1", "w2"] {
            let a = agents.iter().find(|a| a["id"] == id).unwrap();
            assert_eq!(a["bundle"], "worker");
            assert_eq!(a["parent"], "pl");
        }
    }

    #[test]
    fn section_agent_state_comes_from_its_tasks() {
        let tree = json!({"id": "pl", "children": [
            {"id": "w1", "children": []}, {"id": "w2", "children": []},
            {"id": "w3", "children": []}, {"id": "w4", "children": []}]});
        let tasks = json!({"tasks": [
            {"id": "a", "source": "s", "holder": "w1", "status": "running"},
            {"id": "b", "source": "s", "holder": "w2", "status": "paused"},
            {"id": "c", "source": "s", "holder": "w3", "status": "done"}
        ]});
        let v = section(&leads_pl(), &tree, &tasks);
        assert_eq!(state_of_agent(&v, "w1"), "active");
        assert_eq!(state_of_agent(&v, "w2"), "paused");
        assert_eq!(state_of_agent(&v, "w3"), "done");
        assert_eq!(state_of_agent(&v, "w4"), "active");
    }

    #[test]
    fn section_subtree_holder_covers_descendants() {
        let tree = json!({"id": "pl", "children": [
            {"id": "sub", "children": [{"id": "kid", "children": []}]},
            {"id": "other", "children": []}]});
        let tasks = json!({"tasks": [
            {"id": "a", "source": "s", "holder": {"subtree": "sub"}, "status": "paused"}
        ]});
        let v = section(&json!({}), &tree, &tasks);
        assert_eq!(state_of_agent(&v, "sub"), "paused");
        assert_eq!(state_of_agent(&v, "kid"), "paused");
        assert_eq!(state_of_agent(&v, "other"), "active");
    }

    #[test]
    fn section_lists_tasks_with_source_holder_status() {
        let tasks = json!({"tasks": [
            {"id": "t1", "source": "issue 7", "holder": "w1", "status": "running", "history": [1]},
            {"id": "t2", "source": "chat", "holder": {"subtree": "sub"}, "status": "waiting", "history": []}
        ]});
        let v = section(&leads_pl(), &tree_pl(), &tasks);
        assert_eq!(
            v["tasks"],
            json!([
                {"id": "t1", "source": "issue 7", "holder": "w1", "status": "running"},
                {"id": "t2", "source": "chat", "holder": {"subtree": "sub"}, "status": "waiting"}
            ])
        );
    }

    #[test]
    fn section_lead_is_the_first_id_who_runs_lists() {
        let v = section(&json!({"tree": ["pl", "pl2"]}), &Value::Null, &json!({}));
        assert_eq!(v["lead"], "pl");
        for none in [json!({"tree": []}), json!({"error": "no"})] {
            assert!(
                section(&none, &Value::Null, &json!({}))["lead"].is_null(),
                "{none}"
            );
        }
    }

    #[tokio::test]
    async fn read_goes_through_the_public_verbs_only() {
        let peers = Arc::new(bundles_peers());
        let p: Arc<dyn Peers> = peers.clone();
        let v = crate::peers::run(|n| read(p, tasks(), n)).await;
        let calls: Vec<(String, String)> = peers
            .calls
            .lock()
            .unwrap()
            .iter()
            .map(|(to, p)| (to.clone(), p["type"].as_str().unwrap_or("").to_string()))
            .collect();
        let want = [
            ("kernel", "reflect"),
            ("kernel", "reflect"),
            ("tasks", "list"),
        ];
        assert_eq!(
            calls,
            want.iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect::<Vec<_>>()
        );
        let asked = peers.calls.lock().unwrap().clone();
        assert_eq!(
            asked[0].1,
            json!({"type": "reflect", "tree": "ids", "handler_modules": ["project_lead"]})
        );
        assert_eq!(asked[1].1["show_subtrees"], json!(["pl"]));
        assert_eq!(
            asked[1].1["detail"], "full",
            "each node names its handler_module"
        );
        assert_eq!(v["tree"]["id"], "pl");
        assert_eq!(v["tree"]["children"][0]["bundle"], "worker");
        assert_eq!(v["tasks"][0]["id"], "t1");
    }

    #[tokio::test]
    async fn read_survives_errors() {
        let v = crate::peers::run(|n| read(Arc::new(down_peers()), tasks(), n)).await;
        assert!(v["tree"].is_null());
        assert!(v["lead"].is_null());
        assert_eq!(v["agents"], json!([]));
        assert_eq!(v["tasks"], json!([]));
    }

    fn row_of<'a>(rows: &'a [Value], id: &str) -> &'a Value {
        rows.iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("no row {id}"))
    }

    fn history(at: f64) -> Value {
        json!([{"from": null, "to": "w1", "by": "pl", "at": at}])
    }

    #[test]
    fn rows_have_the_feed_shape() {
        let tree = json!({"id": "pl", "children": [
            {"id": "sub", "children": [{"id": "w1", "children": []}]},
            {"id": "w2", "children": []}]});
        let tasks = json!({"tasks": [
            {"id": "t1", "source": "s", "holder": "w1", "status": "running",
             "history": history(900.0), "report": {"from": "w1", "at": 940.0}},
            {"id": "t2", "source": "s", "holder": "w2", "status": "waiting", "history": history(990.0)}
        ]});
        let rows = rows(&tree, &tasks, 1000, &every);
        assert_eq!(rows.len(), 4);
        let pl = row_of(&rows, "pl");
        assert!(pl["parent"].is_null());
        assert_eq!(pl["has_ai"], true);
        assert_eq!(pl["driver"], "");
        assert_eq!(row_of(&rows, "sub")["parent"], "pl");
        let w1 = row_of(&rows, "w1");
        assert_eq!(w1["parent"], "sub");
        assert_eq!(w1["state"], "busy");
        assert_eq!(w1["task"], "t1");
        assert_eq!(w1["time_on_task_s"], 100, "now minus the oldest history at");
    }

    #[test]
    fn rows_subtree_holder_marks_descendants_busy() {
        let tree = json!({"id": "pl", "children": [
            {"id": "sub", "children": [{"id": "kid", "children": []}]},
            {"id": "other", "children": []}]});
        let tasks = json!({"tasks": [
            {"id": "a", "source": "s", "holder": {"subtree": "sub"}, "status": "running", "history": history(500.0)}
        ]});
        let rows = rows(&tree, &tasks, 600, &every);
        assert_eq!(row_of(&rows, "sub")["state"], "busy");
        assert_eq!(row_of(&rows, "kid")["state"], "busy");
        assert_eq!(row_of(&rows, "kid")["task"], "a");
        assert_eq!(row_of(&rows, "other")["state"], "idle");
        assert_eq!(row_of(&rows, "pl")["state"], "idle");
    }

    #[test]
    fn rows_an_agent_without_a_task_is_idle() {
        let tree = json!({"id": "pl", "children": [
            {"id": "w1", "children": []}, {"id": "w2", "children": []}]});
        let tasks = json!({"tasks": [
            {"id": "a", "source": "s", "holder": "w2", "status": "done", "history": history(1.0)}
        ]});
        let rows = rows(&tree, &tasks, 100_000, &every);
        let w1 = row_of(&rows, "w1");
        assert_eq!(
            (w1["state"].as_str(), w1["task"].as_str()),
            (Some("idle"), Some(""))
        );
        assert_eq!(row_of(&rows, "w2")["state"], "done");
        assert_eq!(row_of(&rows, "w2")["task"], "");
        let load = load(&rows, &tasks);
        assert_eq!(load["workers"]["idle"], 1);
    }

    /// Owner on team #491: the load counts the agents with an AI only (workers and sub-leads);
    /// a tool or a store in the scope is no worker, though it is a row.
    #[test]
    fn the_load_counts_no_tool_or_store_in_scope() {
        let tree = json!({"id": "pl", "handler_module": "project_lead", "children": [
            {"id": "w1", "handler_module": "worker", "children": []},
            {"id": "keys", "handler_module": "credential_store.tools", "children": []},
            {"id": "w2", "handler_module": "worker", "children": []},
            {"id": "shell", "handler_module": "exec_bridge.tools", "children": []}]});
        let tasks = json!({"tasks": []});
        let rows = rows(&tree, &tasks, 1000, &*ai());
        assert_eq!(rows.len(), 5);
        assert_eq!(row_of(&rows, "w1")["has_ai"], true);
        for tool in ["keys", "shell"] {
            assert_eq!(row_of(&rows, tool)["has_ai"], false, "{tool}");
        }
        let load = load(&rows, &tasks);
        assert_eq!(load["workers"]["idle"], 2, "{load}");
        assert_eq!(load["workers"]["busy"], 0);
    }

    #[test]
    fn load_counts_the_tasks_and_the_busy() {
        let tree = json!({"id": "pl", "children": [{"id": "w1", "children": []}]});
        let tasks = json!({"tasks": [
            {"id": "a", "source": "s", "holder": "w1", "status": "running", "history": history(0.0)},
            {"id": "b", "source": "s", "holder": null, "status": "waiting", "history": []},
            {"id": "c", "source": "s", "holder": null, "status": "waiting", "history": []}
        ]});
        let rows = rows(&tree, &tasks, 1000, &every);
        let load = load(&rows, &tasks);
        assert_eq!(load["tasks"]["queued"], 2);
        assert_eq!(load["tasks"]["held"], 1);
        assert_eq!(load["workers"]["busy"], 1);
    }

    #[tokio::test]
    async fn tree_rows_reads_the_public_verbs_only() {
        let peers = Arc::new(scoped_peers());
        let p: Arc<dyn Peers> = peers.clone();
        let (rows, load) =
            crate::peers::run(|n| tree_rows(p, "cad".into(), tasks(), ai(), 1000, n)).await;
        assert_eq!(rows.len(), 3);
        assert_eq!(load["workers"]["busy"], 1);
        let calls: Vec<String> = peers
            .calls
            .lock()
            .unwrap()
            .iter()
            .map(|(to, p)| format!("{to}:{}", p["type"].as_str().unwrap_or("")))
            .collect();
        assert_eq!(calls, ["kernel:reflect", "tasks:list"]);
    }

    /// E8: the tasks come from the registry the consumer names, and from none without one.
    #[tokio::test]
    async fn tree_rows_reads_the_named_task_registry_only() {
        let calls = |registry: Option<String>| async move {
            let peers = Arc::new(scoped_peers());
            let p: Arc<dyn Peers> = peers.clone();
            crate::peers::run(|n| tree_rows(p, "cad".into(), registry, ai(), 1000, n)).await;
            let c: Vec<String> = peers
                .calls
                .lock()
                .unwrap()
                .iter()
                .map(|(to, p)| format!("{to}:{}", p["type"].as_str().unwrap_or("")))
                .collect();
            c
        };
        assert_eq!(
            calls(Some("todo".into())).await,
            ["kernel:reflect", "todo:list"]
        );
        assert_eq!(calls(None).await, ["kernel:reflect"]);
    }

    /// Team #491: the scope is the parent of `me`, its whole subtree with `me` cut out; the
    /// parent is the rows' root. Not in the tree, no scope.
    #[test]
    fn the_scope_is_the_parent_of_me() {
        let tree = scoped_peers().reflect["tree"].clone();
        let scope = scope_of(&tree, "cad").expect("a scope");
        assert_eq!(scope["id"], "pl");
        let rows = rows(&scope, &json!({"tasks": []}), 0, &*ai());
        let ids: Vec<&str> = rows.iter().filter_map(|r| r["id"].as_str()).collect();
        assert_eq!(ids, ["pl", "w1", "w2"]);
        assert!(rows[0]["parent"].is_null());
        assert_eq!(scope_of(&tree, "w1").unwrap()["id"], "pl");
        assert_eq!(scope_of(&tree, "pl").unwrap()["id"], crate::tree::ROOT_ID);
        assert!(scope_of(&tree, "nobody").is_none());
    }

    #[tokio::test]
    async fn tree_rows_survives_peer_errors() {
        let (rows, load) = crate::peers::run(|n| {
            tree_rows(Arc::new(down_peers()), "cad".into(), tasks(), ai(), 1000, n)
        })
        .await;
        assert!(rows.is_empty());
        assert_eq!(load["tasks"]["queued"], 0);
    }

    /// A reply that lists who runs as nodes gives the first one's id as one of ids does.
    #[test]
    fn the_first_id_is_read_from_a_node_too() {
        assert_eq!(
            first_id(&json!({"tree": [{"id": "pl"}, {"id": "pl2"}]})),
            Some("pl".to_string())
        );
        assert_eq!(first_id(&json!({"tree": [{"name": "x"}]})), None);
    }

    /// A failed task is neither done nor under way: its holder stays the plan's to look at, and
    /// is free for another. A paused one is told unless the agent has something live beside it.
    #[test]
    fn an_agent_is_told_by_the_tasks_it_holds() {
        let task = |id: &str, holder: &str, status: &str| json!({"id": id, "source": "s", "holder": holder, "status": status, "history": []});
        let tree = json!({"id": "pl", "children": [
            {"id": "failed", "children": []}, {"id": "mixed", "children": []},
            {"id": "paused", "children": []}, {"id": "both", "children": []},
            {"id": "blocked", "children": []}]});
        let tasks = json!({"tasks": [
            task("a", "failed", "failed"),
            task("b", "mixed", "done"), task("c", "mixed", "failed"),
            task("d", "paused", "paused"),
            task("e", "both", "paused"), task("f", "both", "waiting"),
            task("g", "blocked", "blocked")]});
        let plan = section(&leads_pl(), &tree, &tasks);
        let rows = rows(&tree, &tasks, 1000, &every);
        for (id, in_plan, in_rows, at) in [
            ("failed", "active", "idle", ""),
            ("mixed", "active", "idle", ""),
            ("paused", "paused", "paused", ""),
            ("both", "paused", "busy", "f"),
            ("blocked", "active", "busy", "g"),
        ] {
            assert_eq!(state_of_agent(&plan, id), in_plan, "{id}");
            assert_eq!(row_of(&rows, id)["state"], in_rows, "{id}");
            assert_eq!(row_of(&rows, id)["task"], at, "{id}");
        }
        let load = load(&rows, &tasks);
        assert_eq!(load["workers"], json!({"busy": 2, "idle": 2}));
        assert_eq!(
            load["tasks"],
            json!({"held": 0, "blocked": 1, "done": 1, "queued": 1})
        );
    }

    /// Of the tasks an agent holds, the running one is what it works on, since the oldest step
    /// of its history; a history without a time, or one ahead of this clock, is no time at all.
    #[test]
    fn the_time_on_a_task_is_since_its_oldest_step() {
        let tree = json!({"id": "pl", "children": [
            {"id": "w1", "children": []}, {"id": "w2", "children": []}, {"id": "w3", "children": []}]});
        let tasks = json!({"tasks": [
            {"id": "next", "holder": "w1", "status": "waiting", "history": [{"at": 10.0}]},
            {"id": "now", "holder": "w1", "status": "running", "history": [{"at": 700.0}, {"at": 400.0}, {"at": 900.0}]},
            {"id": "bare", "holder": "w2", "status": "running", "history": [{"to": "w2"}]},
            {"id": "ahead", "holder": "w3", "status": "running", "history": [{"at": 5000.0}]}]});
        let rows = rows(&tree, &tasks, 1000, &every);
        for (id, task, secs) in [("w1", "now", 600), ("w2", "bare", 0), ("w3", "ahead", 0)] {
            assert_eq!(row_of(&rows, id)["task"], task);
            assert_eq!(row_of(&rows, id)["time_on_task_s"], secs, "{id}");
        }
    }

    /// The parts of the plan that are missing stay empty and the others are told: no registry
    /// named, and a lead whose branch the reflect does not hold.
    #[tokio::test]
    async fn a_plan_without_a_registry_or_a_branch_keeps_its_other_parts() {
        let mut nested = bundles_peers();
        nested.reflect = json!({"tree": [{"id": "top", "children": [tree_pl()]}]});
        let peers = Arc::new(nested);
        let p: Arc<dyn Peers> = peers.clone();
        let v = crate::peers::run(|n| read(p, None, n)).await;
        assert_eq!(v["tree"]["id"], "pl", "found below another: {v}");
        assert_eq!(v["agents"].as_array().map(Vec::len), Some(2), "{v}");
        assert_eq!(v["tasks"], json!([]), "{v}");
        assert!(
            peers
                .calls
                .lock()
                .unwrap()
                .iter()
                .all(|(to, _)| to == "kernel"),
            "no registry is asked"
        );

        let mut gone = bundles_peers();
        gone.reflect = json!({"tree": [{"id": "top", "children": []}]});
        let v = crate::peers::run(|n| read(Arc::new(gone), tasks(), n)).await;
        assert_eq!(v["lead"], "pl", "{v}");
        assert!(v["tree"].is_null(), "{v}");
        assert_eq!(v["agents"], json!([]), "{v}");
        assert_eq!(v["tasks"][0]["id"], "t1", "{v}");
    }

    /// An agent at the top has no scope, and one that is not in the tree gets no rows; the tasks
    /// are counted all the same.
    #[tokio::test]
    async fn an_agent_without_a_parent_in_the_tree_has_no_rows() {
        let tree = scoped_peers().reflect["tree"].clone();
        assert!(scope_of(&tree, crate::tree::ROOT_ID).is_none());
        let (rows, load) = crate::peers::run(|n| {
            tree_rows(
                Arc::new(scoped_peers()),
                "gone".into(),
                tasks(),
                ai(),
                1000,
                n,
            )
        })
        .await;
        assert!(rows.is_empty(), "{rows:?}");
        assert_eq!(load["workers"], json!({"busy": 0, "idle": 0}));
        assert_eq!(load["tasks"]["held"], 1, "{load}");
    }
}

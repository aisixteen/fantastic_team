//! `task_registry` — the team's one tasks agent: which agent or subtree holds which
//! task, where it came from, and the intake from the tracker.
//!
//! A generic extension between agents and a task tracker. `source` and `update_to` are
//! opaque strings; the LLM reads them and pushes updates itself through the tracker's
//! own verbs. An instance whose record has no `task_store_id` refuses every verb
//! `disabled`.
//!
//! THE TRACKER. The record's `task_tracker_id` names the agent that is the tracker
//! (today the github connector): `pull` reads its issues (every open issue, on each
//! repo the tracker's `reflect` lists) and adds each one that
//! is not a task yet as a waiting task; the tracker's update and close verbs take the
//! write-back, called by the lead. Without a `task_tracker_id`, `pull` is refused
//! `disabled`; the other verbs do not need one.
//!
//! STORAGE IS ABSTRACT. The registry keeps its tables in the store agent named by its
//! record's `task_store_id`, through the store interface the agent memory uses
//! (`append {rows}`, `read {kinds, match, order, limit, after}`): the creator gives the
//! registry a `can` line on the store (`call: [append, read]`). Each write
//! appends one snapshot row `{kind:"task", task_id, content:<entry>}`; every read takes
//! the latest row per `task_id`. Nothing is held in memory (a restart rebuilds from the
//! store) and nothing falls back to RAM: a store that refuses or is unreachable is
//! `store_refused`. A file, a path or a database is the store's business, never this
//! bundle's.
//!
//! WRITERS are branch leads. The authority is the kernel call gate: only a lead holds
//! the write verbs in its `can` line on the registry. A worker only `send`s its
//! lead a message (agentic_resources' create opens that edge) and the lead writes here. The one rule inside the bundle
//! is that a `report`'s `from` is the caller or one of its descendants.
//!
//! RECORDED FACTS. An entry may also carry `versions` (`[{repo, branch, commit}]`),
//! `source_version` (an opaque string) and `fork_from` (`{agent, mark}`), set by
//! `add`/`assign`/`status` and kept in the assign history, and `usage`
//! (the last `report`'s token counts). All are opaque facts: nothing is checked
//! against a repo or an agent. An entry stored before these existed loads with the
//! defaults (`[]`, null, null, null).
//!
//! THE LEASE (team #450). A `running` task carries `lease_until` (epoch seconds): a task
//! that becomes `running`, and every `status` call on a task that stays `running`, sets it
//! to [`LEASE_S`] from now; any other state clears it (null). A `list` takes back every
//! `running` task whose lease ran out: it becomes `waiting` again (its holder and history
//! kept, the lease cleared) and the list answers it so, so the lead's check-in, which lists
//! the tasks, requeues the work of a worker that died. An entry stored before the lease
//! loads with `lease_until` null and is never taken back.
//!
//! Verbs: `reflect`, `add`, `assign`,
//! `status`, `report`, `list`, `get`, `pull`.
//!
//! HOW IT IS DRAWN. The bundle's renderer (`view.html` wrapped by `team_agent_view`,
//! compiled in, no record field): the tasks by state, the holders, the grouped table,
//! one task's facts, history and last report. The view calls `list` and `get` on its
//! own agent and nothing else (the page leg's line, #1125); a page mounts it the way it mounts
//! the base sidebar and chat views.
//!
//! WHAT IT PUBLISHES. Every write that changed a task emits [`CHANGED`] on the
//! registry's own id (the kernel's `emit`, so every watcher of the agent gets it):
//! `{type: "task_changed", change: <verb>, task: <id>}` after `add`, `assign`,
//! `status` and `report`, and `{type: "task_changed", change: "pull",
//! tasks: [<id>...]}` after a `pull` that created any. A refusal emits nothing. The
//! view watches its agent and re-reads `list` (and the selected task) on each one.

#![deny(missing_docs)]

pub mod record;
pub mod verbs;

use async_trait::async_trait;
use fantastic_bundle::quote_str;
use fantastic_kernel::bundle::{BundleError, Handler, Reply};
use fantastic_kernel::refusal::{self, missing};
use fantastic_kernel::{current_origin, AgentId, Item, Kernel};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use verbs::{ForkFrom, Holder, State, Usage, Version};

/// `handler_module` key under which this bundle registers.
pub const HANDLER_MODULE: &str = "task_registry.tools";

/// What the bundle is for: its one short man text; how to call it is rendered from its
/// declared verbs (`docs`, `reflect`).
pub const MAN: &str = "The team's tasks: who holds each one and where it came from, pulled from the tracker its record names; it keeps its tables in the store agent its record names.";

/// How many rows one store read asks for.
const PAGE: u64 = 500;

/// How long a `running` task's lease lasts from its last `status` call, in seconds.
pub const LEASE_S: u64 = 600;

/// The lease a task in state `status` holds from `now`: [`LEASE_S`] on while it runs, else none.
fn lease_of(status: &str, now: u64) -> Value {
    if status == State::Running.as_str() {
        json!(now + LEASE_S)
    } else {
        Value::Null
    }
}

/// Is `entry` a `running` task whose lease ran out by `now`?
fn lapsed(entry: &Value, now: u64) -> bool {
    entry["status"] == State::Running.as_str()
        && entry["lease_until"].as_u64().is_some_and(|t| t < now)
}

/// The registry's own view (`view.html`), a template on the team's shared view look
/// (`team_agent_view`): [`team_agent_view::renderer`] makes the module the page mounts.
const VIEW: &str = include_str!("view.html");

/// The event a write that changed a task emits on the registry's own id.
pub const CHANGED: &str = "task_changed";

/// What the registry publishes after a write `verb` answered `reply`: the tasks it
/// changed, or `None` for a refusal or a `pull` that created nothing.
fn changed_event(verb: &str, reply: &Value) -> Option<Value> {
    if reply.get("error").is_some() {
        return None;
    }
    if verb == "list" {
        return None;
    }
    if verb == "pull" {
        let created = reply.get("created").and_then(Value::as_array)?;
        if created.is_empty() {
            return None;
        }
        return Some(json!({"type": CHANGED, "change": verb, "tasks": created}));
    }
    let id = reply.get("id").and_then(Value::as_str)?;
    Some(json!({"type": CHANGED, "change": verb, "task": id}))
}

/// The task_registry bundle. It holds no tasks: only one lock per registry agent, so
/// the read-modify-append of two leads cannot race.
#[derive(Default)]
pub struct TaskRegistryBundle {
    locks: std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

// ── helpers ─────────────────────────────────────────────────────────

/// The three recorded facts of a write verb: (versions, source_version, fork_from).
type Facts = (Option<Value>, Option<String>, Option<Value>);

fn facts_of(
    versions: Option<Vec<Version>>,
    source_version: Option<String>,
    fork_from: Option<ForkFrom>,
) -> Facts {
    (
        versions.map(|v| json!(v)),
        source_version,
        fork_from.map(|f| json!(f)),
    )
}

/// A `usage`, stored with all four keys ([`fantastic_ai::USAGE_KEYS`]).
fn usage_value(u: &Usage) -> Value {
    json!({
        "input_tokens": u.input_tokens,
        "cache_read_tokens": u.cache_read_tokens,
        "cache_write_tokens": u.cache_write_tokens,
        "output_tokens": u.output_tokens,
    })
}

/// A holder must name an existing agent (for a subtree, its root). Returns the holder as stored.
fn holder_arg(kernel: &Kernel, verb: &str, h: &Holder) -> Result<Value, Value> {
    let id = match h {
        Holder::Agent(s) | Holder::Subtree { subtree: s } => s.as_str(),
    };
    if kernel.resolve_target(id).is_none() {
        return Err(refusal::refusal(
            refusal::NOT_FOUND,
            format!("{verb}: holder {} is not an agent", quote_str(id)),
        ));
    }
    Ok(json!(h))
}

fn not_found_task(verb: &str, id: &str) -> Value {
    refusal::refusal(
        refusal::NOT_FOUND,
        format!("{verb}: task {} not found", quote_str(id)),
    )
}

// ── the store ───────────────────────────────────────────────────────

/// The agent a record field names, or `None` when the field is absent or empty.
fn agent_field(meta: &Map<String, Value>, field: &str) -> Option<String> {
    meta.get(field)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// The store agent's id, or `None` when the registry is not configured.
fn store_id(meta: &Map<String, Value>) -> Option<String> {
    agent_field(meta, "task_store_id")
}

/// The tracker agent's id, or `None` when the registry has no tracker.
fn tracker_id(meta: &Map<String, Value>) -> Option<String> {
    agent_field(meta, "task_tracker_id")
}

/// A boxed step future: what a continuation runs.
type Fut = std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>;

/// What a step does with its answer: runs once, when the step ends (#795: every call is a
/// continuation; nothing awaits a settle).
type Then<T> = Box<dyn FnOnce(T) -> Fut + Send>;

/// A [`Then`] from an async closure.
fn then<T, F, R>(f: F) -> Then<T>
where
    F: FnOnce(T) -> R + Send + 'static,
    R: std::future::Future<Output = ()> + Send + 'static,
{
    Box::new(move |v| Box::pin(f(v)))
}

/// ONE gated call to any peer, as the registry: `next` gets the reply as the peer gave it
/// (a refusal is a value with `error`; a failed dispatch is one too, with the status as
/// its text).
async fn peer_call(kernel: &Arc<Kernel>, to: &str, payload: Value, next: Then<Value>) {
    kernel
        .call_then(
            Item::new(AgentId::from(to), payload),
            move |out| async move {
                if out.status.as_str() != "completed" && out.result.get("error").is_none() {
                    return next(json!({"error": out.status.as_str()})).await;
                }
                next(out.result).await;
            },
        )
        .await;
}

/// ONE gated call to the store, as the registry. A refusal or a failed dispatch is
/// `store_refused`, with the store's own error and reason.
async fn store_call(
    kernel: &Arc<Kernel>,
    store: &str,
    payload: Value,
    next: Then<Result<Value, Value>>,
) {
    let name = store.to_string();
    kernel
        .call_then(
            Item::new(AgentId::from(store), payload),
            move |out| async move {
                let res = out.result;
                let error = res
                    .get("error")
                    .filter(|e| !e.is_null() && *e != &json!(false) && *e != &json!(""));
                if error.is_some() || out.status.as_str() != "completed" {
                    let text = match error {
                        Some(Value::String(s)) => s.clone(),
                        Some(v) => v.to_string(),
                        None => out.status.as_str().to_string(),
                    };
                    let mut r = refusal::refusal(
                        refusal::STORE_REFUSED,
                        format!("store {} refused: {text}", quote_str(&name)),
                    );
                    refusal::with(&mut r, "store_error", json!(text));
                    refusal::with(
                        &mut r,
                        "store_reason",
                        res.get("reason").cloned().unwrap_or(Value::Null),
                    );
                    return next(Err(r)).await;
                }
                next(Ok(res)).await;
            },
        )
        .await;
}

/// The tasks a load hands on: every task, latest snapshot per `task_id`.
type Tasks = BTreeMap<String, Value>;

/// Every task (or only `only`), latest snapshot per `task_id`, read page by page.
fn load(
    kernel: Arc<Kernel>,
    store: String,
    only: Option<String>,
    next: Then<Result<Tasks, Value>>,
) -> Fut {
    load_from(kernel, store, only, Value::Null, Tasks::new(), next)
}

fn load_from(
    kernel: Arc<Kernel>,
    store: String,
    only: Option<String>,
    after: Value,
    mut tasks: Tasks,
    next: Then<Result<Tasks, Value>>,
) -> Fut {
    Box::pin(async move {
        let mut q = json!({"type": "read", "kinds": ["task"], "order": "asc", "limit": PAGE});
        if let Some(t) = &only {
            q["match"] = json!({"task_id": t});
        }
        if !after.is_null() {
            q["after"] = after;
        }
        let k = Arc::clone(&kernel);
        let st = store.clone();
        store_call(
            &kernel,
            &store,
            q,
            then(move |r: Result<Value, Value>| async move {
                let res = match r {
                    Ok(res) => res,
                    Err(e) => return next(Err(e)).await,
                };
                for row in res
                    .get("rows")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    if let (Some(id), Some(content)) = (
                        row.get("task_id").and_then(Value::as_str),
                        row.get("content").filter(|c| c.is_object()),
                    ) {
                        tasks.insert(id.to_string(), content.clone());
                    }
                }
                match res.get("next") {
                    Some(n) if !n.is_null() => load_from(k, st, only, n.clone(), tasks, next).await,
                    _ => next(Ok(tasks)).await,
                }
            }),
        )
        .await;
    })
}

/// The one task `id`, or the verb's `not_found` refusal.
fn load_one(
    kernel: Arc<Kernel>,
    store: String,
    verb: &'static str,
    id: String,
    next: Then<Result<Value, Value>>,
) -> Fut {
    let only = Some(id.clone());
    load(
        kernel,
        store,
        only,
        then(move |r: Result<Tasks, Value>| async move {
            next(r.and_then(|mut t| t.remove(&id).ok_or_else(|| not_found_task(verb, &id)))).await;
        }),
    )
}

/// Append the new snapshot of a task; `next` gets the entry back.
fn save(kernel: Arc<Kernel>, store: String, entry: Value, next: Then<Result<Value, Value>>) -> Fut {
    Box::pin(async move {
        let row = json!({"kind": "task", "task_id": entry["id"], "content": entry});
        store_call(
            &kernel,
            &store,
            json!({"type": "append", "rows": [row]}),
            then(move |r: Result<Value, Value>| async move {
                next(r.map(|_| entry)).await;
            }),
        )
        .await;
    })
}

/// One history step; it carries the entry's recorded facts only when it has any.
fn history_item(from: &Value, to: &Value, by: &Option<AgentId>, entry: &Value) -> Value {
    let mut item = json!({"from": from, "to": to, "by": by.as_ref().map(AgentId::as_str), "at": fantastic_ai::helpers::now_secs()});
    for k in ["versions", "source_version", "fork_from"] {
        let v = &entry[k];
        let empty = v.is_null() || v.as_array().is_some_and(Vec::is_empty);
        if !empty {
            item[k] = v.clone();
        }
    }
    item
}

/// Set the given facts on `entry`.
fn set_facts(entry: &mut Value, facts: Facts) {
    let (versions, source_version, fork_from) = facts;
    if let Some(v) = versions {
        entry["versions"] = v;
    }
    if let Some(s) = source_version {
        entry["source_version"] = json!(s);
    }
    if let Some(f) = fork_from {
        entry["fork_from"] = f;
    }
}

// ── the bundle ──────────────────────────────────────────────────────

impl TaskRegistryBundle {
    fn lock_of(&self, reg: &AgentId) -> Arc<tokio::sync::Mutex<()>> {
        let mut m = self.locks.lock().expect("locks poisoned");
        Arc::clone(m.entry(reg.as_str().to_string()).or_default())
    }
}

#[async_trait]
impl Handler for TaskRegistryBundle {
    type Call = verbs::Call;

    fn name(&self) -> &str {
        "task_registry"
    }

    fn man(&self) -> &'static str {
        MAN
    }

    fn verbs(&self) -> &'static [fantastic_kernel::Verb] {
        verbs::VERBS
    }

    fn record(&self) -> &'static fantastic_kernel::RecordDecl {
        &record::RECORD
    }

    /// The agent drawn (`view.html` as a renderer, an ES module the page mounts).
    fn renderer(&self, _record: &serde_json::Map<String, Value>) -> Option<String> {
        Some(team_agent_view::renderer(VIEW, &[]))
    }

    async fn handle(
        &self,
        agent_id: &AgentId,
        call: Self::Call,
        kernel: &Arc<Kernel>,
    ) -> Result<Reply, BundleError> {
        let Some(me) = kernel.resolve_target(agent_id.as_str()) else {
            return Ok(None);
        };
        let meta = me.record().meta;
        let store = store_id(&meta);
        let tracker = tracker_id(&meta);
        if let verbs::Call::Reflect(_) = call {
            return Ok(Some(json!({
                "id": agent_id.as_str(),
                "sentence": MAN,
                "enabled": store.is_some(),
                "tracker": tracker,
            })));
        }
        let Some(store) = store else {
            return Ok(Some(refusal::refusal_hint(
                refusal::DISABLED,
                "task_registry is disabled: the record has no task_store_id".to_string(),
                "set task_store_id on the record",
            )));
        };
        // every verb below reads or writes the store: a call (#795). The verb defers its
        // settle and the flow's last step settles it.
        let d = match kernel.defer() {
            Ok(d) => d,
            Err(refused) => return Ok(Some(refused)),
        };
        let k = Arc::clone(kernel);
        let settle = move |reply: Value| async move {
            k.settle_deferred(
                d.pid(),
                fantastic_kernel::Outcome::of_reply(Some(d.pid()), reply),
            );
        };
        let k = Arc::clone(kernel);
        match call {
            verbs::Call::Reflect(_) => settle(Value::Null).await,
            verbs::Call::Get(a) => get(k, store, a.id, then(move |r| settle(flat(r)))).await,
            write => {
                // one write at a time per registry: the read-modify-append of two leads
                // cannot race (a `list` is one too: it takes back the lapsed leases). The
                // guard lives until the flow's last step.
                let held = self.lock_of(agent_id).lock_owned().await;
                let caller = current_origin();
                let verb = match &write {
                    verbs::Call::Add(_) => "add",
                    verbs::Call::Assign(_) => "assign",
                    verbs::Call::Status(_) => "status",
                    verbs::Call::Report(_) => "report",
                    verbs::Call::Pull(_) => "pull",
                    verbs::Call::List(_) => "list",
                    _ => "",
                };
                let me = agent_id.clone();
                let em = Arc::clone(&k);
                let done = then(move |r: Result<Value, Value>| async move {
                    let reply = flat(r);
                    if let Some(ev) = changed_event(verb, &reply) {
                        em.emit(&me, ev).await;
                    }
                    drop(held);
                    settle(reply).await;
                });
                match write {
                    verbs::Call::List(a) => list(k, store, agent_id.clone(), a, done).await,
                    verbs::Call::Add(a) => add(k, store, caller, a, done).await,
                    verbs::Call::Assign(a) => {
                        let f = facts_of(a.versions, a.source_version, a.fork_from);
                        assign(k, store, caller, a.id, a.holder, f, done).await;
                    }
                    verbs::Call::Status(a) => status(k, store, a, done).await,
                    verbs::Call::Report(a) => report(k, store, caller, a, done).await,
                    verbs::Call::Pull(_) => match tracker {
                        Some(t) => pull(k, store, t, done).await,
                        None => {
                            done(Ok(refusal::refusal_hint(
                                refusal::DISABLED,
                                "pull is disabled: the record has no task_tracker_id".to_string(),
                                "set task_tracker_id on the record",
                            )))
                            .await;
                        }
                    },
                    _ => done(Ok(Value::Null)).await,
                }
            }
        }
        Ok(None)
    }
}

// ── verbs ───────────────────────────────────────────────────────────

/// Run `f` and flatten `Result<Value, Value>`.
fn flat(r: Result<Value, Value>) -> Value {
    r.unwrap_or_else(|e| e)
}

fn add(
    kernel: Arc<Kernel>,
    store: String,
    caller: Option<AgentId>,
    a: verbs::Add,
    done: Then<Result<Value, Value>>,
) -> Fut {
    Box::pin(async move {
        let source = a.source.clone();
        let update_to = a.update_to.clone().unwrap_or_else(|| source.clone());
        let facts = facts_of(a.versions, a.source_version, a.fork_from);
        let holder = match &a.holder {
            None => Value::Null,
            Some(h) => match holder_arg(&kernel, "add", h) {
                Ok(v) => v,
                Err(e) => return done(Err(e)).await,
            },
        };
        let (id, parent, status) = (a.id, a.parent, a.status.as_str());
        let k = Arc::clone(&kernel);
        let st = store.clone();
        load(
            kernel,
            store,
            None,
            then(move |r: Result<Tasks, Value>| async move {
                let tasks = match r {
                    Ok(t) => t,
                    Err(e) => return done(Err(e)).await,
                };
                if tasks.contains_key(&id) {
                    return done(Err(refusal::refusal(
                        refusal::EXISTS,
                        format!("add: task {} already exists", quote_str(&id)),
                    )))
                    .await;
                }
                if let Some(p) = &parent {
                    if !tasks.contains_key(p) {
                        return done(Err(not_found_task("add", p))).await;
                    }
                }
                let mut entry = json!({
                    "id": id, "parent": parent, "source": source, "update_to": update_to,
                    "holder": holder, "history": [], "status": status, "report": null,
                    "versions": [], "source_version": null, "fork_from": null, "usage": null,
                    "lease_until": lease_of(status, fantastic_ai::helpers::now_secs() as u64),
                });
                set_facts(&mut entry, facts);
                if !holder.is_null() {
                    let item = history_item(&Value::Null, &holder, &caller, &entry);
                    entry["history"] = json!([item]);
                }
                save(k, st, entry, done).await;
            }),
        )
        .await;
    })
}

/// What one `pull` pass carries from step to step.
struct Pull {
    kernel: Arc<Kernel>,
    store: String,
    tracker: String,
    repos: std::collections::VecDeque<String>,
    issues: std::collections::VecDeque<String>,
    tasks: Tasks,
    created: Vec<String>,
    skipped: Vec<(String, String)>,
}

/// One pass over the tracker: the repos its `reflect` lists, each one's open issues
/// (no label filter), and a waiting task with no holder per issue that is not a
/// task yet (id `owner/name#N`, source and update_to `gh:owner/name#N`). A repo whose
/// listing fails is skipped with the tracker's error as the reason; an issue that is a
/// task already is skipped `already a task`.
fn pull(
    kernel: Arc<Kernel>,
    store: String,
    tracker: String,
    done: Then<Result<Value, Value>>,
) -> Fut {
    Box::pin(async move {
        let k = Arc::clone(&kernel);
        let tr = tracker.clone();
        peer_call(
            &kernel,
            &tracker,
            json!({"type": "reflect"}),
            then(move |refl: Value| async move {
                if let Some(e) = refl.get("error") {
                    return done(Err(refusal::refusal(
                        refusal::NOT_FOUND,
                        format!("pull: tracker {} did not reflect: {e}", quote_str(&tr)),
                    )))
                    .await;
                }
                let repos = refl
                    .get("repos")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|r| r.as_str().map(str::to_string))
                    .collect();
                let (k2, st) = (Arc::clone(&k), store.clone());
                load(
                    k,
                    store,
                    None,
                    then(move |r: Result<Tasks, Value>| async move {
                        let tasks = match r {
                            Ok(t) => t,
                            Err(e) => return done(Err(e)).await,
                        };
                        let p = Pull {
                            kernel: k2,
                            store: st,
                            tracker: tr,
                            repos,
                            issues: std::collections::VecDeque::new(),
                            tasks,
                            created: Vec::new(),
                            skipped: Vec::new(),
                        };
                        pull_step(p, done).await;
                    }),
                )
                .await;
            }),
        )
        .await;
    })
}

/// The next issue to save, else the next repo to list, else the pass's answer.
fn pull_step(mut p: Pull, done: Then<Result<Value, Value>>) -> Fut {
    Box::pin(async move {
        if let Some(id) = p.issues.pop_front() {
            if p.tasks.contains_key(&id) {
                p.skipped.push((id, "already a task".to_string()));
                return pull_step(p, done).await;
            }
            let source = format!("gh:{id}");
            let entry = json!({
                "id": id, "parent": null, "source": source, "update_to": source,
                "holder": null, "history": [], "status": State::Waiting.as_str(), "report": null,
                "versions": [], "source_version": null, "fork_from": null, "usage": null,
                "lease_until": null,
            });
            let (k, st) = (Arc::clone(&p.kernel), p.store.clone());
            return save(
                k,
                st,
                entry,
                then(move |r: Result<Value, Value>| async move {
                    match r {
                        Ok(entry) => {
                            p.tasks.insert(id.clone(), entry);
                            p.created.push(id);
                            pull_step(p, done).await;
                        }
                        Err(e) => done(Err(e)).await,
                    }
                }),
            )
            .await;
        }
        let Some(repo) = p.repos.pop_front() else {
            return done(Ok(json!({"created": p.created, "skipped": p.skipped}))).await;
        };
        let k = Arc::clone(&p.kernel);
        let tracker = p.tracker.clone();
        peer_call(
            &k,
            &tracker,
            json!({"type": "issues", "repo": repo, "state": "open"}),
            then(move |listed: Value| async move {
                match listed.get("issues").and_then(Value::as_array) {
                    None => p.skipped.push((repo.clone(), format!("issues: {listed}"))),
                    Some(issues) => p.issues.extend(
                        issues
                            .iter()
                            .filter_map(|i| i.get("number").and_then(Value::as_u64))
                            .map(|n| format!("{repo}#{n}")),
                    ),
                }
                pull_step(p, done).await;
            }),
        )
        .await;
    })
}

/// `assign`: sets or replaces the task's holder; every change goes to its history.
fn assign(
    kernel: Arc<Kernel>,
    store: String,
    caller: Option<AgentId>,
    id: String,
    holder: Holder,
    facts: Facts,
    done: Then<Result<Value, Value>>,
) -> Fut {
    Box::pin(async move {
        let to = match holder_arg(&kernel, "assign", &holder) {
            Ok(v) => v,
            Err(e) => return done(Err(e)).await,
        };
        let (k, st) = (Arc::clone(&kernel), store.clone());
        load_one(
            kernel,
            store,
            "assign",
            id,
            then(move |r: Result<Value, Value>| async move {
                let mut entry = match r {
                    Ok(e) => e,
                    Err(e) => return done(Err(e)).await,
                };
                // set or replace: the holder before (null when none) goes to the history
                let from = entry["holder"].clone();
                set_facts(&mut entry, facts);
                let item = history_item(&from, &to, &caller, &entry);
                entry["history"]
                    .as_array_mut()
                    .expect("history is a list")
                    .push(item);
                entry["holder"] = to;
                save(k, st, entry, done).await;
            }),
        )
        .await;
    })
}

fn status(
    kernel: Arc<Kernel>,
    store: String,
    a: verbs::Status,
    done: Then<Result<Value, Value>>,
) -> Fut {
    Box::pin(async move {
        let status = a.status.map(State::as_str);
        let facts = facts_of(a.versions, a.source_version, a.fork_from);
        // at least one of the state and the three facts
        if status.is_none() && facts.0.is_none() && facts.1.is_none() && facts.2.is_none() {
            return done(Err(missing("status", "status"))).await;
        }
        let (k, st) = (Arc::clone(&kernel), store.clone());
        load_one(
            kernel,
            store,
            "status",
            a.id,
            then(move |r: Result<Value, Value>| async move {
                let mut entry = match r {
                    Ok(e) => e,
                    Err(e) => return done(Err(e)).await,
                };
                if let Some(s) = status {
                    entry["status"] = json!(s);
                }
                // every status call renews a running task's lease (#450); any other state has none
                let now = fantastic_ai::helpers::now_secs() as u64;
                entry["lease_until"] = lease_of(entry["status"].as_str().unwrap_or(""), now);
                set_facts(&mut entry, facts);
                save(k, st, entry, done).await;
            }),
        )
        .await;
    })
}

/// Is `who` strictly below `anc` in the tree?
fn is_below(kernel: &Kernel, who: &AgentId, anc: &AgentId) -> bool {
    let mut at = kernel
        .resolve_target(who.as_str())
        .and_then(|a| a.parent_id.clone());
    while let Some(p) = at {
        if &p == anc {
            return true;
        }
        at = kernel
            .resolve_target(p.as_str())
            .and_then(|a| a.parent_id.clone());
    }
    false
}

fn report(
    kernel: Arc<Kernel>,
    store: String,
    caller: Option<AgentId>,
    a: verbs::Report,
    done: Then<Result<Value, Value>>,
) -> Fut {
    Box::pin(async move {
        let state = a.state.map(State::as_str);
        let result = a.result.unwrap_or(Value::Null);
        let usage = a.usage.as_ref().map(usage_value);
        let from = match a.from.as_deref() {
            Some(f) => Some(AgentId::from(f)),
            None => caller.clone(),
        };
        // the reporter is the caller or below it; the operator may report for anyone
        if let Some(who) = from.as_ref() {
            if kernel.resolve_target(who.as_str()).is_none() {
                return done(Err(refusal::refusal(
                    refusal::NOT_FOUND,
                    format!("report: {} is not an agent", quote_str(who.as_str())),
                )))
                .await;
            }
            if let Some(c) = caller.as_ref() {
                if who != c && !is_below(&kernel, who, c) {
                    return done(Err(refusal::refusal(
                        refusal::NOT_IN_SUBTREE,
                        format!(
                            "report: {} is not {c} or one of its descendants",
                            quote_str(who.as_str())
                        ),
                    )))
                    .await;
                }
            }
        }
        let (k, st) = (Arc::clone(&kernel), store.clone());
        load_one(
            kernel,
            store,
            "report",
            a.id,
            then(move |r: Result<Value, Value>| async move {
                let mut entry = match r {
                    Ok(e) => e,
                    Err(e) => return done(Err(e)).await,
                };
                entry["report"] = json!({
                    "from": from.as_ref().map(AgentId::as_str), "state": state,
                    "result": result, "at": fantastic_ai::helpers::now_secs(), "usage": usage,
                });
                if usage.is_some() {
                    entry["usage"] = entry["report"]["usage"].clone();
                }
                save(k, st, entry, done).await;
            }),
        )
        .await;
    })
}

fn list(
    kernel: Arc<Kernel>,
    store: String,
    me: AgentId,
    a: verbs::List,
    done: Then<Result<Value, Value>>,
) -> Fut {
    let (k, st) = (Arc::clone(&kernel), store.clone());
    load(
        kernel,
        store,
        None,
        then(move |r: Result<Tasks, Value>| async move {
            let tasks = match r {
                Ok(t) => t,
                Err(e) => return done(Err(e)).await,
            };
            let now = fantastic_ai::helpers::now_secs() as u64;
            let lapsed: Vec<String> = tasks
                .values()
                .filter(|t| lapsed(t, now))
                .filter_map(|t| t["id"].as_str().map(str::to_string))
                .collect();
            requeue(k, st, me, tasks, lapsed.into(), a, done).await;
        }),
    )
}

/// Take back each lapsed task in turn (`waiting`, lease cleared; one snapshot and one
/// [`CHANGED`] `{change: "requeue"}` each), then answer the list over the tasks as they
/// are now.
fn requeue(
    kernel: Arc<Kernel>,
    store: String,
    me: AgentId,
    mut tasks: Tasks,
    mut lapsed: std::collections::VecDeque<String>,
    a: verbs::List,
    done: Then<Result<Value, Value>>,
) -> Fut {
    Box::pin(async move {
        let Some(id) = lapsed.pop_front() else {
            return done(list_of(tasks, &a)).await;
        };
        let Some(mut entry) = tasks.get(&id).cloned() else {
            return requeue(kernel, store, me, tasks, lapsed, a, done).await;
        };
        entry["status"] = json!(State::Waiting.as_str());
        entry["lease_until"] = Value::Null;
        let (k, st) = (Arc::clone(&kernel), store.clone());
        save(
            kernel,
            store,
            entry,
            then(move |r: Result<Value, Value>| async move {
                match r {
                    Ok(entry) => {
                        k.emit(
                            &me,
                            json!({"type": CHANGED, "change": "requeue", "task": id}),
                        )
                        .await;
                        tasks.insert(id, entry);
                        requeue(k, st, me, tasks, lapsed, a, done).await;
                    }
                    Err(e) => done(Err(e)).await,
                }
            }),
        )
        .await;
    })
}

/// The `list` answer over the loaded tasks.
fn list_of(tasks: Tasks, a: &verbs::List) -> Result<Value, Value> {
    let parent = a.parent.as_deref();
    let status = a.status.map(State::as_str);
    let holder = a.holder.as_ref().map(|h| json!(h));
    let holder = holder.as_ref();
    let ids: Option<Vec<&str>> = a
        .ids
        .as_ref()
        .map(|v| v.iter().map(String::as_str).collect());
    if let Some(ids) = &ids {
        if let Some(unknown) = ids.iter().find(|i| !tasks.contains_key(**i)) {
            return Err(not_found_task("list", unknown));
        }
    }
    let out: Vec<Value> = tasks
        .into_values()
        .filter(|t| {
            ids.as_ref()
                .is_none_or(|ids| ids.iter().any(|i| t["id"] == json!(i)))
        })
        .filter(|t| parent.is_none_or(|p| t["parent"] == json!(p)))
        .filter(|t| status.is_none_or(|s| t["status"] == json!(s)))
        .filter(|t| holder.is_none_or(|h| &t["holder"] == h))
        .collect();
    let mut sum = Map::new();
    for k in fantastic_ai::USAGE_KEYS {
        let n: u64 = out
            .iter()
            .map(|t| t["usage"].get(k).and_then(Value::as_u64).unwrap_or(0))
            .sum();
        sum.insert(k.to_string(), json!(n));
    }
    Ok(json!({"tasks": out, "usage": sum}))
}

fn get(kernel: Arc<Kernel>, store: String, id: String, done: Then<Result<Value, Value>>) -> Fut {
    load(
        kernel,
        store,
        None,
        then(move |r: Result<Tasks, Value>| async move {
            done(r.and_then(|tasks| {
                let mut entry = tasks
                    .get(&id)
                    .cloned()
                    .ok_or_else(|| not_found_task("get", &id))?;
                let children: Vec<&str> = tasks
                    .values()
                    .filter(|t| t["parent"] == json!(id))
                    .filter_map(|t| t["id"].as_str())
                    .collect();
                entry["children"] = json!(children);
                Ok(entry)
            }))
            .await;
        }),
    )
}

/// The descriptions of this crate's verb and record schemas, by key (#760).
pub(crate) static SCHEMA_TEXTS: fantastic_kernel::texts::Texts =
    fantastic_kernel::texts::Texts::new(include_str!("res/schema.txt"));

#[cfg(test)]
mod tests;

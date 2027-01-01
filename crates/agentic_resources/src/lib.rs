//! `agentic_resources` — a generic registry of CARDS (meta bundles).
//!
//! A card is a META BUNDLE: a fantastic `bundles/<name>/bundle.yaml` with a
//! `base`, its directive (`record.post_system_prompt`) and its lines
//! (`record.can`, grant model v9), and no model. The registry creates an agent from one
//! (`create`). A bundle's card is base's `reflect {bundles: "all", bundle_names: [..]}`: each
//! named meta bundle's OWN card (`sentence`, and its `record`: `post_system_prompt`, `can`); a
//! field it inherits is read by reflecting its `base` the same way. No verb here. Who runs on them is base's `reflect {tree: "ids",
//! handler_modules: [..]}` (on the root, or any agent whose tree holds them): no verb here.
//!
//! The child runs on its ASKER's backend (its handler and provider fields), with the
//! `model` the asker names in `create` (its own when it names none): the asker says
//! which model, from its own job prompt.
//!
//! THE LEDGER: `reflect` counts, for each parent, the agents on each card under
//! it (the tree is the account: a delete takes one out, a restart rebuilds it). No limits
//! yet. The task tree is not kept here: that is `task_registry`.
//!
//! A created agent tells its parent with plain `send`: its `can` holds `$parent: {call:
//! [send]}`, so the message starts the parent's next pass. The child sits under its
//! asker, which controls it by position. THE REGISTRY MAKES IT, as itself: it holds the
//! team's one create line and every line it hands out (its record), so it alone decides which
//! lines a child gets, knowing the parent, the child and the bundle. The kernel judges the
//! create and its lines as the registry's.
//!
//! THE TEAM'S RESOURCES (team #491 U4): the rules name a resource by its KIND, a bundle written
//! `bundle:<handler_module>` (`bundle:exec_bridge.tools`, `bundle:file_bridge.tools`,
//! `bundle:task_registry.tools`) with the verbs a child of each bundle may have there, never by
//! an agent's id. At create the child copies its asker's
//! own lines on agents of that bundle, narrowed to those verbs: a second team's lead holding a
//! line on `team2_exec` makes workers whose line is on `team2_exec`. The registry hands out
//! only a line it holds, and an asker with no such line gives none.
//!
//! NO CLEANUP: nothing is retired or deleted when a child is done;
//! `delete_agent` is the only way out.
//!
//! `create` may branch `from` a fork point of an existing agent (`from:{agent, at}`):
//! the registry sends it `subagent {fork, at}`. The result is a CLONE with every setting of
//! the source chat (its bundle is the source's own), beside the source; its lines are the
//! rules' for that bundle (never the source's copy), and the rules must let the caller start
//! it. That call takes only `from`: the declaration is a `oneOf` of the two shapes, so
//! mixing them is refused by the engine. `create` sends nothing and has no task: the caller kick-starts the child
//! with a plain `send`.
//!
//! Verbs: `boot`, `reflect`, `create`.
//!
//! WHAT IT PUBLISHES. The fleet is the tree, so the registry follows the kernel's own
//! lifecycle stream (`added` / `removed`) from its `boot` on (the kernel sends it when it
//! creates or loads the registry), and emits
//! [`FLEET_CHANGED`] `{type, change: "added"|"removed", agent, bundle}` on its own id
//! whenever an agent on a card is made (a `create`, a clone, a
//! `create_agent`) or deleted. Its view watches the registry and re-reads on each one: the
//! kinds (its `reflect`), their cards (a web `reflect` naming `bundle_names`: base's reflect
//! flags on the registry's own reflect, read as itself) and who runs on each (a web `reflect`
//! naming `handler_modules`, which the registry sends on, as itself, to the root: base's
//! reflect, read through the registry's line on the root).

#![deny(missing_docs)]

pub mod cards;
pub mod makes;
pub mod record;
pub mod verbs;

use async_trait::async_trait;
use fantastic_bundle::quote_str;
use fantastic_kernel::bundle::{BundleError, Handler, Reply};
use fantastic_kernel::refusal;
use fantastic_kernel::{current_origin, AgentId, Item, Kernel, Outcome, SubscriberToken};
use makes::Makes;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

/// `handler_module` key under which this bundle registers.
pub const HANDLER_MODULE: &str = "agentic_resources.tools";

/// What the bundle is for: its one short man text; how to call it is rendered from its
/// declared verbs (`docs`, `reflect`).
pub const MAN: &str = include_str!("res/man.txt");

/// The registry's own view (`view.html`): [`team_agent_view::renderer`] makes the module the page mounts.
const VIEW: &str = include_str!("view.html");
/// The view's view-model (`view_vm.js`, base's MVVM): the renderer module carries it.
const VIEW_MODEL: &str = include_str!("view_vm.js");

/// The event the registry emits on its own id when its fleet changed.
pub const FLEET_CHANGED: &str = "fleet_changed";

/// One registry's fleet tap: its kernel, its id and the kernel's token for the tap.
type Tap = (std::sync::Weak<Kernel>, AgentId, SubscriberToken);

/// The agentic_resources bundle. It holds no state of its own: only which registry
/// agents already follow their kernel's lifecycle stream (one tap each, removed with
/// the registry).
#[derive(Default)]
pub struct AgenticResourcesBundle {
    taps: std::sync::Mutex<Vec<Tap>>,
}

impl AgenticResourcesBundle {
    /// Start the fleet tap of registry `me` on `kernel` once.
    fn follow_once(&self, me: &AgentId, kernel: &Arc<Kernel>) {
        let mut taps = self.taps.lock().expect("taps poisoned");
        taps.retain(|(k, _, _)| k.strong_count() > 0);
        let weak = Arc::downgrade(kernel);
        if taps.iter().any(|(k, id, _)| k.ptr_eq(&weak) && id == me) {
            return;
        }
        let token = follow_fleet(kernel, me.clone());
        taps.push((weak, me.clone(), token));
    }

    /// Stop the fleet tap of registry `me` on `kernel` (its delete or shutdown): the
    /// kernel drops the subscriber, and with it the tap's queue and task.
    fn unfollow(&self, me: &AgentId, kernel: &Arc<Kernel>) {
        let weak = Arc::downgrade(kernel);
        self.taps
            .lock()
            .expect("taps poisoned")
            .retain(|(k, id, token)| {
                let mine = k.ptr_eq(&weak) && id == me;
                if mine {
                    kernel.remove_state_subscriber(*token);
                }
                !mine && k.strong_count() > 0
            });
    }
}

/// What a lifecycle event of the kernel is to the fleet: `added` with its id, or
/// `removed` with its id; anything else is not a fleet change.
fn lifecycle_of(ev: &Value) -> Option<(&'static str, String)> {
    let id = ev.get("agent_id").and_then(Value::as_str)?.to_string();
    match ev.get("kind").and_then(Value::as_str)? {
        "added" => Some(("added", id)),
        "removed" => Some(("removed", id)),
        _ => None,
    }
}

/// The bundles of the fleet: every card, and every bundle the registry's rules hand lines
/// to (the tool bundles it makes: a program, a scheduler, a cadencer).
fn fleet_bundles(kernel: &Kernel, reg: &AgentId) -> Vec<String> {
    let mut names: Vec<String> = cards::of(kernel).into_iter().map(|c| c.name).collect();
    names.extend(
        rules_of(kernel, reg)
            .lines
            .into_keys()
            .filter(|b| !names.contains(b))
            .collect::<Vec<_>>(),
    );
    names
}

/// THE FLEET TAP: the kernel's lifecycle stream (fantastic's `publish_changes`), each add or
/// removal of an agent on a fleet bundle ([`fleet_bundles`]) emitted as [`FLEET_CHANGED`] on
/// the registry's own id. A removal names no bundle, so the tap remembers the bundle of every
/// fleet member it has seen.
fn follow_fleet(kernel: &Arc<Kernel>, me: AgentId) -> SubscriberToken {
    let names = fleet_bundles(kernel, &me);
    let mut known: BTreeMap<String, String> = kernel
        .agent_ids()
        .into_iter()
        .filter_map(|id| {
            let b = kernel.resolve_target(id.as_str())?.handler_module.clone()?;
            names.contains(&b).then(|| (id.as_str().to_string(), b))
        })
        .collect();
    let reg = me.clone();
    kernel.publish_changes(me, lifecycle_of, move |k, (change, id)| {
        let bundle = if change == "added" {
            let names = fleet_bundles(k, &reg);
            let b = k
                .resolve_target(id.as_str())
                .and_then(|a| a.handler_module.clone())
                .filter(|b| names.contains(b));
            if let Some(b) = &b {
                known.insert(id.clone(), b.clone());
            }
            b
        } else {
            known.remove(&id)
        };
        bundle.map(|bundle| json!({"type": FLEET_CHANGED, "change": change, "agent": id, "bundle": bundle}))
    })
}

/// One agent running on a card.
struct Created {
    id: AgentId,
    bundle: String,
}

/// Every agent whose bundle (`handler_module`) is one of the kernel's card (meta
/// bundles, by id.
fn created(kernel: &Kernel) -> Vec<Created> {
    let names: Vec<String> = cards::of(kernel).into_iter().map(|c| c.name).collect();
    let mut out: Vec<Created> = kernel
        .agent_ids()
        .into_iter()
        .filter_map(|id| {
            let bundle = kernel.resolve_target(id.as_str())?.handler_module.clone()?;
            names.contains(&bundle).then_some(Created { id, bundle })
        })
        .collect();
    out.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
    out
}

/// THE LEDGER: for each parent, how many agents on each card run under it
/// (`{parent: {bundle: n}}`); the tree is the account.
fn ledger(kernel: &Kernel) -> Value {
    let mut out: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    for s in created(kernel) {
        let parent = kernel
            .resolve_target(s.id.as_str())
            .and_then(|a| a.parent_id.clone())
            .map_or_else(String::new, |p| p.as_str().to_string());
        *out.entry(parent).or_default().entry(s.bundle).or_insert(0) += 1;
    }
    json!(out)
}

/// The folder bundles that failed to load, each `{name, error}` as base's catalog says it: its
/// own row's `error`, or the `folder_error` of the kernel's own bundle that stays live in its place.
fn failed_bundles(kernel: &Kernel) -> Vec<Value> {
    kernel
        .bundles
        .folder_rows()
        .iter()
        .filter_map(|r| {
            let error = r.get("error").or_else(|| r.get("folder_error"))?;
            Some(json!({"name": r["name"], "error": error}))
        })
        .collect()
}

// ── the bundle ──────────────────────────────────────────────────────

#[async_trait]
impl Handler for AgenticResourcesBundle {
    type Call = verbs::Call;

    fn name(&self) -> &str {
        "agentic_resources"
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
        Some(team_agent_view::renderer(VIEW, VIEW_MODEL, &[]))
    }

    async fn handle(
        &self,
        agent_id: &AgentId,
        call: Self::Call,
        kernel: &Arc<Kernel>,
    ) -> Result<Reply, BundleError> {
        // the view's read (#1125: its renderer calls `reflect` here): one naming `bundle_names`
        // is the registry's own reflect with base's flags ([`own_cards`])
        if let verbs::Call::Reflect(r) = &call {
            if r.bundle_names.is_some() {
                return Ok(own_cards(agent_id, kernel, r).await);
            }
        }
        if kernel.resolve_target(agent_id.as_str()).is_none() {
            return Ok(None);
        }
        let reply = match call {
            // the kernel creates or loads the registry: from here on it publishes its fleet's
            // changes
            verbs::Call::Boot(_) => {
                self.follow_once(agent_id, kernel);
                json!({"following": true})
            }
            verbs::Call::Reflect(_) => {
                // THE CARDS THE ASKER MAY START: an agent whose bundle the rules name (`rules.create`)
                // sees those; any other reader (the operator, the page) sees every card
                let rules = rules_of(kernel, agent_id);
                let asker = current_origin();
                let mine = asker
                    .as_ref()
                    .and_then(|a| kernel.resolve_target(a.as_str()))
                    .and_then(|a| a.handler_module.clone())
                    .and_then(|b| rules.create.get(&b).and_then(Value::as_array).cloned());
                let mut names: Vec<Value> = cards::of(kernel)
                    .into_iter()
                    .filter(|c| {
                        mine.as_ref()
                            .is_none_or(|l| l.iter().any(|b| b.as_str() == Some(c.name.as_str())))
                    })
                    .map(|c| {
                        let mut card = json!({"name": c.name, "purpose": c.purpose});
                        // the directive is for the page, which draws it: an agent that starts
                        // others would carry every directive in its context
                        if mine.is_none() {
                            card["directive"] = json!(c.directive);
                        }
                        card
                    })
                    .collect();
                // why a bundle is missing, or not the folder's own, is for the page too
                if mine.is_none() {
                    names.extend(failed_bundles(kernel));
                }
                let meta = kernel
                    .resolve_target(agent_id.as_str())
                    .map(|a| a.record().meta)
                    .unwrap_or_default();
                // its `rules`: who starts what, and the lines each child gets (a card holds none)
                let rules = meta.get("rules").cloned().unwrap_or(Value::Null);
                json!({
                    "id": agent_id.as_str(),
                    "sentence": MAN,
                    "enabled": true, "bundles": names, "rules": rules,
                    "ledger": ledger(kernel),
                })
            }
            verbs::Call::Create(a) => {
                // the create (or the fork) is a call the registry makes (#795): the verb defers
                // its settle and the call's settle settles it
                let d = match kernel.defer() {
                    Ok(d) => d,
                    Err(refused) => return Ok(Some(refused)),
                };
                let k = Arc::clone(kernel);
                let done = move |reply: Value| async move {
                    k.settle_deferred(d.pid(), Outcome::of_reply(Some(d.pid()), reply));
                };
                make(agent_id, a, kernel, done).await;
                return Ok(None);
            }
        };
        Ok(Some(reply))
    }

    /// The registry is deleted: its fleet tap goes with it.
    async fn on_delete(&self, agent_id: &AgentId, kernel: &Arc<Kernel>) -> Result<(), BundleError> {
        self.unfollow(agent_id, kernel);
        Ok(())
    }

    /// The kernel shuts down: the registry's fleet tap goes with it.
    async fn on_shutdown(
        &self,
        agent_id: &AgentId,
        kernel: &Arc<Kernel>,
    ) -> Result<(), BundleError> {
        self.unfollow(agent_id, kernel);
        Ok(())
    }
}

// ── verbs ───────────────────────────────────────────────────────────

/// `create`: a child of the asker, MADE BY THE REGISTRY as itself: the registry holds the one
/// create line of the team's bundles and every line it hands out, so the kernel judges the
/// create and its lines as the registry's (grant model v9: an agent hands out only what its
/// written lines hold). An asker without that line cannot make an agent another way. `done`
/// gets the reply.
async fn make<F, Fut>(reg: &AgentId, a: verbs::Create, kernel: &Arc<Kernel>, done: F)
where
    F: FnOnce(Value) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let cards = cards::of(kernel);
    let caller = current_origin();
    let fresh = match a {
        verbs::Create::Cloned(c) => {
            // a clone is of the source's own bundle
            let src = AgentId::from(c.from.agent.as_str());
            // the asker clones only an agent of its own tree: outside it, it is no agent
            let source = kernel
                .resolve_target(src.as_str())
                .filter(|_| in_tree(kernel, caller.as_ref(), src.as_str()));
            let Some(source) = source else {
                return done(refusal::refusal(
                    refusal::NOT_FOUND,
                    text("agent_not_found", &[("agent", &quote_str(&c.from.agent))]),
                ))
                .await;
            };
            let bundle = source.handler_module.clone().unwrap_or_default();
            if !cards.iter().any(|k| k.name == bundle) {
                return done(refusal::refusal(
                    refusal::NOT_FOUND,
                    text("bundle_not_found", &[("bundle", &quote_str(&bundle))]),
                ))
                .await;
            }
            // a clone is started by the rules as a fresh child is: may the asker start its
            // bundle, and the lines it gets are the bundle's (never the source's copied ones)
            let rules = rules_of(kernel, reg);
            if let Err(r) = may_start(kernel, reg, &rules, caller.as_ref(), &bundle) {
                return done(r).await;
            }
            let Some(lines) = rules.lines.get(&bundle).cloned() else {
                return done(not_ruled(&bundle, &text("no_lines", &[]))).await;
            };
            let asker = fantastic_kernel::Asker::current();
            let started = json!({"bundle": bundle, "from": {"agent": c.from.agent, "at": c.from.at}, "status": "running"});
            done(started.clone()).await;
            let mut ev = started;
            ev["type"] = json!(AGENT_STARTED);
            kernel.emit(reg, ev).await;
            let picked = asker_lines(kernel, reg, caller.as_ref(), &lines);
            // a clone sits beside its source: of the asker itself it is out of the asker's tree,
            // where no cap of the asker's reaches it, so the lines are cut to the asker's here
            let lines = match &caller {
                Some(me) if *me == source.id => still_held(kernel, &source, lines),
                _ => lines,
            };
            let (k, reg) = (Arc::clone(kernel), reg.clone());
            let end = move |result: Value| async move { finish(&k, &reg, asker, result).await };
            let src = (c.from.agent, c.from.at);
            return create_from(kernel, bundle, (lines, picked), src, caller, end).await;
        }
        verbs::Create::Fresh(f) => f,
    };
    let bundle = fresh.bundle.clone();
    // THE BUNDLE IS MANDATORY AND CHECKED: a card (a card) or a tool bundle the
    // kernel runs; the registry's own create line says which of them it may make
    let card = cards.iter().find(|c| c.name == bundle);
    if card.is_none() && kernel.bundles.get(&bundle).is_none() {
        return done(refusal::refusal(
            refusal::NOT_FOUND,
            text("bundle_not_found", &[("bundle", &quote_str(&bundle))]),
        ))
        .await;
    }
    let mut fields = fresh.fields.clone().unwrap_or_default();
    if let Some(k) = [
        "can",
        "type",
        "id",
        "parent_id",
        "handler_module",
        // a card's child is a chat made by its parent: it takes no agents with it
        "agents",
    ]
    .into_iter()
    .find(|k| fields.contains_key(*k) && (*k != "agents" || card.is_some()))
    {
        let want = match k {
            "can" => LINES_LATER.to_string(),
            _ => text("field_not_set", &[]),
        };
        return done(refusal::bad("create", &format!("fields.{k}"), &want)).await;
    }
    // THE RULES (the registry's record): may the asker start `bundle`, and its lines
    let rules = rules_of(kernel, reg);
    if let Err(r) = may_start(kernel, reg, &rules, caller.as_ref(), &bundle) {
        return done(r).await;
    }
    let Some(lines) = rules.lines.get(&bundle).cloned() else {
        return done(not_ruled(&bundle, &text("no_lines", &[]))).await;
    };
    let parent = match place(kernel, caller.as_ref(), reg, fresh.parent_id.as_deref()) {
        Ok(p) => p,
        Err(r) => return done(r).await,
    };
    let child = fresh
        .id
        .clone()
        .unwrap_or_else(|| fantastic_kernel::lifecycle::mint_id(&bundle));
    // a card is a chat: on the asker's provider (or the one named), with the
    // model named (or the asker's)
    if card.is_some() {
        match chat_of(kernel, &caller, &fresh) {
            Ok(tier) => {
                for (k, v) in tier {
                    fields.entry(k).or_insert(v);
                }
            }
            Err(r) => return done(r).await,
        }
    }
    // more agents in the same call, each judged as a create of its own
    let mut with: Vec<String> = Vec::new();
    if let Some(asked) = fields.remove("agents") {
        match made_with(kernel, reg, &rules, caller.as_ref(), &child, asked) {
            Ok(entries) => {
                let ids = entries.iter().filter_map(|e| e["id"].as_str());
                with = ids.map(str::to_string).collect();
                fields.insert("agents".to_string(), Value::Array(entries));
            }
            Err(r) => return done(r).await,
        }
    }
    let picked = asker_lines(kernel, reg, caller.as_ref(), &lines);
    let can = resolve_lines(kernel, lines, &fields, &child, picked);
    if let Some(n) = &fresh.name {
        fields.insert("display_name".to_string(), json!(n));
    }
    fields.insert("handler_module".to_string(), json!(bundle));
    // a line on the child's own id (`$self`) names an agent that does not exist yet: the
    // registry writes the whole `can` once the child is made
    let full = can.contains_key(child.as_str()).then(|| can.clone());
    let mut can = can;
    can.remove(child.as_str());
    fields.insert("can".to_string(), Value::Object(can));
    let provider = provider_of(&fields);
    let model = fields.get("model").cloned().unwrap_or(Value::Null);
    // a chat under a parent of its own kind is made BY the parent (base's `subagent`): it
    // runs as the parent runs (repeat check, request settings, and on the parent's model its
    // call form) unless the card or its bundle names them; any other child is a plain create
    let make = if is_chat_of_kind(kernel, &parent, &bundle) {
        if copies_a_form_of_another_model(kernel, &parent, &fields) {
            // null, unless its bundle names one: base picks the form by the child's model
            let form = fantastic_ai::dialect::CALL_FORM;
            let its = kernel.bundles.defaults(&bundle).remove(form);
            fields.insert(form.into(), its.unwrap_or(Value::Null));
        }
        Item::new(
            parent.clone(),
            json!({"type": "subagent", "id": child, "fields": fields}),
        )
    } else {
        fields.insert("type".to_string(), json!("create_agent"));
        fields.insert("parent_id".to_string(), json!(parent.as_str()));
        fields.insert("id".to_string(), json!(child));
        Item::new("kernel", Value::Object(fields))
    };
    // ACKED AT ONCE (as exec's `start`): the id it will make; the make's end reaches the
    // asker later as its own message, and every watcher as `agent_done` ([`finish`])
    let asker = fantastic_kernel::Asker::current();
    let started = json!({"id": child, "bundle": bundle, "status": "running"});
    done(started.clone()).await;
    let mut ev = started;
    ev["type"] = json!(AGENT_STARTED);
    kernel.emit(reg, ev).await;
    // THE REGISTRY MAKES IT, as itself: its create line and its lines are the ones judged; who
    // asked for it is kept while it is made (`makes`)
    let makes = Makes::of(kernel);
    with.push(child);
    for id in &with {
        makes.open(id, caller.clone());
    }
    let k = Arc::clone(kernel);
    let reg = reg.clone();
    kernel
        .call_then(make, move |out| async move {
            for id in &with {
                makes.close(id);
            }
            let made = out.result;
            // A REFUSED MAKE (#514): its refusal may carry the id of the agent that exists, and
            // that agent is not the registry's to write
            if made.get("error").is_some() {
                return finish(&k, &reg, asker, made).await;
            }
            let Some(id) = made.get("id").and_then(Value::as_str).map(String::from) else {
                return finish(&k, &reg, asker, made).await;
            };
            let answer = json!({"id": id, "bundle": bundle, "provider": provider, "model": model});
            let Some(full) = full else {
                return finish(&k, &reg, asker, answer).await;
            };
            let write = json!({"type": "update_agent", "id": id, "can": full});
            let k2 = Arc::clone(&k);
            k.call_then(Item::new("kernel", write), move |out| async move {
                // the child is made either way: a refused write comes back with its id
                let r = match out.result.get("error") {
                    Some(_) => {
                        let mut r = out.result;
                        r["id"] = json!(id);
                        r
                    }
                    None => answer,
                };
                finish(&k2, &reg, asker, r).await;
            })
            .await;
        })
        .await;
}

/// The event `create` publishes on the registry when it starts a make (its ack).
pub const AGENT_STARTED: &str = "agent_started";
/// The event `create` publishes on the registry when a make ends: `status` `done` or `error`.
pub const AGENT_DONE: &str = "agent_done";

/// The message text the asker reads at a make's end: the model reads it, so it lives in a
/// resource (#760).
const DONE_MESSAGE: &str = include_str!("res/done_message.txt");
/// What a create that names the child's `can` is told: the lines are the rules', and how a line
/// is added once the agent is there.
const LINES_LATER: &str = include_str!("res/lines_later.txt");

/// A MAKE ENDED: `result` (the child's `{id, bundle, …}`, or a refusal) is published on the
/// registry as `agent_done` (`status` `done` or `error`) for every watcher, and reaches the
/// asker as ONE message (`send`, with the asker's own standing, as exec's job end does). An
/// asker with no id (the operator) has no inbox: it watches `agent_done`.
async fn finish(
    k: &Arc<Kernel>,
    reg: &AgentId,
    asker: Option<fantastic_kernel::Asker>,
    result: Value,
) {
    let status = if result.get("error").is_some() {
        "error"
    } else {
        "done"
    };
    k.emit(
        reg,
        json!({"type": AGENT_DONE, "status": status, "result": result}),
    )
    .await;
    let Some((asker, to)) = asker.and_then(|a| a.id().cloned().map(|s| (a, s))) else {
        return;
    };
    let text = DONE_MESSAGE
        .replace("{status}", status)
        .replace("{result}", &result.to_string());
    let item = Item::new(
        to.clone(),
        json!({"type": "send", "text": text, "client_id": reg.as_str()}),
    );
    let who = reg.clone();
    k.call_for_then(&asker, item, move |out| async move {
        if out.status != fantastic_kernel::Status::Completed {
            eprintln!(
                "  [agentic_resources] {who}: the end of a create was not taken by {to}: {}",
                out.result
            );
        }
    })
    .await;
}

/// The chat fields a child takes from its asker: where its conversation lives, how it is kept,
/// and the setup backend a person may open in it (it has a provider, so no setup begins by
/// itself). Never a provider's (model kind, endpoint, key, prices): those are its provider's.
const CHAT_FIELDS: [&str; 5] = [
    "memory_store_id",
    "setup_aibackend_id",
    "context_window",
    "context_strategy",
    "caching",
];

/// The child's chat record: an AI chat (its bundle's base, `ai_chat.tools`) that
/// completes through `provider_id` on `model`. `provider` and `model` in the create name
/// them; absent, the asker's own (an AI asker is a chat with a `provider_id`); no
/// `model` anywhere, the provider's default. On the asker's model it writes its calls in the
/// asker's `call_form` and keeps its `context_window`; on another it takes neither. A caller that
/// is no chat (the operator, a tool) names the `provider`.
fn chat_of(
    kernel: &Kernel,
    caller: &Option<AgentId>,
    a: &verbs::Fresh,
) -> Result<Map<String, Value>, Value> {
    let mut out = Map::new();
    let asker = caller
        .as_ref()
        .and_then(|c| kernel.resolve_target(c.as_str()))
        .map(|a| a.record().meta);
    if let Some(meta) = &asker {
        for k in CHAT_FIELDS {
            if let Some(v) = meta.get(k) {
                out.insert(k.to_string(), v.clone());
            }
        }
    }
    let own = |k: &str| {
        asker
            .as_ref()
            .and_then(|m| m.get(k))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    let Some(provider) = a
        .provider
        .clone()
        .or_else(|| own(fantastic_ai::remote_provider::PROVIDER_FIELD))
    else {
        return Err(refusal::missing("create", &text("provider_missing", &[])));
    };
    out.insert(
        fantastic_ai::remote_provider::PROVIDER_FIELD.into(),
        json!(provider),
    );
    let model = a.model.clone().or_else(|| own("model"));
    // the model the child runs (a record field named in the call wins) against the asker's
    let named = a.fields.as_ref().and_then(|f| f.get("model")?.as_str());
    let asks = own(fantastic_ai::remote_provider::PROVIDER_FIELD);
    let same_model = runs(kernel, named.or(model.as_deref()), Some(&provider))
        == runs(kernel, own("model").as_deref(), asks.as_deref());
    // the form the asker's model writes its calls in goes with that model, and only with it
    if same_model {
        if let Some(form) = own(fantastic_ai::dialect::CALL_FORM) {
            out.insert(fantastic_ai::dialect::CALL_FORM.into(), json!(form));
        }
    }
    // the asker's window is its model's: on another model it is written null, the model's own, or
    // a chat made under the asker copies it
    if out.contains_key("context_window") && !same_model {
        out.insert("context_window".into(), Value::Null);
    }
    if let Some(m) = model {
        out.insert("model".into(), json!(m));
    }
    Ok(out)
}

/// The provider a child completes through, from its chat record.
fn provider_of(fields: &Map<String, Value>) -> Option<String> {
    fields
        .get(fantastic_ai::remote_provider::PROVIDER_FIELD)
        .and_then(Value::as_str)
        .map(String::from)
}

/// The registry's rules, read from its record on every create (a changed record rules the
/// next one). No `rules`: nothing is started.
fn rules_of(kernel: &Kernel, reg: &AgentId) -> RulesNow {
    let rules = kernel
        .resolve_target(reg.as_str())
        .and_then(|a| a.record().meta.get("rules").cloned())
        .unwrap_or(Value::Null);
    let map = |k: &str| {
        rules
            .get(k)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default()
    };
    RulesNow {
        create: map("create"),
        lines: map("lines")
            .into_iter()
            .filter_map(|(b, l)| {
                let mut l = l.as_object()?.clone();
                read_create_lines(kernel, &mut l);
                Some((b, l))
            })
            .collect(),
    }
}

/// The values the create lines of a bundle's rules hold (`create.what.{bundle}.{field}`) read by
/// that bundle's record, as the kernel reads them on the record of the child that gets the line.
/// The rules keep what was written, a text included, and [`still_held`] compares the two.
fn read_create_lines(kernel: &Kernel, lines: &mut Map<String, Value>) {
    let whats = lines
        .values_mut()
        .filter_map(|line| line.get_mut("create")?.get_mut("what")?.as_object_mut());
    for (name, fields) in whats.flat_map(Map::iter_mut) {
        let (Some(bundle), Value::Object(set)) = (kernel.bundles.get(name), &*fields) else {
            continue;
        };
        if let Some(read) = fantastic_kernel::verbs::read_record(
            set,
            &fantastic_kernel::declared::record::RECORD,
            bundle.record(),
        ) {
            *fields = Value::Object(read);
        }
    }
}

/// The rules as read for one create.
struct RulesNow {
    create: Map<String, Value>,
    lines: BTreeMap<String, Map<String, Value>>,
}

/// WHERE THE CHILD GOES: the asker (the registry for the operator), or `parent_id` when it is
/// the asker or in the asker's tree.
fn place(
    kernel: &Kernel,
    asker: Option<&AgentId>,
    reg: &AgentId,
    parent_id: Option<&str>,
) -> Result<AgentId, Value> {
    let me = asker.cloned().unwrap_or_else(|| reg.clone());
    let Some(want) = parent_id else { return Ok(me) };
    if in_tree(kernel, asker, want) {
        Ok(AgentId::from(want))
    } else {
        Err(refusal::bad(
            "create",
            "parent_id",
            &text("parent_in_tree", &[]),
        ))
    }
}

/// Is `id` the asker or in its tree (the operator's tree is all of it).
fn in_tree(kernel: &Kernel, asker: Option<&AgentId>, id: &str) -> bool {
    let Some(me) = asker else { return true };
    let mut at = Some(AgentId::from(id));
    while let Some(a) = at {
        if &a == me {
            return true;
        }
        at = kernel
            .resolve_target(a.as_str())
            .and_then(|r| r.parent_id.clone());
    }
    false
}

/// The refusal of a start the rules do not allow.
fn not_ruled(bundle: &str, why: &str) -> Value {
    refusal::refusal(refusal::NOT_ALLOWED, not_ruled_text(bundle, why))
}

/// THE AGENTS MADE WITH A TOOL AGENT (`fields.agents`, the kernel's own field; a program agent's
/// exec agent and file agent), judged entry by entry as a create of its own: the rules let the
/// asker start its bundle, a tool's, and give its lines. Its own `can` joins them, and names only
/// agents of this call (`child` and the other entries): a line on any other agent is the rules'.
/// The kernel makes all of them, or none. `Err` is the refusal.
fn made_with(
    kernel: &Kernel,
    reg: &AgentId,
    rules: &RulesNow,
    asker: Option<&AgentId>,
    child: &str,
    asked: Value,
) -> Result<Vec<Value>, Value> {
    let want = || refusal::bad("create", "fields.agents", &text("agents_want", &[]));
    // `fields` declares no field of its own: a JSON text of the list or of a `can` is read here
    let shape = json!({"properties": {"agents": {"type": "array", "items": {"type": "object",
        "properties": {"can": {"type": "object"}}}}}});
    let given = Map::from_iter([("agents".to_string(), asked)]);
    let read = fantastic_kernel::typing::read_map(&shape, &given);
    let Value::Array(entries) = &read["agents"] else {
        return Err(want());
    };
    let ids: Vec<&str> = entries.iter().filter_map(|e| e["id"].as_str()).collect();
    let cards = cards::of(kernel);
    let mut out = Vec::new();
    for entry in entries {
        let (Some(mut e), Some(id)) = (entry.as_object().cloned(), entry["id"].as_str()) else {
            return Err(want());
        };
        let bundle = entry["handler_module"].as_str().unwrap_or_default();
        if e.contains_key("agents") || cards.iter().any(|c| c.name == bundle) {
            return Err(want());
        }
        may_start(kernel, reg, rules, asker, bundle)?;
        let Some(lines) = rules.lines.get(bundle).cloned() else {
            return Err(not_ruled(bundle, &text("no_lines", &[])));
        };
        let picked = asker_lines(kernel, reg, asker, &lines);
        let mut can = resolve_lines(kernel, lines, &e, id, picked);
        let own = match e.remove("can") {
            None => Map::new(),
            Some(Value::Object(own)) => own,
            Some(_) => return Err(want()),
        };
        for (target, line) in own {
            if target != child && !ids.contains(&target.as_str()) {
                let why = text("agents_line", &[("target", &quote_str(&target))]);
                return Err(refusal::bad("create", "fields.agents", &why));
            }
            can.insert(target, line);
        }
        e.insert("can".to_string(), Value::Object(can));
        out.push(Value::Object(e));
    }
    Ok(out)
}

fn not_ruled_text(bundle: &str, why: &str) -> String {
    text("not_ruled", &[("bundle", &quote_str(bundle)), ("why", why)])
}

/// May `asker` start `bundle`: its bundle's `rules.create` names it. The operator (no asker)
/// starts any. A refusal's hint names the way that works ([`start_hint`]).
fn may_start(
    kernel: &Kernel,
    reg: &AgentId,
    rules: &RulesNow,
    asker: Option<&AgentId>,
    bundle: &str,
) -> Result<(), Value> {
    let Some(asker) = asker else { return Ok(()) };
    let me = kernel.resolve_target(asker.as_str());
    let mine = me
        .as_ref()
        .and_then(|a| a.handler_module.clone())
        .unwrap_or_default();
    let starts: Vec<&str> = rules
        .create
        .get(&mine)
        .and_then(Value::as_array)
        .map(|l| l.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if starts.contains(&bundle) {
        return Ok(());
    }
    let held: Vec<String> = me
        .and_then(|a| {
            a.record()
                .meta
                .get("can")
                .and_then(Value::as_object)
                .cloned()
        })
        .unwrap_or_default()
        .into_iter()
        .map(|(target, _)| target)
        .filter(|t| {
            kernel
                .resolve_target(t)
                .is_some_and(|a| a.handler_module.as_deref() == Some(bundle))
        })
        .collect();
    Err(refusal::refusal_hint(
        refusal::NOT_ALLOWED,
        not_ruled_text(bundle, &text("not_named", &[("mine", &mine)])),
        start_hint(reg, &mine, &starts, &held),
    ))
}

/// What a refused start is told to do instead: the bundles its asker (of bundle `mine`) starts,
/// the agents of the refused bundle it already calls (`held`), and else whom to ask.
fn start_hint(reg: &AgentId, mine: &str, starts: &[&str], held: &[String]) -> String {
    let ticked = |l: &[&str]| {
        l.iter()
            .map(|x| format!("`{x}`"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut out = if starts.is_empty() {
        text("hint_starts_none", &[])
    } else {
        text("hint_starts", &[("bundles", &ticked(starts))])
    };
    if held.is_empty() {
        let registry = ticked(&[reg.as_str()]);
        out += &text("hint_ask", &[("mine", mine), ("registry", &registry)]);
    } else {
        let held: Vec<&str> = held.iter().map(String::as_str).collect();
        out += &text("hint_held", &[("agents", &ticked(&held))]);
    }
    out
}

/// The prefix of a rules target naming a BUNDLE, not an agent: `bundle:<handler_module>`, the
/// prefix of base's `bundle:` selector. Any other target is an agent's id or a `$`/`@` form.
const BUNDLE_PICK: &str = "bundle:";

/// The bundle a rules target names (`bundle:exec_bridge.tools` → `exec_bridge.tools`): a
/// resource kind, whose lines the child copies from its asker ([`asker_lines`]).
fn kind_of(target: &str) -> Option<&str> {
    target.strip_prefix(BUNDLE_PICK)
}

/// THE ASKER'S LINES ON THE TEAM'S RESOURCES (team #491 U4): for each resource kind of the
/// child's rules (a `bundle:<handler_module>` target, with the verbs the child may have there),
/// each line the asker holds on an agent of that bundle, narrowed to those verbs. A verb the
/// registry's own written line on that agent (its record's `can`) does not hold is not handed
/// out: only the team's resources, never a stock agent of the same bundle that its create line
/// on the root merely reaches (the stock `files`). An asker holding no such line gives none. So
/// a second team's lead holding a line on `team2_exec` makes workers whose line is on
/// `team2_exec`.
fn asker_lines(
    kernel: &Kernel,
    reg: &AgentId,
    asker: Option<&AgentId>,
    lines: &Map<String, Value>,
) -> Vec<(String, Value)> {
    let can_of = |id: &str| {
        kernel.resolve_target(id).and_then(|a| {
            a.record()
                .meta
                .get("can")
                .and_then(Value::as_object)
                .cloned()
        })
    };
    let Some(held) = asker.and_then(|a| can_of(a.as_str())) else {
        return Vec::new();
    };
    let mine = can_of(reg.as_str()).unwrap_or_default();
    let mut out = Vec::new();
    for (kind, template) in lines.iter().filter_map(|(t, l)| Some((kind_of(t)?, l))) {
        let Some(allowed) = template.get("call").and_then(Value::as_array) else {
            continue;
        };
        let allowed = Verbs::of_call(allowed);
        for (target, line) in &held {
            let Some(agent) = kernel
                .resolve_target(target)
                .filter(|a| a.handler_module.as_deref() == Some(kind))
            else {
                continue;
            };
            let Some(theirs) = mine.get(agent.id.as_str()) else {
                continue;
            };
            // the template's verbs, of those the asker holds, of those the registry holds
            let verbs = allowed
                .clone()
                .meet(Verbs::of_line(line))
                .meet(Verbs::of_line(theirs))
                .into_list();
            if !verbs.is_empty() {
                out.push((target.clone(), json!({"call": verbs})));
            }
        }
    }
    out
}

/// The verbs a written line calls: every verb (an `update` line, or a `call` holding `*`), or
/// the ones its `call` names.
#[derive(Clone)]
enum Verbs {
    Every,
    These(Vec<Value>),
}

impl Verbs {
    /// A `call` list: `*` in it is every verb.
    fn of_call(call: &[Value]) -> Self {
        if call.contains(&json!("*")) {
            Verbs::Every
        } else {
            Verbs::These(call.to_vec())
        }
    }

    /// A written line: an `update` line calls every verb, a `call` line its own, any other none.
    fn of_line(line: &Value) -> Self {
        if line.get("update").is_some() {
            return Verbs::Every;
        }
        match line.get("call").and_then(Value::as_array) {
            Some(call) => Verbs::of_call(call),
            None => Verbs::These(Vec::new()),
        }
    }

    /// The verbs both hold, in this one's order (every verb meets any set as that set).
    fn meet(self, other: Verbs) -> Verbs {
        match (self, other) {
            (Verbs::Every, o) => o,
            (s, Verbs::Every) => s,
            (Verbs::These(a), Verbs::These(b)) => {
                Verbs::These(a.into_iter().filter(|v| b.contains(v)).collect())
            }
        }
    }

    /// As a `call` list: every verb is `*`.
    fn into_list(self) -> Vec<Value> {
        match self {
            Verbs::Every => vec![json!("*")],
            Verbs::These(v) => v,
        }
    }
}

/// The rules' lines for a clone of `asker`, each cut to what the asker's own written line on that
/// target holds now; a line it holds nothing of is left out. The resource kinds stay as they are:
/// [`asker_lines`] cuts those.
fn still_held(
    kernel: &Kernel,
    asker: &fantastic_kernel::Agent,
    lines: Map<String, Value>,
) -> Map<String, Value> {
    let meta = asker.record().meta;
    let part = |line: &Value, level: &str| {
        Verbs::of_call(line[level].as_array().map_or(&[], Vec::as_slice))
    };
    lines
        .into_iter()
        .filter_map(|(target, line)| {
            if kind_of(&target).is_some() {
                return Some((target, line));
            }
            let held = &meta.get("can")?[target_of(kernel, &target, &meta, asker.id.as_str())?];
            let mut cut = Map::new();
            let fields = part(&line, "update").meet(part(held, "update")).into_list();
            if fields.is_empty() {
                let verbs = Verbs::of_line(&line).meet(Verbs::of_line(held)).into_list();
                if !verbs.is_empty() {
                    cut.insert("call".into(), Value::Array(verbs));
                }
                if let Some(create) = line.get("create").filter(|c| held.get("create") == Some(c)) {
                    cut.insert("create".into(), create.clone());
                }
            } else {
                cut.insert("update".into(), Value::Array(fields));
            }
            (!cut.is_empty()).then_some((target, Value::Object(cut)))
        })
        .collect()
}

/// The agent a rules target names for `who` (its record `fields`): `$provider` and `$store` its
/// provider and memory store (none when it has none), `$self` itself, `@root` the kernel's root,
/// any other as written.
fn target_of(
    kernel: &Kernel,
    target: &str,
    fields: &Map<String, Value>,
    who: &str,
) -> Option<String> {
    let field = |k: &str| {
        fields
            .get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    match target {
        "$provider" => field(fantastic_ai::remote_provider::PROVIDER_FIELD),
        "$store" => field("memory_store_id"),
        // the child's own tree: what it makes below it (a lead's `update can` to admit a worker)
        "$self" => Some(who.to_string()),
        "@root" => Some(kernel.root()?.id.as_str().to_string()),
        _ => Some(target.to_string()),
    }
}

/// The child's `can`: its bundle's lines from the rules, `$provider` and `$store` made the
/// child's provider and memory store (a line naming one the child has none of is left out),
/// `$self` the child's own id, `@root` the kernel's root (as in a blueprint line), `$parent`
/// kept for the kernel; then `picked`, its asker's lines on the resource kinds
/// ([`asker_lines`]), whose verbs join a line the rules give on the same agent.
fn resolve_lines(
    kernel: &Kernel,
    lines: Map<String, Value>,
    fields: &Map<String, Value>,
    child: &str,
    picked: Vec<(String, Value)>,
) -> Map<String, Value> {
    let mut can: Map<String, Value> = lines
        .into_iter()
        .filter(|(target, _)| kind_of(target).is_none())
        .filter_map(|(target, line)| Some((target_of(kernel, &target, fields, child)?, line)))
        .collect();
    for (target, line) in picked {
        let Some(have) = can.get_mut(&target) else {
            can.insert(target, line);
            continue;
        };
        if have.get("update").is_some() {
            continue; // an update line already calls every verb
        }
        let verbs = line["call"].as_array().cloned().unwrap_or_default();
        match have.get_mut("call").and_then(Value::as_array_mut) {
            Some(calls) => {
                for v in verbs {
                    if !calls.contains(&v) {
                        calls.push(v);
                    }
                }
            }
            None => {
                have["call"] = Value::Array(verbs);
            }
        }
    }
    can
}

/// `create {from:{agent, at}}`: `subagent {fork, at}` of `src`, sent by the registry as itself, makes a CLONE
/// of it — same bundle, same record, BESIDE it, under the source's parent (its conversation copied up to `at`). Its `can` is then the registry's `lines` for the bundle (resolved for the clone, its
/// `$self` the clone's id, with the asker's lines on the resource kinds; cut to the asker's own lines when it clones itself), never the source's copy; whatever the fork or that write refuses
/// passes through (a refused write with the clone's id).
async fn create_from<F, Fut>(
    kernel: &Arc<Kernel>,
    bundle: String,
    (lines, picked): (Map<String, Value>, Vec<(String, Value)>),
    (src, at): (String, i64),
    asker: Option<AgentId>,
    done: F,
) where
    F: FnOnce(Value) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let k = Arc::clone(kernel);
    // BESIDE its source: made under the source's own parent
    let beside = kernel
        .resolve_target(src.as_str())
        .and_then(|a| a.parent_id.clone())
        .map_or_else(|| "kernel".to_string(), |p| p.as_str().to_string());
    // the clone's id is minted here, as a fresh child's is, so who asked for it is known while it
    // is made (`makes`)
    let id = fantastic_kernel::lifecycle::mint_id(&bundle);
    let item = Item::new(
        AgentId::from(src.as_str()),
        json!({"type": "subagent", "id": id, "fork": true, "at": at, "parent_id": beside}),
    );
    let makes = Makes::of(kernel);
    makes.open(&id, asker);
    kernel
        .call_then(item, move |out| async move {
            makes.close(&id);
            let out = out.result;
            if out.get("error").is_some() {
                return done(out).await;
            }
            let Some(child) = out.get("id").and_then(Value::as_str).map(str::to_string) else {
                return done(out).await;
            };
            let copied = out.get("copied").cloned().unwrap_or(Value::Null);
            let meta = k
                .resolve_target(&child)
                .map(|f| f.record().meta)
                .unwrap_or_default();
            let model = meta.get("model").cloned().unwrap_or(Value::Null);
            let can = resolve_lines(&k, lines, &meta, &child, picked);
            let answer = json!({
                "id": child, "bundle": bundle, "model": model,
                "from": {"agent": src, "at": at}, "copied": copied,
            });
            let write = json!({"type": "update_agent", "id": child, "can": can});
            k.call_then(Item::new("kernel", write), move |out| async move {
                match out.result.get("error") {
                    Some(_) => {
                        let mut r = out.result;
                        r["id"] = json!(child);
                        done(r).await
                    }
                    None => done(answer).await,
                }
            })
            .await;
        })
        .await;
}

/// The model a chat's record runs: the one it names, else its provider's.
fn runs(kernel: &Kernel, model: Option<&str>, provider: Option<&str>) -> Option<String> {
    model.map(String::from).or_else(|| {
        let p = kernel.resolve_target(provider?)?.record().meta;
        Some(p.get("model")?.as_str()?.to_string())
    })
}

/// Would the child take the `call_form` of a parent on another model (#519)? Base's `subagent`
/// copies the parent's whole record under `fields`, and the form belongs to the model.
fn copies_a_form_of_another_model(
    kernel: &Kernel,
    parent: &AgentId,
    fields: &Map<String, Value>,
) -> bool {
    const FORM: &str = fantastic_ai::dialect::CALL_FORM;
    let Some(p) = kernel.resolve_target(parent.as_str()) else {
        return false;
    };
    let theirs = p.record().meta;
    if !theirs.get(FORM).is_some_and(Value::is_string) || fields.contains_key(FORM) {
        return false;
    }
    let model_of = |over: &Map<String, Value>| {
        let field = |k: &str| over.get(k).or_else(|| theirs.get(k))?.as_str();
        runs(
            kernel,
            field("model"),
            field(fantastic_ai::remote_provider::PROVIDER_FIELD),
        )
    };
    model_of(fields) != model_of(&Map::new())
}

/// Is `parent` an agent of the same kind as `bundle` (the same compiled bundle at the end of
/// both bundle chains), so it can make `bundle` as its own subagent?
fn is_chat_of_kind(kernel: &Kernel, parent: &AgentId, bundle: &str) -> bool {
    let Some(mine) = kernel
        .resolve_target(parent.as_str())
        .and_then(|p| p.handler_module.clone())
    else {
        return false;
    };
    kernel.bundles.base_of(bundle) == kernel.bundles.base_of(&mine)
}

/// THE CARDS of the bundles a `reflect` names (`bundle_names`): base's reflect flags on the
/// registry's own reflect, read as the registry itself (its own tree: the whole catalog), so
/// each named meta bundle comes with its own card (`sentence`, `record`).
async fn own_cards(
    agent_id: &AgentId,
    kernel: &Arc<Kernel>,
    flags: &fantastic_kernel::declared::common::Reflect,
) -> Reply {
    let me = kernel.resolve_target(agent_id.as_str())?;
    let mut reply = json!({"id": agent_id.as_str(), "sentence": MAN});
    match fantastic_kernel::reflect::apply_reflect_flags(
        kernel,
        Some(agent_id),
        &me,
        flags,
        &mut reply,
    )
    .await
    {
        Ok(()) => Some(reply),
        Err(raised) => Some(raised),
    }
}

/// The descriptions of this crate's verb and record schemas, by key (#760).
pub(crate) static SCHEMA_TEXTS: fantastic_kernel::texts::Texts =
    fantastic_kernel::texts::Texts::new(include_str!("res/schema.txt"));
/// The refusals of this crate and their hints, by key (#760): the model reads them.
static REFUSAL_TEXTS: fantastic_kernel::texts::Texts =
    fantastic_kernel::texts::Texts::new(include_str!("res/refusals.txt"));

/// This crate's refusal text `key` with its parameters filled.
fn text(key: &str, params: &[(&str, &str)]) -> String {
    REFUSAL_TEXTS.render(key, params)
}

#[cfg(test)]
mod tests;

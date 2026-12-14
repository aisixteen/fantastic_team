//! `agentic_resources` — a generic registry of spawnable BUNDLES.
//!
//! A spawnable bundle is a META BUNDLE: a fantastic `bundles/<name>/bundle.yaml` with a
//! `base`, its directive (`record.post_system_prompt`) and its lines
//! (`record.can`, grant model v9), and no model. The registry creates an agent from one
//! (`create`). A bundle's card is base's `reflect {bundles: "all", bundle_names: [..]}`: each
//! named meta bundle's OWN card (`sentence`, and its `record`: `post_system_prompt`, `can`); a
//! field it inherits is read by reflecting its `base` the same way. No verb here. Who runs on them is base's `reflect {tree: "ids",
//! handler_modules: [..]}` (on the root, or any agent whose tree holds them): no verb here.
//!
//! The child runs on its SPAWNER's backend (its handler and provider fields), with the
//! `model` the spawner names in `create` (its own when it names none): the spawner says
//! which model, from its own job prompt.
//!
//! NOTHING is counted or marked. An agent is its name and its bundle (`handler_module`),
//! so the tree says who runs: every agent whose bundle is a spawnable meta bundle. A
//! delete takes it out and a restart rebuilds it. There are no limits. The task tree is
//! not kept here: that is `task_registry`.
//!
//! A spawned agent tells its parent with plain `send`: its `can` holds `$parent: {call:
//! [send]}`, so the message starts the parent's next pass. The child sits under its
//! spawner, which controls it by position. The registry creates it FOR ITS ASKER
//! (`call_for`, the base pattern of a verb that creates for its asker): the kernel judges
//! the create, and every line the child gets, as the asker's own.
//!
//! NO CLEANUP: nothing is retired or deleted when a child is done;
//! `delete_agent` is the only way out.
//!
//! `create` may branch `from` a fork point of an existing agent (`from:{agent, at}`):
//! the registry forks it (ai_core `fork {at}`). The result is a CLONE with every setting of
//! the source chat (its bundle is the source's own), its record untouched, beside the
//! source. That call takes only `from`: the declaration is a `oneOf` of the two
//! shapes, so mixing them is refused by the engine. The caller gets control of it; nothing
//! else is written. `create` sends nothing and has no task: the caller kick-starts the child
//! with a plain `send`.
//!
//! Verbs: `boot`, `reflect`, `create`.
//!
//! WHAT IT PUBLISHES. The fleet is the tree, so the registry follows the kernel's own
//! lifecycle stream (`added` / `removed`) from its `boot` on (the kernel sends it when it
//! creates or loads the registry), and emits
//! [`FLEET_CHANGED`] `{type, change: "added"|"removed", agent, bundle}` on its own id
//! whenever an agent on a spawnable bundle is made (a `create`, a clone, a
//! `create_agent`) or deleted. Its view watches the registry and re-reads on each one: the
//! kinds (its `reflect`), their cards (a web `reflect` naming `bundle_names`: base's reflect
//! flags on the registry's own reflect, read as itself) and who runs on each (a web `reflect`
//! naming `handler_modules`, which the registry sends on, as itself, to the root: base's
//! reflect, read through the registry's line on the root).

#![deny(missing_docs)]

pub mod cards;
pub mod record;
pub mod verbs;

use async_trait::async_trait;
use cards::Card;
use fantastic_bundle::quote_str;
use fantastic_kernel::bundle::{BundleError, Handler, Reply};
use fantastic_kernel::refusal;
use fantastic_kernel::{
    current_origin, AgentId, Asker, Item, Kernel, Outcome, SubscriberToken,
};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

/// `handler_module` key under which this bundle registers.
pub const HANDLER_MODULE: &str = "agentic_resources.tools";

/// What the bundle is for: its one short man text; how to call it is rendered from its
/// declared verbs (`docs`, `reflect`).
pub const MAN: &str = "A registry of spawnable bundles (meta bundles): create an agent from one as a child of the caller (a bundle's card is base's `reflect {bundles: all, bundle_names}`). A spawnable bundle is a meta bundle whose record carries a directive and its grants; a child runs on its spawner's provider, and the caller controls it.";

/// The registry's own view (`view.html`): [`team_agent_view::renderer`] makes the module the page mounts.
const VIEW: &str = include_str!("view.html");
/// The `payload.type`s its `web_call` answers: the renderer's calls, each the verb it names. A
/// `reflect` naming `handler_modules` is the root's reflect, sent on as the registry ([`who_runs`]);
/// one naming `bundle_names` is the registry's own reflect with base's flags ([`own_cards`]).
pub const WEB_TYPES: [&str; 1] = ["reflect"];

/// The event the registry emits on its own id when its fleet changed.
pub const FLEET_CHANGED: &str = "fleet_changed";

/// What every spawned agent holds on its parent: it tells it with a message.
const CHILD_VERBS: [&str; 1] = ["send"];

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

/// THE FLEET TAP: the kernel's lifecycle stream (fantastic's `publish_changes`), each add or
/// removal of an agent on a spawnable bundle emitted as [`FLEET_CHANGED`] on the registry's
/// own id. A removal names no bundle, so the tap remembers the bundle of every fleet member
/// it has seen.
fn follow_fleet(kernel: &Arc<Kernel>, me: AgentId) -> SubscriberToken {
    let mut known: BTreeMap<String, String> = spawned(kernel)
        .into_iter()
        .map(|s| (s.id.as_str().to_string(), s.bundle))
        .collect();
    kernel.publish_changes(me, lifecycle_of, move |k, (change, id)| {
        let bundle = if change == "added" {
            let names: Vec<String> = cards::of(k).into_iter().map(|c| c.name).collect();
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

/// One agent running on a spawnable bundle.
struct Spawned {
    id: AgentId,
    bundle: String,
}

/// Every agent whose bundle (`handler_module`) is one of the kernel's spawnable meta
/// bundles, by id.
fn spawned(kernel: &Kernel) -> Vec<Spawned> {
    let names: Vec<String> = cards::of(kernel).into_iter().map(|c| c.name).collect();
    let mut out: Vec<Spawned> = kernel
        .agent_ids()
        .into_iter()
        .filter_map(|id| {
            let bundle = kernel.resolve_target(id.as_str())?.handler_module.clone()?;
            names.contains(&bundle).then_some(Spawned { id, bundle })
        })
        .collect();
    out.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
    out
}

/// The spawnable bundles, and the bundles that failed to load (their errors).
fn cards_of(kernel: &Kernel) -> (Vec<Card>, Vec<String>) {
    let errors = kernel
        .bundles
        .folder_rows()
        .iter()
        .filter_map(|r| r.get("error").and_then(Value::as_str).map(str::to_string))
        .collect();
    (cards::of(kernel), errors)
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
        Some(team_agent_view::renderer(VIEW, &[]))
    }

    async fn handle(
        &self,
        agent_id: &AgentId,
        call: Self::Call,
        kernel: &Arc<Kernel>,
    ) -> Result<Reply, BundleError> {
        let call = match call {
            verbs::Call::WebCall(w) => match team_agent_view::web_own::<verbs::Call>(agent_id.as_str(), w.payload.r#type, w.payload.rest, &WEB_TYPES) {
                Ok(verbs::Call::Reflect(r)) if r.handler_modules.is_some() => return Ok(who_runs(kernel, &r).await),
                Ok(verbs::Call::Reflect(r)) if r.bundle_names.is_some() => return Ok(own_cards(agent_id, kernel, &r).await),
                Ok(own) => return self.handle(agent_id, own, kernel).await,
                Err(refused) => return Ok(Some(refused)),
            },
            other => other,
        };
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
                let names: Vec<String> = cards_of(kernel).0.into_iter().map(|c| c.name).collect();
                // its own `tiers` (the worker records a team may make): a caller holding a line
                // here reads them, as every reflect shows a record's keys to whoever holds a line
                let tiers = kernel
                    .resolve_target(agent_id.as_str())
                    .and_then(|a| a.record().meta.get("tiers").cloned())
                    .unwrap_or(Value::Null);
                json!({
                    "id": agent_id.as_str(),
                    "sentence": MAN,
                    "enabled": true, "bundles": names, "tiers": tiers,
                })
            }
            // answered above, as the verb it names
            verbs::Call::WebCall(_) => unreachable!("a web_call is answered before the match"),
            verbs::Call::Create(a) => {
                // the create (or the fork) is a call made for the asker (#795): the verb
                // defers its settle and the call's settle settles it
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

/// `create`: a child of the asker, created FOR THE ASKER (`call_for`), so the kernel judges
/// the create and every line it writes as the asker's own (grant model v9: an agent hands
/// out only what its written lines hold). `done` gets the reply.
async fn make<F, Fut>(reg: &AgentId, a: verbs::Create, kernel: &Arc<Kernel>, done: F)
where
    F: FnOnce(Value) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let (cards, _) = cards_of(kernel);
    let caller = current_origin();
    let Some(asker) = Asker::current() else {
        return done(refusal::refusal(
            refusal::BAD_ARG,
            "create: no asker".to_string(),
        ))
        .await;
    };
    let fresh = match a {
        verbs::Create::Cloned(c) => {
            // a clone is of the source's own bundle
            let src = AgentId::from(c.from.agent.as_str());
            let Some(source) = kernel.resolve_target(src.as_str()) else {
                return done(refusal::refusal(
                    refusal::NOT_FOUND,
                    format!("agent {} not found", quote_str(&c.from.agent)),
                ))
                .await;
            };
            let bundle = source.handler_module.clone().unwrap_or_default();
            if !cards.iter().any(|k| k.name == bundle) {
                return done(refusal::refusal(
                    refusal::NOT_FOUND,
                    format!("bundle {} not found", quote_str(&bundle)),
                ))
                .await;
            }
            return create_from(kernel, &asker, bundle, c.from.agent, c.from.at, done).await;
        }
        verbs::Create::Fresh(f) => f,
    };
    let bundle = fresh.bundle.clone();
    let Some(card) = cards.iter().find(|c| c.name == bundle) else {
        return done(refusal::refusal(
            refusal::NOT_FOUND,
            format!("bundle {} not found", quote_str(&bundle)),
        ))
        .await;
    };
    // the chat: on the spawner's provider (or the one named), with the model named (or the spawner's)
    let tier_fields = match chat_of(kernel, &caller, &fresh) {
        Ok(b) => b,
        Err(r) => return done(r).await,
    };
    let parent = caller.clone().unwrap_or_else(|| reg.clone());
    let child = fantastic_kernel::lifecycle::mint_id(&bundle);

    // the child: its bundle, id, fields and lines. The create is made FOR THE ASKER
    // (`call_for`), as base verbs that create for their asker do: the kernel judges it as
    // the asker's own create under itself, and every line as one the asker hands out
    // (the card's, its `$parent` send, its provider's and its store's).
    let mut spec = Map::new();
    for (k, v) in &tier_fields {
        spec.insert(k.clone(), v.clone());
    }
    if let Some(n) = &fresh.name {
        spec.insert("display_name".to_string(), json!(n));
    }
    let (can, own) = child_can(card.grants.clone(), &tier_fields);
    spec.insert("can".to_string(), Value::Object(can.clone()));
    spec.insert("type".to_string(), json!("create_agent"));
    spec.insert("parent_id".to_string(), json!(parent.as_str()));
    spec.insert("id".to_string(), json!(child));
    spec.insert("handler_module".to_string(), json!(bundle));
    let provider = provider_of(&tier_fields);
    let model = tier_fields.get("model").cloned().unwrap_or(Value::Null);
    let (k, me) = (kernel.clone(), asker.clone());
    kernel
        .call_for_then(
            &asker,
            Item::new("kernel", Value::Object(spec)),
            move |out| async move {
                let made = out.result;
                let Some(id) = made.get("id").and_then(Value::as_str).map(String::from) else {
                    return done(made).await;
                };
                let reply = json!({"id": id, "bundle": bundle, "provider": provider, "model": model});
                let Some(own) = own else {
                    return done(reply).await;
                };
                // its line on itself is written once it exists (a line names a live agent),
                // by the asker again
                let mut can = can;
                can.insert(id.clone(), own);
                k.call_for_then(
                    &me,
                    Item::new("kernel", json!({"type": "update_agent", "id": id, "can": can})),
                    move |out| async move {
                        if out.result.get("error").is_some() {
                            return done(out.result).await;
                        }
                        done(reply).await;
                    },
                )
                .await;
            },
        )
        .await;
}

/// The chat fields a child takes from its spawner: where its conversation lives and how it
/// is kept. Never a provider's (model kind, endpoint, key, prices): those are its provider's.
const CHAT_FIELDS: [&str; 4] = [
    "memory_store_id",
    "context_window",
    "context_strategy",
    "caching",
];

/// The verbs a chat calls on its provider.
/// `models`: a chat asks its provider which model it will run before its first request (the
/// call form it is taught follows the model).
const PROVIDER_VERBS: [&str; 3] = ["complete", "watch", "models"];

/// The verbs a chat calls on the store it keeps its conversation in.
/// `search`: the chat's own `grep` searches its rows through the store.
const STORE_VERBS: [&str; 3] = ["append", "read", "search"];

/// The child's chat record: an AI chat (its bundle's base, `ai_chat.tools`) that
/// completes through `provider_id` on `model`. `provider` and `model` in the create name
/// them; absent, the spawner's own (an AI spawner is a chat with a `provider_id`); no
/// `model` anywhere, the provider's default. A caller that is no chat (the operator, a
/// tool) names the `provider`.
fn chat_of(
    kernel: &Kernel,
    caller: &Option<AgentId>,
    a: &verbs::Fresh,
) -> Result<Map<String, Value>, Value> {
    let mut out = Map::new();
    let spawner = caller
        .as_ref()
        .and_then(|c| kernel.resolve_target(c.as_str()))
        .map(|a| a.record().meta);
    if let Some(meta) = &spawner {
        for k in CHAT_FIELDS {
            if let Some(v) = meta.get(k) {
                out.insert(k.to_string(), v.clone());
            }
        }
    }
    let own = |k: &str| {
        spawner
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
        return Err(refusal::missing(
            "create",
            "provider (the provider agent the child completes through; a chat spawner's is its own)",
        ));
    };
    out.insert(
        fantastic_ai::remote_provider::PROVIDER_FIELD.into(),
        json!(provider),
    );
    if let Some(m) = a.model.clone().or_else(|| own("model")) {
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

/// The child's `can` at its create: the card's lines (the asker holds each one), plus what
/// the registry hands out itself —
/// its line on its parent (`send`), and the tier's lines (`tier_lines`); and apart, the line
/// it gets on itself once it exists.
///
/// A card's `create` line moves onto the child's own id, beside `send` on itself: the child
/// makes agents in its own subtree only (a create line gives nothing on its target), and
/// its own `send` is the written hold the `$parent` line of each child it makes needs. A
/// card names no id of the agent made from it, so its create line names whatever id the
/// card's author wrote (the main lead's). The `call` beside it stays a line on that id.
fn child_can(can: Map<String, Value>, tier: &Map<String, Value>) -> (Map<String, Value>, Option<Value>) {
    let mut out = Map::new();
    let mut create: Option<Value> = None;
    for (target, line) in can {
        match line.get("create") {
            Some(c) => {
                create = Some(c.clone());
                if let Some(call) = line.get("call") {
                    out.insert(target, json!({"call": call}));
                }
            }
            None => {
                out.insert(target, line);
            }
        }
    }
    out.entry("$parent")
        .or_insert_with(|| json!({"call": CHILD_VERBS}));
    let own = create.map(|c| json!({"call": CHILD_VERBS, "create": c}));
    (tier_lines(out, tier), own)
}

/// The lines a chat made from `tier` needs to run: on its provider (`complete`, `watch`)
/// and on the store it keeps its conversation in (`append`, `read`); a line `can` holds
/// on one of them already wins.
pub fn tier_lines(mut can: Map<String, Value>, tier: &Map<String, Value>) -> Map<String, Value> {
    if let Some(p) = provider_of(tier) {
        can.entry(p)
            .or_insert_with(|| json!({"call": PROVIDER_VERBS}));
    }
    if let Some(s) = tier
        .get("memory_store_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        can.entry(s.to_string())
            .or_insert_with(|| json!({"call": STORE_VERBS}));
    }
    can
}

/// `create {from:{agent, at}}`: `fork {at}` of `src`, made FOR THE ASKER, makes a CLONE
/// of it — same bundle, same record, same level (beside its source, in the source's
/// store). Nothing is written over the copy; whatever the fork refuses passes through.
async fn create_from<F, Fut>(
    kernel: &Arc<Kernel>,
    asker: &Asker,
    bundle: String,
    src: String,
    at: i64,
    done: F,
) where
    F: FnOnce(Value) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let k = Arc::clone(kernel);
    let item = Item::new(
        AgentId::from(src.as_str()),
        json!({"type": "fork", "at": at}),
    );
    kernel
        .call_for_then(asker, item, move |out| async move {
            let out = out.result;
            let Some(child) = out.get("id").and_then(Value::as_str).map(str::to_string) else {
                return done(out).await;
            };
            let copied = out.get("copied").cloned().unwrap_or(Value::Null);
            let model = k.resolve_target(&child)
                .and_then(|f| f.record().meta.get("model").cloned())
                .unwrap_or(Value::Null);
            done(json!({
                "id": child, "bundle": bundle, "model": model,
                "from": {"agent": src, "at": at}, "copied": copied,
            }))
            .await;
        })
        .await;
}

/// The view's read of who runs (a web `reflect` naming `handler_modules`): base's `reflect`
/// with those flags, sent on to the kernel's root AS THE REGISTRY (its line on the root), the
/// root's settle answering (#795). The registry's own tree holds none of them.
async fn who_runs(kernel: &Arc<Kernel>, flags: &fantastic_kernel::declared::common::Reflect) -> Reply {
    let mut payload = match serde_json::to_value(flags) {
        Ok(v) => v,
        Err(e) => return Some(refusal::refusal(refusal::BAD_ARG, format!("reflect: {e}"))),
    };
    payload["type"] = json!("reflect");
    let root = kernel
        .root()
        .map_or_else(|| AgentId::from("kernel"), |r| r.id.clone());
    let d = match kernel.defer() {
        Ok(d) => d,
        Err(refused) => return Some(refused),
    };
    let k = Arc::clone(kernel);
    kernel
        .call_then(Item::new(root, payload), move |out| async move {
            k.settle_deferred(d.pid(), Outcome::of_reply(Some(d.pid()), out.result));
        })
        .await;
    None
}

/// THE CARDS of the bundles a web `reflect` names (`bundle_names`): base's reflect flags on the
/// registry's own reflect, read as the registry itself (its own tree: the whole catalog), so
/// each named meta bundle comes with its own card (`sentence`, `record`).
async fn own_cards(
    agent_id: &AgentId,
    kernel: &Arc<Kernel>,
    flags: &fantastic_kernel::declared::common::Reflect,
) -> Reply {
    let me = kernel.resolve_target(agent_id.as_str())?;
    let mut reply = json!({"id": agent_id.as_str(), "sentence": MAN});
    match fantastic_kernel::reflect::apply_reflect_flags(kernel, Some(agent_id), &me, flags, &mut reply).await {
        Ok(()) => Some(reply),
        Err(raised) => Some(raised),
    }
}

/// The descriptions of this crate's verb and record schemas, by key (#760).
pub(crate) static SCHEMA_TEXTS: fantastic_kernel::texts::Texts =
    fantastic_kernel::texts::Texts::new(include_str!("res/schema.txt"));

#[cfg(test)]
mod tests;

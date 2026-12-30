//! The cadencer (`team_cadencer.tools`): on a cadence each lead gets a short
//! digest of the level directly below it. A sub-lead's line rolls up its whole
//! subtree. Only changes since the last digest are sent, and an empty digest is not
//! sent. A lead with no AI and no driver gets none: there is no one
//! to read it.
//!
//! The builder is pure: it takes a snapshot of the tree and the previous
//! snapshot. The bundle returns the digests; delivering them into each lead's
//! conversation is the caller's job. The bundle runs its own timer (when enabled)
//! and beats with the last tree given by a `tick`.
//!
//! Quiet mode still sends a short heartbeat digest every `HEARTBEAT_EVERY` beats
//! to a lead that has an idle member while tasks wait in the registry, so a driver
//! never sleeps through queued work.
//!
//! ITS SCOPE (team #491) is its position: it finds itself in the root's reflect, and its
//! PARENT's subtree is what it serves, every lead in it. Its own settings (`cadence`,
//! `quiet`, `enabled`, changed live by `set`) apply to that whole scope. A lead
//! in the scope with a cadencer child of its own is that cadencer's scope: this one skips the
//! lead's subtree (its digest, heartbeat and wakes), so the nearest cadencer wins, and the
//! lead still shows as one rollup line in its own lead's digest.
//!
//! THE DIGEST MEMORY (team #450). With a `memory_store_id` on its record (the field every
//! record may carry) and its line on that store, the cadencer appends one row
//! `{kind: "digest", tree, leads, at}` after a beat that built digests when the tree it
//! compared changed (a beat that only asks an idle lead writes none): that
//! tree and the leads that got one, at that wall second. At boot it reads its last
//! such row back and takes the tree as the one the next beat compares against and `at` as
//! those leads' last digest time, so the first digest after a restart carries only what changed
//! since the last one sent. Without a store it keeps them in RAM only.
//!
//! THE WAKES (team #450). An agent that holds a task and runs no pass (its `status` is not
//! `generating`) after a refused pass or a restart would wait for a message that never comes,
//! so the cadencer sends it one digest line, `wake: you hold T, continue`:
//! - a lone lead (a digest lead with no AI agent under it, which gets no digest of a level
//!   below; the team's tools and stores beside it are no members) holding a task is woken on
//!   the first beat it is found so, then once every `HEARTBEAT_EVERY` beats while it stays so
//!   (the heartbeat's counters): a key that was refused and is set again reaches it at the
//!   latest that many beats later, with no message from anyone;
//! - the first beat after a restart (the cadencer's `boot`) wakes every idle agent that holds
//!   a task, once;
//! - no wake goes by a cadencer whose timer is off (it beats no more), none to an agent in a
//!   nested cadencer's scope, and none to an agent that got a digest in the same beat.
//!
//! THE CHECK. On every beat the cadencer asks each lead that runs no pass and is not
//! paused one question ([`CHECK`]): is everything that was pending completed, by it and by its workers. When a
//! digest or a wake goes to that lead in the same beat, the question is a line of it.
//!
//! NO MODEL, NO MESSAGE (team #524). A chat whose `status` says `no_model` (its last pass
//! ended for want of a model and none was set since) is sent nothing: no digest, heartbeat,
//! wake or check, each of which would only end one more pass with an error row. From the
//! first beat its status no longer says so it is told as before. A status that errors or
//! does not carry the key is a chat with a model.
//!
//! WHAT IT PUBLISHES (the kernel's `emit` on its own id, so every watcher of the agent
//! follows it): [`SETTINGS_CHANGED`] `{type, settings}` after a `set` or `configure` that
//! took, and [`TICKED`] `{type, ticks, sent, delivery_errors}` after every beat (a `tick`
//! call, or the timer's beat once its digests went out). Its view watches the agent and
//! re-reads `status` on each one.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fantastic_kernel::bundle::{BundleError, Handler, Reply};
use fantastic_kernel::{AgentId, Kernel, SubscriberToken};
use serde_json::{json, Value};
use tokio::task::JoinHandle;

use crate::cadence_feed::{self, CostMeter};
use crate::peers::{then, Fut, KernelPeers, Peers, Then};

/// The handler module name this bundle registers under.
pub const HANDLER_MODULE: &str = "team_cadencer.tools";
const NAME: &str = "team_cadencer";
/// What the bundle is for: its one short man text; how to call it is rendered from its
/// declared verbs (`docs`, `reflect`).
const MAN: &str = include_str!("cadencer/res/man.txt");

pub mod record;
pub mod verbs;

/// The cadencer's own view (the design mock's cadencer page, `view.html`): [`team_agent_view::renderer`]
/// makes the module the page mounts.
const VIEW: &str = include_str!("cadencer/view.html");
/// The view's view-model (`cadencer/view_vm.js`, base's MVVM): the renderer module carries it.
const VIEW_MODEL: &str = include_str!("cadencer/view_vm.js");

/// The question every beat asks an idle lead.
const CHECK: &str = include_str!("cadencer/res/check.txt");
/// The lines of a digest, by key (#760): the model reads them.
pub(crate) static DIGEST_TEXTS: fantastic_kernel::texts::Texts =
    fantastic_kernel::texts::Texts::new(include_str!("cadencer/res/digest.txt"));

/// The event a `set` or `configure` that took emits on the cadencer's own id.
pub const SETTINGS_CHANGED: &str = "settings_changed";
/// The event every beat emits on the cadencer's own id.
pub const TICKED: &str = "ticked";

/// One agent in a snapshot of the tree.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Node {
    pub(crate) id: String,
    pub(crate) parent: Option<String>,
    pub(crate) driver: String,
    pub(crate) has_ai: bool,
    pub(crate) state: String,
    pub(crate) task: String,
    /// It holds `task` itself: false for one of a subtree it is in, which the subtree's root holds.
    pub(crate) own_task: bool,
    pub(crate) open_inquiry: bool,
    pub(crate) time_on_task_s: u64,
    /// A digest lead (on one of [`crate::tree::DIGEST_BUNDLES`]).
    pub(crate) lead: bool,
    /// A pass is in flight (its `status` says `generating`).
    pub(crate) generating: bool,
    /// A pass of it has no model (its `status` says `no_model`): it can read no message.
    pub(crate) no_model: bool,
    /// Its bundle (`handler_module`), as the reflect names it: a nested cadencer is one on
    /// this bundle.
    pub(crate) bundle: String,
}

/// The live settings of the cadencer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Settings {
    pub(crate) enabled: bool,
    pub(crate) cadence_s: u64,
    pub(crate) quiet: bool,
}

impl Default for Settings {
    /// The declared defaults of the record.
    fn default() -> Self {
        Settings::of_record(&serde_json::Map::new())
    }
}

impl Settings {
    /// The settings a record states, each field as the declaration reads it (the
    /// record's own value, else the declared default).
    fn of_record(meta: &serde_json::Map<String, Value>) -> Settings {
        let get = |k: &str| record::RECORD.get(meta, k);
        Settings {
            enabled: get("enabled").and_then(|v| v.as_bool()).unwrap_or_default(),
            cadence_s: get("cadence").and_then(|v| v.as_u64()).unwrap_or_default(),
            quiet: get("quiet").and_then(|v| v.as_bool()).unwrap_or_default(),
        }
    }
}

/// Beats between two heartbeat digests of a quiet lead with idle members and queued work.
const HEARTBEAT_EVERY: u64 = 3;

/// The ids a nested cadencer serves, which this one (`me`) skips: for every other cadencer
/// in `tree`, its parent and that parent's whole subtree (the nearest cadencer wins). A
/// cadencer beside this one (under the same scope root, the node with no parent) takes
/// nothing from it.
fn nested(tree: &[Node], me: Option<&str>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for c in tree
        .iter()
        .filter(|n| n.bundle == HANDLER_MODULE && Some(n.id.as_str()) != me)
    {
        let Some(p) = c.parent.as_deref() else {
            continue;
        };
        if tree.iter().any(|n| n.id == p && n.parent.is_none()) {
            continue;
        }
        out.insert(p.to_string());
        out.extend(subtree(tree, p).into_iter().map(|n| n.id.clone()));
    }
    out
}

/// One digest: who it goes to and its lines.
#[derive(Debug, PartialEq)]
pub(crate) struct Digest {
    pub(crate) to: String,
    pub(crate) lines: Vec<String>,
}

fn children_of<'a>(tree: &'a [Node], id: &str) -> Vec<&'a Node> {
    tree.iter()
        .filter(|n| n.parent.as_deref() == Some(id))
        .collect()
}

/// A lead with no AI agent directly under it: its children, if any, are the team's tools and
/// stores (the stock lead's `github`, `tasks`, key stores, a scheduler), which are no members.
fn is_lone(tree: &[Node], n: &Node) -> bool {
    n.lead && !children_of(tree, &n.id).iter().any(|c| c.has_ai)
}

fn subtree<'a>(tree: &'a [Node], id: &str) -> Vec<&'a Node> {
    let mut out = Vec::new();
    let mut stack = children_of(tree, id);
    while let Some(n) = stack.pop() {
        out.push(n);
        stack.extend(children_of(tree, &n.id));
    }
    out
}

/// A node holds a task when it has one, or an inquiry is open on it.
fn holds_task(n: &Node) -> bool {
    !n.task.is_empty() || n.open_inquiry
}

fn changed(now: &Node, prev: Option<&Node>) -> bool {
    match prev {
        None => true,
        Some(p) => p.state != now.state || p.task != now.task,
    }
}

/// Whether the next beat would find a change between `prev` and `now` ([`changed`], or an agent
/// that is gone).
fn tree_changed(now: &[Node], prev: &[Node]) -> bool {
    now.len() != prev.len()
        || now
            .iter()
            .any(|n| changed(n, prev.iter().find(|p| p.id == n.id)))
}

fn node_line(n: &Node) -> String {
    DIGEST_TEXTS.render(
        "node",
        &[
            ("id", &n.id),
            ("state", &n.state),
            ("task", &n.task),
            ("seconds", &n.time_on_task_s.to_string()),
        ],
    )
}

fn rollup_line(id: &str, group: &[&Node]) -> String {
    let mut by: BTreeMap<&str, usize> = BTreeMap::new();
    for n in group {
        *by.entry(n.state.as_str()).or_insert(0) += 1;
    }
    let states = by
        .iter()
        .map(|(k, v)| {
            DIGEST_TEXTS.render("rollup_state", &[("count", &v.to_string()), ("state", *k)])
        })
        .collect::<Vec<_>>()
        .join(", ");
    DIGEST_TEXTS.render(
        "rollup",
        &[
            ("id", id),
            ("count", &group.len().to_string()),
            ("states", &states),
        ],
    )
}

/// Build the digests for one tick. A line goes out when its branch changed
/// since `prev`; in quiet mode nothing else does. A lead with no lines gets no digest.
#[cfg(test)]
pub(crate) fn build(tree: &[Node], prev: &[Node], s: &Settings) -> Vec<Digest> {
    build_with(tree, prev, s, &BTreeSet::new())
        .into_iter()
        .map(|(_, d)| d)
        .collect()
}

/// Where a lead's digest goes: its driver, else the lead itself when it has an AI; a lead
/// with neither has no reader, so it gets none.
fn target_of(lead: &Node) -> Option<String> {
    if !lead.driver.is_empty() {
        Some(lead.driver.clone())
    } else if lead.has_ai {
        Some(lead.id.clone())
    } else {
        None
    }
}

/// [`build`] skipping the leads in `skip` (a nested cadencer's scope); each digest comes
/// with its lead's id.
fn build_with(
    tree: &[Node],
    prev: &[Node],
    s: &Settings,
    skip: &BTreeSet<String>,
) -> Vec<(String, Digest)> {
    let mut out = Vec::new();
    for lead in tree.iter().filter(|n| !children_of(tree, &n.id).is_empty()) {
        if skip.contains(&lead.id) {
            continue;
        }
        let mut lines = Vec::new();
        for c in children_of(tree, &lead.id) {
            let mut group: Vec<&Node> = vec![c];
            group.extend(subtree(tree, &c.id));
            let any_change = group
                .iter()
                .any(|n| changed(n, prev.iter().find(|p| p.id == n.id)));
            if s.quiet && !any_change {
                continue;
            }
            lines.push(if group.len() == 1 {
                node_line(c)
            } else {
                rollup_line(&c.id, &group)
            });
        }
        let Some(to) = target_of(lead) else {
            continue;
        };
        if lines.is_empty() {
            continue;
        }
        out.push((lead.id.clone(), Digest { to, lines }));
    }
    out
}

/// The quiet-mode heartbeat. A quiet lead that got no digest this beat, has an
/// idle member (no task in hand) and sees work queued counts a beat in
/// `counters`; every `HEARTBEAT_EVERY`th such beat it gets one short line. The
/// counter restarts when the lead got a regular digest or the condition fails.
/// `got` holds this beat's digests with their lead; the new ones are returned.
fn heartbeat(
    tree: &[Node],
    got: &[(String, Digest)],
    load: &Value,
    s: &Settings,
    skip: &BTreeSet<String>,
    counters: &mut BTreeMap<String, u64>,
) -> Vec<(String, Digest)> {
    let queued = load["tasks"]["queued"].as_u64().unwrap_or(0);
    let mut out = Vec::new();
    for lead in tree.iter().filter(|n| !children_of(tree, &n.id).is_empty()) {
        let idle = children_of(tree, &lead.id)
            .iter()
            .filter(|c| c.has_ai && c.state == "idle" && !holds_task(c))
            .count();
        let to = target_of(lead);
        let due = s.quiet
            && to.is_some()
            && !skip.contains(&lead.id)
            && !got.iter().any(|(l, _)| *l == lead.id)
            && idle > 0
            && queued > 0;
        let Some(to) = to.filter(|_| due) else {
            counters.remove(&lead.id);
            continue;
        };
        let c = counters.entry(lead.id.clone()).or_insert(0);
        *c += 1;
        if *c >= HEARTBEAT_EVERY {
            *c = 0;
            out.push((
                lead.id.clone(),
                Digest {
                    to,
                    lines: vec![DIGEST_TEXTS.render(
                        "heartbeat",
                        &[("idle", &idle.to_string()), ("queued", &queued.to_string())],
                    )],
                },
            ));
        }
    }
    out
}

/// The key of a lone lead's wake count among the heartbeat's counters (which are keyed by
/// the lead's id).
fn wake_key(id: &str) -> String {
    format!("wake:{id}")
}

/// The wake line of an agent that holds `task`.
fn wake_line(task: &str) -> String {
    DIGEST_TEXTS.render("wake", &[("task", task)])
}

/// THE WAKES (see the module text): who gets a wake line this beat. `fresh` is the first
/// beat after a restart; `got` holds this beat's digests; `skip` a nested cadencer's scope;
/// `counters` are the heartbeat's, a lone lead's under its own key ([`wake_key`]): the heartbeat
/// starts a lead's count over every beat its condition fails, which a lead with tools under it
/// meets, so the two never share one count.
fn wakes(
    tree: &[Node],
    got: &[(String, Digest)],
    skip: &BTreeSet<String>,
    counters: &mut BTreeMap<String, u64>,
    fresh: bool,
) -> Vec<(String, Digest)> {
    let mut out = Vec::new();
    for n in tree {
        let lone = is_lone(tree, n);
        let idle_holder = n.own_task && !n.task.is_empty() && !n.generating;
        let off = skip.contains(&n.id);
        let to = target_of(n).filter(|to| !got.iter().any(|(_, d)| &d.to == to));
        let (Some(to), true, false) = (to, idle_holder, off) else {
            if lone {
                counters.remove(&wake_key(&n.id));
            }
            continue;
        };
        let due = if lone {
            let c = counters.entry(wake_key(&n.id)).or_insert(0);
            let due = fresh || *c == 0;
            *c = (*c + 1) % HEARTBEAT_EVERY;
            due
        } else {
            fresh
        };
        if due {
            out.push((
                n.id.clone(),
                Digest {
                    to,
                    lines: vec![wake_line(&n.task)],
                },
            ));
        }
    }
    out
}

/// THE CHECK (see the module text): every lead that runs no pass is asked, in this beat's
/// message to it when `got` holds one, else in one of its own. `skip`: a nested cadencer's
/// scope and the paused leads.
fn check(tree: &[Node], got: &mut Vec<(String, Digest)>, skip: &BTreeSet<String>) {
    for n in tree.iter().filter(|n| n.lead && !n.generating) {
        let Some(to) = target_of(n).filter(|_| !skip.contains(&n.id)) else {
            continue;
        };
        let line = CHECK.trim_end().to_string();
        match got.iter_mut().find(|(_, d)| d.to == to) {
            Some((_, d)) => d.lines.push(line),
            None => got.push((
                n.id.clone(),
                Digest {
                    to,
                    lines: vec![line],
                },
            )),
        }
    }
}

fn str_of(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn u64_of(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(|x| x.as_u64()).unwrap_or(0)
}

fn node_from(v: &Value) -> Option<Node> {
    let id = v.get("id")?.as_str()?.to_string();
    Some(Node {
        id,
        parent: v.get("parent").and_then(|x| x.as_str()).map(String::from),
        has_ai: v.get("has_ai").and_then(|x| x.as_bool()).unwrap_or(true),
        driver: str_of(v, "driver"),
        state: str_of(v, "state"),
        task: str_of(v, "task"),
        own_task: v["own_task"] == true,
        open_inquiry: false,
        time_on_task_s: u64_of(v, "time_on_task_s"),
        lead: false,
        generating: false,
        no_model: false,
        bundle: str_of(v, "bundle"),
    })
}

impl From<verbs::TreeNode> for Node {
    fn from(n: verbs::TreeNode) -> Node {
        let generating = n.state == "generating";
        Node {
            id: n.id,
            parent: n.parent,
            has_ai: n.has_ai,
            driver: n.driver,
            state: n.state,
            // a tree given by `tick` names each agent's own task
            own_task: !n.task.is_empty(),
            task: n.task,
            open_inquiry: false,
            time_on_task_s: n.time_on_task_s,
            lead: false,
            // a tree given by `tick` names a pass in flight by its state
            generating,
            no_model: false,
            bundle: String::new(),
        }
    }
}

fn apply_set(s: &mut Settings, p: &verbs::Set) {
    if let Some(e) = p.enabled {
        s.enabled = e;
    }
    if let Some(c) = p.cadence {
        s.cadence_s = c;
    }
    if let Some(q) = p.quiet {
        s.quiet = q;
    }
}

fn settings_json(s: &Settings) -> Value {
    json!({
        "enabled": s.enabled,
        "cadence": s.cadence_s,
        "quiet": s.quiet,
    })
}

/// The record keys the settings are kept under: the verb arg names.
/// Written into the cadencer's own agent record on `set` and `configure`, and
/// read back at boot.
fn record_patch(inner: &Inner) -> serde_json::Map<String, Value> {
    match settings_json(&inner.settings) {
        Value::Object(m) => m,
        _ => serde_json::Map::new(),
    }
}

/// Load the keys `record_patch` writes from a record. Returns true when any
/// of them was present.
fn load_from_record(inner: &mut Inner, meta: &serde_json::Map<String, Value>) -> bool {
    let mut loaded = false;
    if let Some(r) = meta.get("bundles").and_then(|v| v.as_str()) {
        inner.bundles = Some(r.to_string());
        loaded = true;
    }
    inner.store = meta
        .get("memory_store_id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    inner.task_registry = meta
        .get("task_registry_id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    loaded |= ["enabled", "cadence", "quiet"]
        .iter()
        .any(|k| meta.contains_key(*k));
    inner.settings = Settings::of_record(meta);
    loaded
}

/// A node as a digest row keeps it: the keys [`node_from`] reads back.
fn node_json(n: &Node) -> Value {
    json!({
        "id": n.id, "parent": n.parent, "has_ai": n.has_ai, "driver": n.driver,
        "state": n.state, "task": n.task,
        "time_on_task_s": n.time_on_task_s,
    })
}

/// The digest row of a beat: the tree it compared against next, the leads that got a
/// digest, the wall second.
fn digest_row(tree: &[Node], leads: &[String], at: u64) -> Value {
    json!({
        "kind": "digest",
        "tree": tree.iter().map(node_json).collect::<Vec<_>>(),
        "leads": leads,
        "at": at,
    })
}

/// Take the last digest row back (the store's `read` reply): its tree becomes the one the
/// next beat compares against, its `at` (wall seconds) its leads' last digest time on this
/// cadencer's clock (`now_wall` the wall second now). A reply with no row changes nothing,
/// and neither does one that comes after a beat ran: that beat's tree and digests are newer.
fn restore_digest(inner: &mut Inner, reply: &Value, now_wall: u64) {
    if inner.last_beat_s.is_some() {
        return;
    }
    let Some(row) = reply["rows"].as_array().and_then(|r| r.first()) else {
        return;
    };
    let tree: Vec<Node> = row["tree"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(node_from)
        .collect();
    if tree.is_empty() {
        return;
    }
    inner.prev = tree;
    // the clock counts from its first use: a digest `ago` seconds back sits at now - ago,
    // floored at the clock's zero
    let now = inner.clock();
    let ago = now_wall.saturating_sub(row["at"].as_u64().unwrap_or(now_wall));
    for lead in row["leads"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| l.as_str())
    {
        inner
            .last_digest_s
            .insert(lead.to_string(), now.saturating_sub(ago));
    }
}

fn digest_json(d: &Digest) -> Value {
    json!({"to": d.to, "lines": d.lines, "text": d.lines.join("\n")})
}

#[derive(Default)]
struct Inner {
    settings: Settings,
    tree: Vec<Node>,
    prev: Vec<Node>,
    ticks: u64,
    digests_sent: u64,
    delivery_errors: u64,
    meter: CostMeter,
    peers: Option<Arc<dyn Peers>>,
    /// The bundles registry (bundles mode): set, the digest tree is the created tree, read from
    /// the root's reflect.
    bundles: Option<String>,
    /// The kernel, for the grants to the created leads (set with the peers).
    kernel: Option<Arc<Kernel>>,
    /// The cadencer's own id (set with the peers): where its events are emitted.
    self_id: Option<AgentId>,
    /// Which bundles have an AI (set with the peers): an AI chat, by its bundle's base. The
    /// load counts only the agents that have one.
    has_ai: Option<crate::plan::HasAi>,
    /// Consecutive quiet beats with idle members and queued work, per lead; a lone lead's wake
    /// count sits beside them under its own key ([`wake_key`]).
    quiet_beats: BTreeMap<String, u64>,
    /// The clock second of each lead's last digest.
    last_digest_s: BTreeMap<String, u64>,
    /// Set at boot: the next beat is the first after a restart, and wakes every idle agent
    /// that holds a task.
    fresh: bool,
    /// The record's `memory_store_id`: where the digest rows go (the digest memory).
    store: Option<String>,
    /// The record's `task_registry_id`: the task registry whose `list` the digests read.
    task_registry: Option<String>,
    /// The leads the last beat built a digest for.
    last_leads: Vec<String>,
    timer_cfg: Option<(bool, u64)>,
    /// The bundles registry's `load` object from the last read (`Null` when none came).
    load: Value,
    /// The clock's zero, set at first use. Per cadencer, so one cadencer's
    /// clock never depends on another's (tokio paused time differs per test).
    origin: Option<tokio::time::Instant>,
    last_beat_s: Option<u64>,
    next_beat_s: Option<u64>,
    timer: Option<JoinHandle<()>>,
    /// The team-notice tap ([`crate::team_notice`]), started once at boot.
    notice: Option<(SubscriberToken, JoinHandle<()>)>,
}

impl Inner {
    /// Seconds since this cadencer's first use; honors tokio paused time.
    fn clock(&mut self) -> u64 {
        let origin = *self.origin.get_or_insert_with(tokio::time::Instant::now);
        tokio::time::Instant::now().duration_since(origin).as_secs()
    }
}

fn timer_alive(inner: &Inner) -> bool {
    inner.timer.as_ref().is_some_and(|h| !h.is_finished())
}

/// The load of ONE digest (team #491): its workers are the agents with an AI among that
/// digest's own rows, the members of `lead` (busy and idle);
/// its task counts are the registry's, from the last read.
fn digest_load(inner: &Inner, lead: &str) -> Value {
    let mut load = inner.load.clone();
    if !load.is_object() {
        return load;
    }
    let members: Vec<&Node> = children_of(&inner.tree, lead)
        .into_iter()
        .filter(|n| n.has_ai)
        .collect();
    let count = |f: &dyn Fn(&Node) -> bool| members.iter().filter(|n| f(n)).count();
    load["workers"] = json!({
        "busy": count(&|n| n.state == "busy"),
        "idle": count(&|n| n.state == "idle"),
    });
    load
}

/// One beat: build digests from the stored tree, then remember it.
fn beat(inner: &mut Inner) -> Vec<Digest> {
    let now = inner.clock();
    let s = inner.settings.clone();
    // a nested cadencer's scope is its own: this one skips it
    let skip = nested(&inner.tree, inner.self_id.as_ref().map(|i| i.as_str()));
    // in the created tree a digest goes to a lead only (its scope root may be any agent)
    let mut not_led = skip.clone();
    if inner.bundles.is_some() {
        not_led.extend(inner.tree.iter().filter(|n| !n.lead).map(|n| n.id.clone()));
    }
    let mut got = build_with(&inner.tree, &inner.prev, &s, &not_led);
    let beats = heartbeat(
        &inner.tree,
        &got,
        &inner.load,
        &s,
        &not_led,
        &mut inner.quiet_beats,
    );
    got.extend(beats);
    let fresh = std::mem::take(&mut inner.fresh);
    let woken = wakes(&inner.tree, &got, &skip, &mut inner.quiet_beats, fresh);
    got.extend(woken);
    // a paused lead holds every message until it is resumed: a question each beat would pile up
    let mut unasked = skip;
    if let Some(k) = &inner.kernel {
        let held = |to: String| fantastic_ai::pause::held(k, &AgentId::from(to.as_str()));
        let paused = inner.tree.iter().filter(|n| target_of(n).is_some_and(held));
        unasked.extend(paused.map(|n| n.id.clone()));
    }
    check(&inner.tree, &mut got, &unasked);
    // a chat whose pass has no model reads nothing: every message to it would only end a
    // pass with an error row. It is told again from the first beat its status stops saying so
    let mute: BTreeSet<&str> = inner
        .tree
        .iter()
        .filter(|n| n.no_model)
        .map(|n| n.id.as_str())
        .collect();
    got.retain(|(_, d)| !mute.contains(d.to.as_str()));
    for (lead, _) in &got {
        inner.last_digest_s.insert(lead.clone(), now);
    }
    inner.last_leads = got.iter().map(|(l, _)| l.clone()).collect();
    let mut digests: Vec<Digest> = Vec::new();
    for (lead, mut d) in got {
        if let Some(line) = cadence_feed::load_line(&digest_load(inner, &lead)) {
            d.lines.push(line);
        }
        digests.push(d);
    }
    inner.prev = inner.tree.clone();
    inner.ticks += 1;
    inner.digests_sent += digests.len() as u64;
    inner.last_beat_s = Some(now);
    inner.next_beat_s = if timer_alive(inner) {
        Some(now + inner.settings.cadence_s)
    } else {
        None
    };
    digests
}

/// The cadencer's scope (bundles mode: its parent's subtree, `me` its own id) as nodes, with
/// its load: the reads through the public verbs ([`crate::plan::tree_rows`]), and the
/// `status` of each lead, whose `inquiry_from` says an inquiry is open on it. `None` when the
/// scope could not be read, so the last tree stays. Steps (every read is a
/// call, fantastic#795): `next` gets it.
fn read_bundles(
    peers: Arc<dyn Peers>,
    me: String,
    task_registry: Option<String>,
    has_ai: crate::plan::HasAi,
    next: Then<Option<(Vec<Node>, Value)>>,
) -> Fut {
    let now = fantastic_ai::helpers::now_secs() as u64;
    let p = Arc::clone(&peers);
    crate::plan::tree_rows(
        peers,
        me,
        task_registry,
        has_ai,
        now,
        then(move |(rows, load): (Vec<Value>, Value)| async move {
            if rows.is_empty() {
                return next(None).await;
            }
            let nodes: Vec<Node> = rows.iter().filter_map(node_from).collect();
            let p2 = Arc::clone(&p);
            p.ask(
                "kernel",
                json!({"type": "reflect", "tree": "ids", "handler_modules": crate::tree::DIGEST_BUNDLES}),
                then(move |ids: Value| async move {
                    let leads = crate::tree::digest_leads(&ids);
                    let mut nodes = nodes;
                    for n in &mut nodes {
                        n.lead = leads.contains(&n.id);
                    }
                    // the leads (an open inquiry) and every agent that holds a task (a pass
                    // in flight, for the wakes)
                    let ask: std::collections::VecDeque<String> = nodes
                        .iter()
                        .filter(|n| n.lead || !n.task.is_empty())
                        .map(|n| n.id.clone())
                        .collect();
                    mark_inquiries(p2, ask, nodes, load, next).await;
                }),
            )
            .await;
        }),
    )
}

/// Ask each agent in `leads` for its `status`, one after the other, and mark its node: a
/// lead's when an inquiry is open on it, any one's when a pass is in flight; then hand the
/// nodes on.
fn mark_inquiries(
    peers: Arc<dyn Peers>,
    mut leads: std::collections::VecDeque<String>,
    mut nodes: Vec<Node>,
    load: Value,
    next: Then<Option<(Vec<Node>, Value)>>,
) -> Fut {
    Box::pin(async move {
        let Some(lead) = leads.pop_front() else {
            return next(Some((nodes, load))).await;
        };
        let p = Arc::clone(&peers);
        let to = lead.clone();
        peers
            .ask(
                &to,
                json!({"type": "status"}),
                then(move |st: Value| async move {
                    if let Some(n) = nodes.iter_mut().find(|n| n.id == lead) {
                        n.open_inquiry = n.lead
                            && st["inquiry_from"]
                                .as_array()
                                .is_some_and(|askers| !askers.is_empty());
                        // working on an inquiry is work: its lead reads it as busy (#115)
                        if n.open_inquiry && matches!(n.state.as_str(), "idle" | "done") {
                            n.state = "busy".into();
                        }
                        n.generating = st["generating"] == json!(true);
                        // only its own word counts: a status that errors or does not say
                        // it is a chat with a model
                        n.no_model = st["no_model"] == json!(true);
                    }
                    mark_inquiries(p, leads, nodes, load, next).await;
                }),
            )
            .await;
    })
}

/// The [`TICKED`] event of the beat just made.
fn ticked(inner: &Inner, sent: usize) -> Value {
    json!({"type": TICKED, "ticks": inner.ticks, "sent": sent, "delivery_errors": inner.delivery_errors})
}

/// Emit `ev` on the cadencer's own id, so every watcher of it follows. Nothing before the
/// first call told the cadencer its kernel and id.
async fn publish(shared: &Arc<Mutex<Inner>>, ev: Value) {
    let (kernel, me) = {
        let g = shared.lock().expect("cadencer state");
        (g.kernel.clone(), g.self_id.clone())
    };
    if let (Some(k), Some(me)) = (kernel, me) {
        k.emit(&me, ev).await;
    }
}

/// Send each digest to its target, one after the other; then `next`. A failed send is
/// counted, never fatal. The lock is not held across a call.
fn deliver(
    shared: Arc<Mutex<Inner>>,
    peers: Option<Arc<dyn Peers>>,
    mut digests: std::collections::VecDeque<Digest>,
    next: Then<()>,
) -> Fut {
    Box::pin(async move {
        let Some(d) = digests.pop_front() else {
            return next(()).await;
        };
        let text = d.lines.join("\n");
        let Some(p) = peers.clone() else {
            shared.lock().expect("cadencer state").delivery_errors += 1;
            return deliver(shared, peers, digests, next).await;
        };
        // a digest is the cadencer's own notice: it names the cadencer as its client
        let me = shared
            .lock()
            .expect("cadencer state")
            .self_id
            .as_ref()
            .map(|i| i.as_str().to_string());
        p.ask(
            &d.to,
            json!({"type": "send", "text": text.clone(), "client_id": me}),
            then(move |r: Value| async move {
                {
                    let mut g = shared.lock().expect("cadencer state");
                    if r.get("error").is_some() {
                        g.delivery_errors += 1;
                    } else {
                        let now = g.clock();
                        g.meter.record_digest(now, text.len() as u64);
                    }
                }
                deliver(shared, peers, digests, next).await;
            }),
        )
        .await;
    })
}

/// One timer beat: refresh the tree from the created agents, build the digests and send
/// them, then publish [`TICKED`]. Steps; `next` runs at the end.
fn beat_once(shared: Arc<Mutex<Inner>>, next: Then<()>) -> Fut {
    Box::pin(async move {
        let (peers, has_ai, bundles, me, task_registry) = {
            let g = shared.lock().expect("cadencer state");
            (
                g.peers.clone(),
                g.has_ai.clone(),
                g.bundles.clone(),
                g.self_id.as_ref().map(|i| i.as_str().to_string()),
                g.task_registry.clone(),
            )
        };
        let rest = {
            let shared = Arc::clone(&shared);
            move |read: Option<(Vec<Node>, Value)>| -> Fut {
                Box::pin(async move {
                    let (digests, peers) = {
                        let mut g = shared.lock().expect("cadencer state");
                        if let Some((tree, load)) = read {
                            g.tree = tree;
                            g.load = load;
                        }
                        // only the last row is ever read: the same tree again adds nothing
                        let moved = tree_changed(&g.tree, &g.prev);
                        let digests = beat(&mut g);
                        if moved && !digests.is_empty() {
                            if let (Some(store), Some(p)) = (g.store.clone(), g.peers.clone()) {
                                let row = digest_row(
                                    &g.prev,
                                    &g.last_leads,
                                    fantastic_ai::helpers::now_secs() as u64,
                                );
                                // the row goes on its own: no beat waits for the store
                                let rows = json!({"type": "append", "rows": [row]});
                                fantastic_kernel::spawn_inherit(p.ask(
                                    &store,
                                    rows,
                                    then(|_| async {}),
                                ));
                            }
                        }
                        (digests, g.peers.clone())
                    };
                    let sent = digests.len();
                    let sh = Arc::clone(&shared);
                    deliver(
                        shared,
                        peers,
                        digests.into(),
                        then(move |()| async move {
                            let ev = ticked(&sh.lock().expect("cadencer state"), sent);
                            publish(&sh, ev).await;
                            next(()).await;
                        }),
                    )
                    .await;
                })
            }
        };
        match (peers, has_ai, bundles) {
            (Some(p), Some(ai), Some(_)) => {
                let me = me.unwrap_or_default();
                read_bundles(p, me, task_registry, ai, Box::new(rest)).await
            }
            _ => rest(None).await,
        }
    })
}

/// Stop the old timer and, when enabled with a cadence, start a new one.
fn restart_timer(shared: &Arc<Mutex<Inner>>, inner: &mut Inner) {
    inner.timer_cfg = Some((inner.settings.enabled, inner.settings.cadence_s));
    if let Some(h) = inner.timer.take() {
        h.abort();
    }
    inner.next_beat_s = None;
    if !inner.settings.enabled || inner.settings.cadence_s == 0 {
        return;
    }
    let period = Duration::from_secs(inner.settings.cadence_s);
    let shared = Arc::clone(shared);
    // the timer is the cadencer's own: its calls are the cadencer's (the identity of the
    // handler that started it, carried by `spawn_inherit`). Each beat launches its calls
    // and goes on in their steps; the timer waits for nothing but the next tick.
    inner.timer = Some(fantastic_kernel::spawn_inherit(async move {
        let mut every = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
        loop {
            every.tick().await;
            beat_once(Arc::clone(&shared), then(|()| async {})).await;
        }
    }));
    let now = inner.clock();
    inner.next_beat_s = Some(now + inner.settings.cadence_s);
}

fn dispatch(shared: &Arc<Mutex<Inner>>, call: verbs::Call) -> Value {
    let mut inner = shared.lock().expect("cadencer state");
    match call {
        verbs::Call::Configure(_) => {
            restart_timer(shared, &mut inner);
            json!({})
        }
        verbs::Call::Tick(a) => {
            inner.tree = a.tree.into_iter().map(Node::from).collect();
            let digests = beat(&mut inner);
            json!({
                "digests": digests.iter().map(digest_json).collect::<Vec<_>>(),
                "sent": digests.len(),
            })
        }
        verbs::Call::Set(a) => {
            // who may `set` is the kernel's gate alone (grant model v9: the caller's lines)
            apply_set(&mut inner.settings, &a);
            let want = (inner.settings.enabled, inner.settings.cadence_s);
            if inner.timer_cfg != Some(want) {
                restart_timer(shared, &mut inner);
            }
            settings_json(&inner.settings)
        }
        verbs::Call::Status(_) => {
            let now = inner.clock();
            let meter = inner.meter.status(now);
            // The registry's load counts, plus the cadencer's own per-hour figures.
            let mut load = inner.load.as_object().cloned().unwrap_or_default();
            load.insert(
                "digest_bytes_per_hour".into(),
                meter["digest_bytes_per_hour"].clone(),
            );
            json!({
                "settings": settings_json(&inner.settings),
                "ticks": inner.ticks,
                "last_beat_s": inner.last_beat_s,
                "next_beat_s": inner.next_beat_s,
                "digests_sent": inner.digests_sent,
                "delivery_errors": inner.delivery_errors,
                "digest_bytes_per_hour": meter["digest_bytes_per_hour"],
                "load": load,
            })
        }
        verbs::Call::Reflect(_) | verbs::Call::Boot(_) => Value::Null,
    }
}

/// The cadencer bundle: one state (settings, tree, timer) per cadencer agent.
#[derive(Default)]
pub struct CadencerBundle {
    cadencers: Mutex<HashMap<AgentId, Arc<Mutex<Inner>>>>,
}

impl CadencerBundle {
    /// The state of the cadencer `id`, made at its first call.
    fn state_of(&self, id: &AgentId) -> Arc<Mutex<Inner>> {
        let mut all = self.cadencers.lock().expect("cadencers");
        Arc::clone(all.entry(id.clone()).or_default())
    }

    /// Boot: load the saved keys from the agent record, then restart the timer
    /// when it is enabled and has bundles.
    fn restore(shared: &Arc<Mutex<Inner>>, agent_id: &AgentId, kernel: &Arc<Kernel>) -> Value {
        let meta = kernel
            .resolve_target(agent_id.as_str())
            .map(|a| a.record().meta)
            .unwrap_or_default();
        json!({"loaded": boot_from_meta(shared, &meta)})
    }
}

/// Load the saved keys and restart the timer when it is enabled with bundles.
/// Returns true when the record had any of them.
fn boot_from_meta(shared: &Arc<Mutex<Inner>>, meta: &serde_json::Map<String, Value>) -> bool {
    let mut g = shared.lock().expect("cadencer state");
    let loaded = load_from_record(&mut g, meta);
    g.fresh = true;
    if g.settings.enabled && g.bundles.is_some() {
        restart_timer(shared, &mut g);
    }
    loaded
}

#[async_trait::async_trait]
impl Handler for CadencerBundle {
    type Call = verbs::Call;

    fn name(&self) -> &str {
        NAME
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
        let inner = self.state_of(agent_id);
        {
            let mut g = inner.lock().expect("cadencer state");
            g.peers = Some(Arc::new(KernelPeers(kernel.clone())));
            g.kernel = Some(kernel.clone());
            g.self_id = Some(agent_id.clone());
            let k = kernel.clone();
            g.has_ai = Some(Arc::new(move |b: &str| {
                crate::team_notice::is_chat(&k, Some(b))
            }));
        }
        match call {
            verbs::Call::Boot(_) => {
                {
                    let mut g = inner.lock().expect("cadencer state");
                    if g.notice.as_ref().is_none_or(|(_, h)| h.is_finished()) {
                        g.notice = Some(crate::team_notice::start(kernel, agent_id.as_str()));
                    }
                }
                let reply = Self::restore(&inner, agent_id, kernel);
                let store = inner.lock().expect("cadencer state").store.clone();
                if let Some(store) = store {
                    // the digest memory comes back as its own step: nothing waits for it
                    let shared = Arc::clone(&inner);
                    let p: Arc<dyn Peers> = Arc::new(KernelPeers(kernel.clone()));
                    let q =
                        json!({"type": "read", "kinds": ["digest"], "order": "desc", "limit": 1});
                    fantastic_kernel::spawn_inherit(p.ask(
                        &store,
                        q,
                        then(move |r: Value| async move {
                            let now = fantastic_ai::helpers::now_secs() as u64;
                            restore_digest(&mut shared.lock().expect("cadencer state"), &r, now);
                        }),
                    ));
                }
                Ok(Some(reply))
            }
            verbs::Call::Reflect(_) => Ok(Some(json!({
                "id": agent_id.as_str(),
                "sentence": MAN,
            }))),
            call => {
                let persists = matches!(call, verbs::Call::Configure(_) | verbs::Call::Set(_));
                let ticks = matches!(call, verbs::Call::Tick(_));
                let reply = dispatch(&inner, call);
                if persists && reply.get("error").is_none() {
                    // The lock is dropped before the record write.
                    let (patch, settings) = {
                        let g = inner.lock().expect("cadencer state");
                        (record_patch(&g), settings_json(&g.settings))
                    };
                    kernel.write_own(agent_id, patch, |_| async {}).await;
                    kernel
                        .emit(
                            agent_id,
                            json!({"type": SETTINGS_CHANGED, "settings": settings}),
                        )
                        .await;
                }
                if ticks {
                    let sent = reply["sent"].as_u64().unwrap_or(0) as usize;
                    let ev = ticked(&inner.lock().expect("cadencer state"), sent);
                    kernel.emit(agent_id, ev).await;
                }
                Ok(Some(reply))
            }
        }
    }

    /// The state, the timer and the team-notice tap go with the agent.
    async fn on_delete(&self, agent_id: &AgentId, kernel: &Arc<Kernel>) -> Result<(), BundleError> {
        let gone = self.cadencers.lock().expect("cadencers").remove(agent_id);
        if let Some(inner) = gone {
            let mut g = inner.lock().expect("cadencer state");
            if let Some(timer) = g.timer.take() {
                timer.abort();
            }
            if let Some((token, tap)) = g.notice.take() {
                kernel.remove_state_subscriber(token);
                tap.abort();
            }
        }
        Ok(())
    }
}

/// The descriptions of this crate's verb and record schemas, by key (#760).
pub(crate) static SCHEMA_TEXTS: fantastic_kernel::texts::Texts =
    fantastic_kernel::texts::Texts::new(include_str!("cadencer/res/schema.txt"));

#[cfg(test)]
mod tests {
    use super::*;

    /// The call a test names as JSON, through the agent's own entry, then answered.
    fn dispatch(shared: &Arc<Mutex<Inner>>, payload: &Value) -> Value {
        use fantastic_kernel::verbs::Parse;
        match <verbs::Call as Parse>::parse("cadencer", payload, &[]) {
            Err(refused) => refused,
            Ok(call) => super::dispatch(shared, call),
        }
    }

    /// A `set` a test names as JSON.
    fn apply_set(s: &mut Settings, p: &Value) {
        super::apply_set(s, &serde_json::from_value(p.clone()).expect("a set"));
    }

    fn n(id: &str, parent: Option<&str>, has_ai: bool, state: &str) -> Node {
        Node {
            id: id.into(),
            parent: parent.map(String::from),
            driver: String::new(),
            has_ai,
            state: state.into(),
            task: "t".into(),
            own_task: true,
            open_inquiry: false,
            time_on_task_s: 10,
            lead: false,
            generating: false,
            no_model: false,
            bundle: String::new(),
        }
    }

    /// root → A, B (sub-leads) → three workers each.
    fn two_by_three() -> Vec<Node> {
        let mut t = vec![
            n("root", None, true, "busy"),
            n("A", Some("root"), true, "busy"),
            n("B", Some("root"), true, "busy"),
        ];
        for lead in ["A", "B"] {
            for w in 1..=3 {
                t.push(n(&format!("{lead}{w}"), Some(lead), true, "busy"));
            }
        }
        t
    }

    fn digest_for<'a>(ds: &'a [Digest], to: &str) -> Option<&'a Digest> {
        ds.iter().find(|d| d.to == to)
    }

    /// A digest says only what was read: nothing measures a cost, a cache share, new results or
    /// the tasks done in an hour, so no line names one.
    #[test]
    fn a_digest_names_no_figure_that_nothing_measures() {
        let tree = json!({"id": "g", "children": [
            {"id": "w", "children": []}, {"id": "s", "children": [{"id": "s1", "children": []}]}]});
        let tasks = json!({"tasks": [{"id": "t1", "holder": "w", "status": "running", "history": [{"at": 5.0}]}]});
        let rows = crate::plan::rows(&tree, &tasks, 15, &|_: &str| true);
        let mut i = Inner {
            tree: rows.iter().filter_map(node_from).collect(),
            load: crate::plan::load(&rows, &tasks),
            ..Inner::default()
        };
        assert_eq!(
            digest_for(&beat(&mut i), "g").unwrap().lines,
            [
                "w: busy · t1 · 10s on task",
                "s: 2 agents (2 idle)",
                "load: busy 1 idle 1 · held 1 done 0 blocked 0 queued 0",
            ]
        );
    }

    /// The lines of a digest are the resource file's (#760) and read as they did when the code
    /// built them: a member, a rollup that counts each state, the heartbeat, the wake, the load.
    #[test]
    fn the_digest_lines_read_as_before_from_their_resource_file() {
        let mut t = two_by_three();
        t[3].state = "idle".into();
        t[3].task = String::new();
        t[3].time_on_task_s = 0;
        t[4].task = "T7".into();
        t[4].time_on_task_s = 12;
        assert_eq!(node_line(&t[4]), "A2: busy · T7 · 12s on task");
        assert_eq!(node_line(&t[3]), "A1: idle ·  · 0s on task");
        let group: Vec<&Node> = t.iter().filter(|n| n.id.starts_with('A')).collect();
        assert_eq!(rollup_line("A", &group), "A: 4 agents (3 busy, 1 idle)");
        assert_eq!(wake_line("T7"), "wake: you hold T7, continue");
        let load = json!({"workers": {"busy": 3, "idle": 1},
            "tasks": {"held": 2, "done": 5, "blocked": 1, "queued": 4}});
        assert_eq!(
            cadence_feed::load_line(&load).as_deref(),
            Some("load: busy 3 idle 1 · held 2 done 5 blocked 1 queued 4")
        );
    }

    #[test]
    fn root_gets_one_rollup_line_per_sublead() {
        let t = two_by_three();
        let ds = build(&t, &[], &Settings::default());
        let root = digest_for(&ds, "root").expect("root digest");
        assert_eq!(root.lines.len(), 2);
        assert!(root.lines[0].starts_with("A:") && root.lines[0].contains("4 agents"));
        assert!(root.lines[1].starts_with("B:") && root.lines[1].contains("4 agents"));
    }

    #[test]
    fn sublead_gets_one_line_per_worker() {
        let t = two_by_three();
        let ds = build(&t, &[], &Settings::default());
        assert_eq!(digest_for(&ds, "A").unwrap().lines.len(), 3);
        assert_eq!(digest_for(&ds, "B").unwrap().lines.len(), 3);
    }

    /// Team #515: how long a worker holds its task adds nothing to a digest.
    #[test]
    fn a_worker_that_does_not_change_adds_no_line_however_long_it_holds_its_task() {
        let prev = two_by_three();
        for held in [299, 300, 100_000] {
            let mut t = prev.clone();
            t[3].time_on_task_s = held;
            assert!(build(&t, &prev, &Settings::default()).is_empty(), "{held}s");
        }
    }

    #[test]
    fn live_set_takes_effect_next_tick() {
        let mut bundle = Inner::default();
        let t = two_by_three();
        assert!(build(&t, &t, &bundle.settings).is_empty());
        apply_set(
            &mut bundle.settings,
            &json!({"quiet": false, "cadence": 30}),
        );
        assert_eq!(bundle.settings.cadence_s, 30);
        let ds = build(&t, &t, &bundle.settings);
        assert_eq!(digest_for(&ds, "A").unwrap().lines.len(), 3);
    }

    #[test]
    fn quiet_mode_sends_nothing_without_change() {
        let t = two_by_three();
        let ds = build(&t, &t, &Settings::default());
        assert!(ds.is_empty());
    }

    #[test]
    fn lead_without_ai_or_driver_gets_no_digest() {
        let mut t = two_by_three();
        t[1].has_ai = false; // A has no AI and no driver: nobody reads a digest for it
        let ds = build(&t, &[], &Settings::default());
        assert!(digest_for(&ds, "A").is_none());
        assert_eq!(ds.len(), 2, "the other leads keep theirs: {ds:?}");
        t[1].driver = "drv".into(); // with a driver, the driver reads it
        let ds = build(&t, &[], &Settings::default());
        assert_eq!(digest_for(&ds, "drv").unwrap().lines.len(), 3);
    }

    #[test]
    fn register_team_registers_cadencer() {
        let mut reg = fantastic_kernel::BundleRegistry::new();
        crate::register_team(&mut reg);
        let names: Vec<&str> = reg.catalog().map(|(n, _)| n).collect();
        assert!(names.contains(&HANDLER_MODULE));
    }

    /// The nodes of group `g1` (driver `d1`) with the members `(id, state, task, seconds on it)`.
    fn group_nodes(members: &[(&str, &str, &str, u64)]) -> Vec<Node> {
        let mut rows = vec![
            json!({"id": "g1", "parent": null, "has_ai": true, "driver": "d1", "state": "group"}),
        ];
        for (id, state, task, held) in members {
            rows.push(json!({"id": id, "parent": "g1", "has_ai": true, "state": state, "task": task, "time_on_task_s": held}));
        }
        rows.iter().filter_map(node_from).collect()
    }

    // ---- what the cadencer publishes (one model, many view-models) ----

    /// Every payload a watcher of the cadencer got that is one of its events.
    fn published(rx: &mut fantastic_kernel::inbox::InboxReceiver) -> Vec<Value> {
        let mut out = Vec::new();
        while let Some(item) = rx.try_recv() {
            let t = &item.payload["type"];
            if t == SETTINGS_CHANGED || t == TICKED {
                out.push((*item.payload).clone());
            }
        }
        out
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_set_and_a_tick_publish_their_events_on_the_cadencer_and_a_read_nothing() {
        use fantastic_kernel::bootstrap::DEFAULT_ROOT_ID;
        use fantastic_kernel::Item;
        let dir = tempfile::tempdir().unwrap();
        let kernel =
            crate::test_boot::boot_at(dir.path(), crate::test_boot::Seed::Stock, &[], None).await;
        let made = fantastic_kernel::test_support::send_settled(
            &kernel,
            vec![Item::new(
                DEFAULT_ROOT_ID,
                json!({"type": "create_agent", "parent_id": DEFAULT_ROOT_ID, "id": "cad",
                       "handler_module": HANDLER_MODULE}),
            )],
        )
        .await
        .remove(0)
        .result;
        assert!(made.get("error").is_none(), "{made}");
        let w = AgentId::from("_t_view");
        let mut rx = kernel.ensure_inbox(&w);
        assert!(
            fantastic_kernel::send::as_operator(kernel.watch(&AgentId::from("cad"), w))
                .await
                .is_none()
        );
        let ask = |p: Value| {
            let k = kernel.kernel();
            async move {
                fantastic_kernel::test_support::send_settled(&k, vec![Item::new("cad", p)])
                    .await
                    .remove(0)
                    .result
            }
        };
        let set = ask(json!({"type": "set", "quiet": true})).await;
        assert!(set.get("error").is_none(), "{set}");
        let got = published(&mut rx);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0]["type"], SETTINGS_CHANGED);
        assert_eq!(got[0]["settings"]["quiet"], true, "{got:?}");
        let ticks = ask(json!({"type": "status"})).await["ticks"]
            .as_u64()
            .unwrap();
        ask(json!({"type": "tick", "tree": []})).await;
        assert_eq!(
            published(&mut rx),
            vec![json!({"type": TICKED, "ticks": ticks + 1, "sent": 0, "delivery_errors": 0})]
        );
        // a read publishes nothing
        ask(json!({"type": "status"})).await;
        assert_eq!(published(&mut rx), Vec::<Value>::new());
        // a refused set publishes nothing
        let refused = fantastic_kernel::test_support::as_agent(
            "stranger",
            ask(json!({"type": "set", "quiet": false})),
        )
        .await;
        assert!(refused.get("error").is_some(), "{refused}");
        assert_eq!(published(&mut rx), Vec::<Value>::new());
        // the timer's own beat publishes `ticked` too, once its digests went out
        ask(json!({"type": "set", "enabled": true, "cadence": 1})).await;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        let mut beats = 0;
        while beats == 0 {
            let left = deadline
                .checked_duration_since(tokio::time::Instant::now())
                .expect("no timer beat published within 10 s");
            let item = tokio::time::timeout(left, rx.recv())
                .await
                .expect("no timer beat published within 10 s")
                .expect("inbox open");
            if item.payload["type"] == TICKED {
                beats += 1;
            }
        }
        ask(json!({"type": "set", "enabled": false})).await;
        kernel.stop().await;
    }

    /// Two cadencers in one kernel: each keeps its own settings and its own timer, and the
    /// first beats on when the second is set, asked and deleted.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_second_cadencer_leaves_the_first_its_settings_and_its_timer() {
        use fantastic_kernel::bootstrap::DEFAULT_ROOT_ID;
        use fantastic_kernel::Item;
        let dir = tempfile::tempdir().unwrap();
        let kernel =
            crate::test_boot::boot_at(dir.path(), crate::test_boot::Seed::Stock, &[], None).await;
        let ask = |to: &'static str, p: Value| {
            let k = kernel.kernel();
            async move {
                let r = fantastic_kernel::test_support::send_settled(&k, vec![Item::new(to, p)])
                    .await
                    .remove(0)
                    .result;
                assert!(r.get("error").is_none(), "{to}: {r}");
                r
            }
        };
        let make = |id: &str, parent: &str, module: &str| json!({"type": "create_agent", "id": id, "parent_id": parent, "handler_module": module});
        ask(
            DEFAULT_ROOT_ID,
            make("cad", DEFAULT_ROOT_ID, HANDLER_MODULE),
        )
        .await;
        ask("cad", json!({"type": "set", "cadence": 1})).await;
        ask(
            DEFAULT_ROOT_ID,
            make("sub", DEFAULT_ROOT_ID, "ram_store.tools"),
        )
        .await;
        ask(DEFAULT_ROOT_ID, make("cad2", "sub", HANDLER_MODULE)).await;
        ask(
            "cad2",
            json!({"type": "set", "cadence": 500, "quiet": false}),
        )
        .await;
        let first = ask("cad", json!({"type": "status"})).await;
        assert_eq!(
            first["settings"],
            json!({"enabled": true, "cadence": 1, "quiet": true})
        );
        let second = ask("cad2", json!({"type": "status"})).await;
        assert_eq!(
            second["settings"],
            json!({"enabled": true, "cadence": 500, "quiet": false})
        );
        let w = AgentId::from("_t_beats");
        let mut rx = kernel.ensure_inbox(&w);
        fantastic_kernel::send::as_operator(kernel.watch(&AgentId::from("cad"), w)).await;
        let mut beat = async || {
            tokio::time::timeout(Duration::from_secs(10), async {
                while rx.recv().await.expect("inbox open").payload["type"] != TICKED {}
            })
            .await
            .expect("the first cadencer beats on");
        };
        beat().await;
        // the second one's own beats: it ticks each second when it is deleted
        ask("cad2", json!({"type": "set", "cadence": 1})).await;
        let w2 = AgentId::from("_t_beats_2");
        let mut rx2 = kernel.ensure_inbox(&w2);
        let hear = |w: AgentId| {
            let k = kernel.kernel();
            async move {
                fantastic_kernel::send::as_operator(k.watch(&AgentId::from("cad2"), w)).await
            }
        };
        hear(w2.clone()).await;
        let mut second = async |within: u64| {
            tokio::time::timeout(Duration::from_secs(within), async {
                while rx2.recv().await.expect("inbox open").payload["type"] != TICKED {}
            })
            .await
            .is_ok()
        };
        assert!(second(10).await, "the second cadencer beats");
        ask(
            DEFAULT_ROOT_ID,
            json!({"type": "delete_agent", "id": "cad2"}),
        )
        .await;
        beat().await;
        beat().await;
        // made again under the same id: nothing of the deleted one is left, its timer included
        ask(DEFAULT_ROOT_ID, make("cad2", "sub", HANDLER_MODULE)).await;
        let again = ask("cad2", json!({"type": "status"})).await;
        assert_eq!(again["settings"], settings_json(&Settings::default()));
        hear(w2).await;
        assert!(!second(3).await, "the deleted cadencer's timer beats on");
        kernel.stop().await;
    }

    #[tokio::test]
    async fn cadencer_delivers_a_group_digest_to_its_driver() {
        let prev = group_nodes(&[("w1", "idle", "", 0), ("w2", "idle", "", 0)]);
        let tree = group_nodes(&[("w1", "busy", "", 0), ("w2", "idle", "", 0)]);
        let digests = build(&tree, &prev, &Settings::default());
        let (sent, peers) = fake(false);
        crate::peers::run(|n| deliver(shared(), Some(peers), digests.into(), n)).await;
        let got = sent.lock().unwrap().clone();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, "d1");
        assert!(got[0].1.contains("w1"));
        assert!(!got[0].1.contains("w2"));
    }

    #[test]
    fn digests_follow_real_work() {
        let s = Settings::default();
        let first = group_nodes(&[("w1", "busy", "build", 5)]);
        // The worker's newest row did not move and its task is the same: nothing to say.
        let unmoved = group_nodes(&[("w1", "busy", "build", 15)]);
        assert!(build(&unmoved, &first, &s).is_empty());
        // The worker moved on to new work: a changed line goes to the driver.
        let moved = group_nodes(&[("w1", "busy", "test", 2)]);
        let ds = build(&moved, &first, &s);
        assert_eq!(ds.len(), 1);
        assert_eq!(ds[0].to, "d1");
        assert!(ds[0].lines[0].contains("w1") && ds[0].lines[0].contains("test"));
    }

    // ---- dispatch, timer and status tests ----

    fn shared() -> Arc<Mutex<Inner>> {
        Arc::new(Mutex::new(Inner::default()))
    }

    fn status(b: &Arc<Mutex<Inner>>) -> Value {
        dispatch(b, &json!({"type": "status"}))
    }

    /// Advance paused time by `secs`, then one more ms so timer tasks due at
    /// the boundary have run.
    async fn run_for(secs: u64) {
        tokio::time::sleep(Duration::from_secs(secs)).await;
        tokio::time::sleep(Duration::from_millis(1)).await;
    }

    fn tick_with(held: u64, a1_task: &str) -> Value {
        json!({"type": "tick", "tree": [
            {"id": "root", "has_ai": true, "state": "busy", "task": "x"},
            {"id": "A", "parent": "root", "has_ai": true, "state": "busy", "task": "x"},
            {"id": "A1", "parent": "A", "has_ai": true, "state": "busy", "task": a1_task, "time_on_task_s": held}
        ]})
    }

    fn lines_for(reply: &Value, to: &str) -> Vec<String> {
        reply["digests"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|d| d["to"] == to)
            .flat_map(|d| d["lines"].as_array().cloned().unwrap_or_default())
            .map(|l| l.as_str().unwrap_or("").to_string())
            .collect()
    }

    #[tokio::test(start_paused = true)]
    async fn cadencer_ticks_on_its_own_timer() {
        let b = shared();
        dispatch(&b, &json!({"type": "set", "cadence": 60}));
        run_for(180).await;
        assert_eq!(status(&b)["ticks"], 3);
    }

    #[tokio::test(start_paused = true)]
    async fn cadencer_off_runs_no_timer() {
        let b = shared();
        dispatch(&b, &json!({"type": "set", "enabled": false}));
        run_for(600).await;
        let s = status(&b);
        assert_eq!(s["ticks"], 0);
        assert!(s["next_beat_s"].is_null());
    }

    #[tokio::test(start_paused = true)]
    async fn parent_driver_sets_child_cadence_live() {
        let b = shared();
        dispatch(&b, &json!({"type": "configure"}));
        dispatch(&b, &json!({"type": "set", "cadence": 60}));
        run_for(30).await;
        let before = status(&b)["ticks"].as_u64().unwrap();
        dispatch(&b, &json!({"type": "set", "cadence": 10}));
        run_for(30).await;
        assert_eq!(status(&b)["ticks"].as_u64().unwrap(), before + 3);
    }

    #[test]
    fn a_worker_is_shown_when_it_changes_and_not_while_it_stays_as_it_is() {
        let b = shared();
        assert_eq!(lines_for(&dispatch(&b, &tick_with(400, "x")), "A").len(), 1);
        for held in [460, 100_000] {
            assert!(lines_for(&dispatch(&b, &tick_with(held, "x")), "A").is_empty());
        }
        assert_eq!(lines_for(&dispatch(&b, &tick_with(0, "y")), "A").len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn status_reports_last_and_next_beat_and_digests_sent() {
        let b = shared();
        dispatch(&b, &json!({"type": "set", "cadence": 60}));
        let first = dispatch(&b, &tick_with(0, "x"));
        let n1 = first["digests"].as_array().unwrap().len() as u64;
        run_for(60).await;
        let s = status(&b);
        assert_eq!(s["ticks"], 2);
        assert_eq!(s["digests_sent"].as_u64().unwrap(), n1);
        assert_eq!(
            s["next_beat_s"].as_u64().unwrap() - s["last_beat_s"].as_u64().unwrap(),
            60
        );
    }

    struct FakePeers {
        sent: Arc<Mutex<Vec<(String, String)>>>,
        fail: bool,
    }

    impl FakePeers {
        fn answer(&self, to: &str, p: Value) -> Value {
            if self.fail {
                return json!({"error": "down"});
            }
            let text = p["text"].as_str().unwrap_or("").to_string();
            self.sent.lock().unwrap().push((to.to_string(), text));
            json!({"ok": true})
        }
    }

    impl Peers for FakePeers {
        fn ask(&self, to: &str, p: Value, next: Then<Value>) -> Fut {
            next(self.answer(to, p))
        }
    }

    type Sent = Arc<Mutex<Vec<(String, String)>>>;

    fn fake(fail: bool) -> (Sent, Arc<dyn Peers>) {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let peers: Arc<dyn Peers> = Arc::new(FakePeers {
            sent: sent.clone(),
            fail,
        });
        (sent, peers)
    }

    #[tokio::test]
    async fn a_beat_sends_each_digest_to_its_driver() {
        let (sent, peers) = fake(false);
        let tree = vec![
            n("g1", None, true, "busy"),
            n("w1", Some("g1"), true, "busy"),
        ];
        let digests = build(&tree, &[], &Settings::default());
        crate::peers::run(|n| deliver(shared(), Some(peers), digests.into(), n)).await;
        let got = sent.lock().unwrap().clone();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, "g1");
        assert!(got[0].1.contains("w1"));
    }

    #[tokio::test]
    async fn a_beat_with_nothing_changed_sends_nothing() {
        let (sent, peers) = fake(false);
        let tree = vec![
            n("g1", None, true, "busy"),
            n("w1", Some("g1"), true, "busy"),
        ];
        let digests = build(&tree, &tree, &Settings::default());
        crate::peers::run(|n| deliver(shared(), Some(peers), digests.into(), n)).await;
        assert!(sent.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_failed_delivery_is_counted_not_fatal() {
        let (_sent, peers) = fake(true);
        let b = shared();
        let digests = vec![Digest {
            to: "g1".into(),
            lines: vec!["w1: busy".into()],
        }];
        crate::peers::run(|n| deliver(Arc::clone(&b), Some(peers), digests.into(), n)).await;
        assert_eq!(status(&b)["delivery_errors"], 1);
        let next = dispatch(&b, &tick_with(0, "x"));
        assert!(next["sent"].is_number());
        assert_eq!(status(&b)["ticks"], 1);
    }

    #[tokio::test]
    async fn status_shows_digest_bytes_per_hour() {
        let (_sent, peers) = fake(false);
        let b = shared();
        let digests = vec![
            Digest {
                to: "g1".into(),
                lines: vec!["a: x".into()],
            },
            Digest {
                to: "g2".into(),
                lines: vec!["b: yy".into()],
            },
        ];
        let want: u64 = digests
            .iter()
            .map(|d| d.lines.join("\n").len() as u64)
            .sum();
        crate::peers::run(|n| deliver(Arc::clone(&b), Some(peers), digests.into(), n)).await;
        assert_eq!(status(&b)["digest_bytes_per_hour"].as_u64().unwrap(), want);
    }

    #[tokio::test(start_paused = true)]
    async fn a_set_that_keeps_the_cadence_keeps_the_phase() {
        let b = shared();
        dispatch(&b, &json!({"type": "set", "cadence": 60}));
        run_for(90).await;
        let before = status(&b)["next_beat_s"].clone();
        dispatch(&b, &json!({"type": "set", "quiet": false}));
        assert_eq!(status(&b)["next_beat_s"], before);
    }

    #[test]
    fn record_patch_and_load_roundtrip() {
        let mut a = Inner::default();
        apply_set(&mut a.settings, &json!({"quiet": false, "cadence": 5}));
        let patch = record_patch(&a);
        let mut b = Inner::default();
        assert!(load_from_record(&mut b, &patch));
        assert!(!patch.contains_key("parent"));
        assert!(!b.settings.quiet);
        assert_eq!(b.settings.cadence_s, 5);
        assert_eq!(b.settings, a.settings);
    }

    #[test]
    fn empty_record_loads_nothing() {
        let mut b = Inner::default();
        assert!(!load_from_record(&mut b, &serde_json::Map::new()));
        assert_eq!(b.settings, Settings::default());
    }

    #[tokio::test(start_paused = true)]
    async fn boot_from_record_restarts_timer() {
        let b = shared();
        let mut meta = serde_json::Map::new();
        meta.insert("enabled".into(), json!(true));
        meta.insert("cadence".into(), json!(5));
        meta.insert("bundles".into(), json!("bundles"));
        assert!(boot_from_meta(&b, &meta));
        assert!(!status(&b)["next_beat_s"].is_null());
    }

    #[tokio::test(start_paused = true)]
    async fn boot_with_no_saved_keys_starts_no_timer() {
        let b = shared();
        assert!(!boot_from_meta(&b, &serde_json::Map::new()));
        run_for(600).await;
        let s = status(&b);
        assert!(s["next_beat_s"].is_null());
        assert_eq!(s["ticks"], 0);
    }

    /// The load object of a registry with `done` tasks done and `pending` queued.
    fn plan_load(done: usize, pending: usize) -> Value {
        json!({
            "workers": {"busy": 1, "idle": 0},
            "tasks": {"held": 0, "done": done, "blocked": 0, "queued": pending},
        })
    }

    /// The group's driver model, scripted: it records each digest it is sent and
    /// answers with the reply it was given.
    struct ScriptedDriver {
        reply: String,
        seen: Mutex<Vec<String>>,
        answered: Mutex<Vec<String>>,
    }

    impl ScriptedDriver {
        fn answer(&self, to: &str, p: Value) -> Value {
            match p["type"].as_str().unwrap_or("") {
                "send" if to == "d1" => {
                    self.seen
                        .lock()
                        .unwrap()
                        .push(p["text"].as_str().unwrap_or("").to_string());
                    self.answered.lock().unwrap().push(self.reply.clone());
                    json!({"ok": true, "reply": self.reply})
                }
                _ => json!({"error": "unexpected"}),
            }
        }
    }

    impl Peers for ScriptedDriver {
        fn ask(&self, to: &str, p: Value, next: Then<Value>) -> Fut {
            next(self.answer(to, p))
        }
    }

    /// One real beat over a fixed tree and load: `beat`, then `deliver`.
    async fn beat_and_deliver(
        load: Value,
        reply: &str,
    ) -> (Arc<ScriptedDriver>, Arc<Mutex<Inner>>) {
        let driver = Arc::new(ScriptedDriver {
            reply: reply.into(),
            seen: Mutex::new(Vec::new()),
            answered: Mutex::new(Vec::new()),
        });
        let peers: Arc<dyn Peers> = driver.clone();
        let b = shared();
        let tree: Vec<Node> = [
            json!({"id": "g1", "parent": null, "has_ai": true, "driver": "d1", "state": "busy", "task": "x"}),
            json!({"id": "w1", "parent": "g1", "has_ai": true, "state": "busy", "task": "build"}),
        ]
        .iter()
        .filter_map(node_from)
        .collect();
        let digests = {
            let mut g = b.lock().unwrap();
            g.tree = tree;
            g.load = load;
            beat(&mut g)
        };
        crate::peers::run(|n| deliver(Arc::clone(&b), Some(peers), digests.into(), n)).await;
        (driver, b)
    }

    #[tokio::test(start_paused = true)]
    async fn scripted_driver_receives_the_beat_digest_via_deliver() {
        // A fixed list: 12 done, 17 queued.
        let (fixed, fb) = beat_and_deliver(plan_load(12, 17), "12 / 29 done").await;
        let seen = fixed.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 1, "one digest to the driver");
        assert!(seen[0].contains("queued 17"), "{}", seen[0]);
        assert!(seen[0].contains("done 12"), "{}", seen[0]);
        assert_eq!(fixed.answered.lock().unwrap().as_slice(), ["12 / 29 done"]);
        assert_eq!(status(&fb)["delivery_errors"], 0);

        // A refilling queue: 5 queued, no fixed total.
        let (queue, qb) = beat_and_deliver(plan_load(12, 5), "load: 5 queued").await;
        let seen = queue.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 1, "one digest to the driver");
        assert!(seen[0].contains("queued 5"), "{}", seen[0]);
        assert_eq!(
            queue.answered.lock().unwrap().as_slice(),
            ["load: 5 queued"]
        );
        assert_eq!(status(&qb)["delivery_errors"], 0);
    }

    /// A lead `A` (driver `drv`) with two members; nothing counts as changed.
    fn quiet_inner(states: [&str; 2], tasks: [&str; 2], queued: u64) -> Inner {
        let mut a = n("A", None, true, "busy");
        a.driver = "drv".into();
        let mut m1 = n("A1", Some("A"), true, states[0]);
        m1.task = tasks[0].into();
        let mut m2 = n("A2", Some("A"), true, states[1]);
        m2.task = tasks[1].into();
        let mut i = Inner::default();
        i.tree = vec![a, m1, m2];
        i.prev = i.tree.clone();
        i.load = json!({"tasks": {"queued": queued}});
        i
    }

    fn to_a(ds: &[Digest]) -> Vec<&Digest> {
        ds.iter().filter(|d| d.to == "drv").collect()
    }

    #[test]
    fn quiet_mode_still_sends_a_heartbeat_when_members_are_idle() {
        let mut i = quiet_inner(["idle", "idle"], ["", ""], 4);
        let sent: Vec<usize> = (1..=6).map(|_| to_a(&beat(&mut i)).len()).collect();
        assert_eq!(sent, [0, 0, 1, 0, 0, 1]);
        // Beat 7, 8, 9: the third one carries the line.
        i.quiet_beats.clear();
        for _ in 0..2 {
            assert!(beat(&mut i).is_empty());
        }
        let ds = beat(&mut i);
        let a = to_a(&ds);
        assert_eq!(a.len(), 1);
        assert!(a[0].lines[0].starts_with("heartbeat"), "{:?}", a[0].lines);
        assert!(a[0].lines[0].contains("2 idle") && a[0].lines[0].contains("4 queued"));
    }

    #[test]
    fn heartbeat_not_sent_without_queued_work() {
        let mut i = quiet_inner(["idle", "idle"], ["", ""], 0);
        for _ in 0..6 {
            assert!(beat(&mut i).is_empty());
        }
    }

    #[test]
    fn heartbeat_not_sent_when_no_member_is_idle() {
        let mut i = quiet_inner(["busy", "busy"], ["t", "t"], 4);
        for _ in 0..6 {
            assert!(beat(&mut i).is_empty());
        }
        // An idle member that still holds a task is not idle either.
        let mut i = quiet_inner(["idle", "idle"], ["t", "t"], 4);
        for _ in 0..6 {
            assert!(beat(&mut i).is_empty());
        }
    }

    #[test]
    fn heartbeat_counts_no_tool_as_an_idle_worker() {
        // every worker busy, two tools beside them: no worker is idle
        let mut i = quiet_inner(["busy", "busy"], ["t", "t"], 4);
        for id in ["github", "tasks"] {
            i.tree.push(tool(id, "A"));
        }
        i.prev = i.tree.clone();
        for _ in 0..HEARTBEAT_EVERY {
            assert!(beat(&mut i).is_empty());
        }
    }

    #[test]
    fn heartbeat_counter_resets_after_a_regular_digest() {
        let mut i = quiet_inner(["idle", "idle"], ["", ""], 4);
        assert!(beat(&mut i).is_empty());
        assert!(beat(&mut i).is_empty());
        // A change: the regular digest goes out, the counter restarts.
        i.tree[1].state = "busy".into();
        i.tree[1].task = "t".into();
        let ds = beat(&mut i);
        assert_eq!(to_a(&ds).len(), 1);
        assert!(!ds[0].lines[0].starts_with("heartbeat"));
        assert!(beat(&mut i).is_empty());
        assert!(beat(&mut i).is_empty());
        let ds = beat(&mut i);
        assert_eq!(to_a(&ds).len(), 1);
        assert!(ds[0].lines[0].starts_with("heartbeat"));
    }

    /// A cadencer node `id` under `parent`.
    fn cadencer_node(id: &str, parent: &str) -> Node {
        let mut c = n(id, Some(parent), true, "idle");
        c.task = String::new();
        c.bundle = HANDLER_MODULE.into();
        c
    }

    /// [`quiet_inner`] one level down: a root `R` above the lead `A`, and `A` with a
    /// cadencer child of its own when `nested`.
    fn under_root(mut i: Inner, nested: bool) -> Inner {
        let mut r = n("R", None, true, "busy");
        r.driver = "drvR".into();
        r.task = String::new();
        i.tree[0].parent = Some("R".into());
        i.tree.insert(0, r);
        if nested {
            i.tree.push(cadencer_node("cadA", "A"));
        }
        i.prev = i.tree.clone();
        i
    }

    #[test]
    fn heartbeat_skips_a_nested_cadencers_scope() {
        let mut i = under_root(quiet_inner(["idle", "idle"], ["", ""], 4), true);
        for _ in 0..6 {
            assert!(to_a(&beat(&mut i)).is_empty(), "A's own cadencer sends it");
        }
        // without the nested cadencer this one sends A its heartbeat
        let mut i = under_root(quiet_inner(["idle", "idle"], ["", ""], 4), false);
        let sent: usize = (0..HEARTBEAT_EVERY)
            .map(|_| to_a(&beat(&mut i)).len())
            .sum();
        assert_eq!(sent, 1);
    }

    #[test]
    fn heartbeat_is_not_sent_when_quiet_is_off() {
        let mut i = quiet_inner(["idle", "idle"], ["", ""], 4);
        i.settings.quiet = false;
        // Not quiet: every beat sends the full lines, and no line is a heartbeat.
        for _ in 0..4 {
            let ds = beat(&mut i);
            assert!(ds.iter().all(|d| !d.lines[0].starts_with("heartbeat")));
        }
    }

    /// Team #491: a lead with a cadencer child of its own is that cadencer's scope. The outer
    /// one sends it no digest, while its own lead still reads it as one rollup line.
    #[test]
    fn a_nested_cadencer_takes_its_subtree_and_the_outer_keeps_the_rollup_line() {
        let mut t = under_root(quiet_inner(["busy", "busy"], ["t", "t"], 0), true).tree;
        let mut b = n("B", Some("R"), true, "busy");
        b.driver = "drvB".into();
        t.push(b);
        t.push(n("B1", Some("B"), true, "busy"));
        let skip = nested(&t, Some("me"));
        assert_eq!(
            skip,
            ["A", "A1", "A2", "cadA"]
                .map(String::from)
                .into_iter()
                .collect()
        );
        let ds = build_with(&t, &[], &Settings::default(), &skip);
        assert!(ds.iter().all(|(l, _)| l != "A"), "{ds:?}");
        let root = &ds.iter().find(|(l, _)| l == "R").expect("R's digest").1;
        assert!(
            root.lines.iter().any(|l| l.starts_with("A: 4 agents")),
            "A as one rollup line: {:?}",
            root.lines
        );
        assert!(ds.iter().any(|(l, _)| l == "B"), "B is still this one's");
        // with no nested cadencer the outer one digests A too
        let plain = under_root(quiet_inner(["busy", "busy"], ["t", "t"], 0), false).tree;
        let ds = build_with(
            &plain,
            &[],
            &Settings::default(),
            &nested(&plain, Some("me")),
        );
        assert!(ds.iter().any(|(l, _)| l == "A"));
    }

    /// Owner on team #491: each digest's load line counts the agents with an AI among THAT
    /// digest's own rows, not the whole scope: `pl`'s digest counts its two workers (idle 2),
    /// the lead's its one AI member `pl` (a key store beside it is no worker).
    #[test]
    fn each_digests_load_line_counts_its_own_ai_members() {
        let mut r = n("R", None, true, "busy");
        r.driver = "drvR".into();
        let mut keys = n("keys", Some("R"), false, "idle");
        keys.task = String::new();
        let mut pl = n("pl", Some("R"), true, "idle");
        pl.task = String::new();
        let mut tree = vec![r, keys, pl];
        for w in ["w1", "w2"] {
            let mut x = n(w, Some("pl"), true, "idle");
            x.task = String::new();
            tree.push(x);
        }
        let mut i = Inner {
            tree,
            load: json!({"tasks": {"queued": 0}, "workers": {"busy": 0, "idle": 5}}),
            ..Inner::default()
        };
        let ds = beat(&mut i);
        let line = |to: &str| {
            ds.iter()
                .find(|d| d.to == to)
                .and_then(|d| d.lines.iter().find(|l| l.starts_with("load: ")).cloned())
                .unwrap_or_else(|| panic!("no load line to {to}: {ds:?}"))
        };
        assert!(
            line("pl").starts_with("load: busy 0 idle 2 · held 0"),
            "{}",
            line("pl")
        );
        assert!(
            line("drvR").starts_with("load: busy 0 idle 1 · held 0"),
            "{}",
            line("drvR")
        );
    }

    /// A cadencer beside this one, under the same scope root, and this one itself take
    /// nothing from the scope.
    #[test]
    fn a_cadencer_beside_this_one_or_itself_takes_nothing() {
        let mut t = under_root(quiet_inner(["busy", "busy"], ["t", "t"], 0), false).tree;
        t.push(cadencer_node("other", "R"));
        t.push(cadencer_node("me", "A"));
        assert!(nested(&t, Some("me")).is_empty());
    }

    /// Team #491: `set` changes the cadencer's own settings only; it names no lead.
    #[tokio::test(start_paused = true)]
    async fn set_changes_the_cadencers_own_settings_only() {
        let b = shared();
        let refused = dispatch(&b, &json!({"type": "set", "lead": "g", "on": false}));
        assert!(refused.get("error").is_some(), "{refused}");
        let reply = dispatch(&b, &json!({"type": "set", "quiet": false, "cadence": 30}));
        assert_eq!(
            reply,
            json!({"enabled": true, "cadence": 30, "quiet": false})
        );
        let patch = record_patch(&b.lock().unwrap());
        assert_eq!(
            Value::Object(patch),
            json!({"enabled": true, "cadence": 30, "quiet": false})
        );
    }

    /// The live check the issue asks for: after a real beat (the plan read, the
    /// digest built and delivered to the driver) `status` shows the digest bytes per
    /// hour. The fake `Peers` stands in for the driver, since no stock agent
    /// answers `send`.
    #[tokio::test(start_paused = true)]
    async fn status_shows_digest_bytes_per_hour_after_a_live_beat() {
        let load = plan_load(12, 17);
        let (driver, b) = beat_and_deliver(load, "ok").await;
        let seen = driver.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 1);
        let st = status(&b);
        assert_eq!(
            st["digest_bytes_per_hour"].as_u64(),
            Some(seen[0].len() as u64),
            "{st}"
        );
        assert!(st["digest_bytes_per_hour"].as_u64().unwrap() > 0, "{st}");
        // The same figure sits in the load object the cadencer card reads.
        assert_eq!(
            st["load"]["digest_bytes_per_hour"], st["digest_bytes_per_hour"],
            "{st}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn set_enabled_from_the_page_is_persisted() {
        let b = shared();
        let reply = dispatch(&b, &json!({"type": "set", "enabled": false}));
        assert_eq!(reply["enabled"], false);
        let patch = record_patch(&b.lock().unwrap());
        assert_eq!(patch["enabled"], false);
        let mut restored = Inner::default();
        assert!(load_from_record(&mut restored, &patch));
        assert!(!restored.settings.enabled);
        // And back on.
        dispatch(&b, &json!({"type": "set", "enabled": true}));
        let patch = record_patch(&b.lock().unwrap());
        assert!(load_from_record(&mut restored, &patch));
        assert!(restored.settings.enabled);
    }

    #[test]
    fn bundles_key_loads_from_the_record() {
        let mut meta = serde_json::Map::new();
        meta.insert("bundles".into(), json!("bundles"));
        let mut b = Inner::default();
        assert!(load_from_record(&mut b, &meta));
        assert_eq!(b.bundles.as_deref(), Some("bundles"));
    }

    /// E8: the record names the task registry it consumes; the digests read that one.
    #[test]
    fn task_registry_id_loads_from_the_record() {
        let mut meta = serde_json::Map::new();
        meta.insert("task_registry_id".into(), json!("todo"));
        let mut b = Inner::default();
        load_from_record(&mut b, &meta);
        assert_eq!(b.task_registry.as_deref(), Some("todo"));
        assert!(record::RECORD.get(&meta, "task_registry_id").is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn timer_starts_with_bundles() {
        let b = shared();
        let mut meta = serde_json::Map::new();
        meta.insert("enabled".into(), json!(true));
        meta.insert("bundles".into(), json!("bundles"));
        assert!(boot_from_meta(&b, &meta));
        assert!(!status(&b)["next_beat_s"].is_null());
        // Switched off at creation: no timer.
        let off = shared();
        meta.insert("enabled".into(), json!(false));
        boot_from_meta(&off, &meta);
        assert!(status(&off)["next_beat_s"].is_null());
    }

    fn wall_now() -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs_f64()
    }

    /// The registries of a created team, scripted: under the root, project_lead `pl` with a
    /// sub-lead `sub` (child `w1`) and workers `w2`, `w3`, and the cadencer `cad` under
    /// `cad_under` (`pl` unless a test moves it); it records every `send`.
    struct BundlesPeers {
        tasks: Value,
        cad_under: Mutex<String>,
        /// The `status` reply of an id; any other id answers no open inquiry.
        statuses: Mutex<BTreeMap<String, Value>>,
        asked: Mutex<Vec<(String, String)>>,
        sent: Mutex<Vec<(String, String)>>,
    }

    impl BundlesPeers {
        fn new(tasks: Value) -> Arc<Self> {
            Arc::new(BundlesPeers {
                tasks,
                cad_under: Mutex::new("pl".into()),
                statuses: Mutex::new(BTreeMap::new()),
                asked: Mutex::new(Vec::new()),
                sent: Mutex::new(Vec::new()),
            })
        }
        fn sent_to(&self, to: &str) -> Vec<String> {
            self.sent
                .lock()
                .unwrap()
                .iter()
                .filter(|(t, _)| t == to)
                .map(|(_, x)| x.clone())
                .collect()
        }
    }

    impl BundlesPeers {
        fn answer(&self, to: &str, p: Value) -> Value {
            let t = p["type"].as_str().unwrap_or("").to_string();
            self.asked.lock().unwrap().push((to.to_string(), t.clone()));
            match (to, t.as_str()) {
                // who runs on a bundle: the project_lead and the sub-lead on the digest bundles
                ("kernel", "reflect")
                    if p["handler_modules"] == json!(crate::tree::DIGEST_BUNDLES) =>
                {
                    json!({"tree": ["pl", "sub"]})
                }
                ("kernel", "reflect") if p.get("handler_modules").is_some() => {
                    json!({"tree": ["pl"]})
                }
                ("kernel", "reflect") => {
                    let mut tree = json!({"id": crate::tree::ROOT_ID, "children": [{"id": "pl", "children": [
                        {"id": "sub", "children": [{"id": "w1", "children": []}]},
                        {"id": "w2", "children": []},
                        {"id": "w3", "children": []}]}]});
                    let under = self.cad_under.lock().unwrap().clone();
                    let cad =
                        json!({"id": "cad", "handler_module": HANDLER_MODULE, "children": []});
                    let mut stack = vec![&mut tree];
                    while let Some(n) = stack.pop() {
                        if n["id"] == under {
                            n["children"].as_array_mut().unwrap().push(cad.clone());
                        }
                        stack.extend(n["children"].as_array_mut().unwrap().iter_mut());
                    }
                    json!({"tree": [tree]})
                }
                ("tasks", "list") => self.tasks.clone(),
                (_, "send") => {
                    self.sent
                        .lock()
                        .unwrap()
                        .push((to.to_string(), p["text"].as_str().unwrap_or("").to_string()));
                    json!({"ok": true})
                }
                (_, "status") => self
                    .statuses
                    .lock()
                    .unwrap()
                    .get(to)
                    .cloned()
                    .unwrap_or_else(|| json!({"inquiry_from": []})),
                _ => json!({"error": "unexpected"}),
            }
        }
    }

    impl Peers for BundlesPeers {
        fn ask(&self, to: &str, p: Value, next: Then<Value>) -> Fut {
            next(self.answer(to, p))
        }
    }

    fn bundles_inner(peers: Arc<BundlesPeers>) -> Arc<Mutex<Inner>> {
        let b = shared();
        {
            let mut g = b.lock().unwrap();
            g.peers = Some(peers);
            g.bundles = Some("bundles".into());
            g.task_registry = Some("tasks".into());
            g.self_id = Some(AgentId::from("cad"));
            // every agent of the fake tree has an AI
            g.has_ai = Some(every_ai());
        }
        b
    }

    /// Every agent has an AI (the fake trees' agents are all chats).
    fn every_ai() -> crate::plan::HasAi {
        Arc::new(|_: &str| true)
    }

    fn running(id: &str, holder: &str, age_s: f64) -> Value {
        json!({"id": id, "source": "s", "holder": holder, "status": "running",
            "history": [{"from": null, "to": holder, "by": "pl", "at": wall_now() - age_s}], "report": null})
    }

    #[tokio::test]
    async fn bundles_beat_digests_the_project_lead_and_sub_leads() {
        let peers = BundlesPeers::new(
            json!({"tasks": [running("t1", "w1", 5.0), running("t2", "w2", 5.0)]}),
        );
        let b = bundles_inner(peers.clone());
        crate::peers::run(|n| beat_once(Arc::clone(&b), n)).await;
        let pl = peers.sent_to("pl").join("\n");
        assert!(
            pl.contains("sub:") && pl.contains("w2:") && pl.contains("w3:"),
            "{pl}"
        );
        assert!(!pl.contains("w1:"), "the project_lead sees one level: {pl}");
        let sub = peers.sent_to("sub").join("\n");
        assert!(sub.contains("w1:") && !sub.contains("w2:"), "{sub}");
        assert!(peers.sent_to("w2").is_empty(), "a worker has no children");
        assert!(peers.asked.lock().unwrap().iter().all(|(_, t)| t != "rows"));
        assert_eq!(status(&b)["delivery_errors"], 0);
    }

    /// Team #491: the scope is the cadencer's position. Under `sub` it serves `sub`'s subtree
    /// alone: `pl`, above it, gets nothing from it.
    #[tokio::test]
    async fn the_scope_is_the_cadencers_parents_subtree() {
        let peers = BundlesPeers::new(
            json!({"tasks": [running("t1", "w1", 5.0), running("t2", "w2", 5.0)]}),
        );
        *peers.cad_under.lock().unwrap() = "sub".into();
        let b = bundles_inner(peers.clone());
        crate::peers::run(|n| beat_once(Arc::clone(&b), n)).await;
        let sub = peers.sent_to("sub").join("\n");
        assert!(sub.contains("w1:"), "{sub}");
        assert!(
            !sub.contains("cad:"),
            "the cadencer is not in its own digest: {sub}"
        );
        assert!(peers.sent_to("pl").is_empty(), "pl is above the scope");
        // under the root it serves both leads
        let peers = BundlesPeers::new(json!({"tasks": [running("t1", "w1", 5.0)]}));
        *peers.cad_under.lock().unwrap() = crate::tree::ROOT_ID.into();
        let b = bundles_inner(peers.clone());
        crate::peers::run(|n| beat_once(Arc::clone(&b), n)).await;
        assert!(peers.sent_to("pl").join("\n").contains("sub:"));
        assert!(peers.sent_to("sub").join("\n").contains("w1:"));
        assert!(
            peers.sent_to(crate::tree::ROOT_ID).is_empty(),
            "a digest goes to a lead only"
        );
    }

    #[tokio::test]
    async fn open_inquiry_comes_from_the_status_of_the_leads() {
        let peers = BundlesPeers::new(json!({"tasks": []}));
        peers
            .statuses
            .lock()
            .unwrap()
            .insert("sub".into(), json!({"inquiry_from": ["operator"]}));
        let p: Arc<dyn Peers> = peers.clone();
        let (nodes, _) = crate::peers::run(|n| {
            read_bundles(p, "cad".into(), Some("tasks".into()), every_ai(), n)
        })
        .await
        .expect("the tree");
        let open = |id: &str| nodes.iter().find(|n| n.id == id).unwrap().open_inquiry;
        assert!(open("sub"));
        for id in ["pl", "w1", "w2", "w3"] {
            assert!(!open(id), "{id}");
        }
        // #115: it is busy in its lead's digest, not idle
        let state = |id: &str| nodes.iter().find(|n| n.id == id).unwrap().state.clone();
        assert_eq!(
            (state("sub").as_str(), state("w3").as_str()),
            ("busy", "idle")
        );
        let asked = peers.asked.lock().unwrap().clone();
        for lead in ["pl", "sub"] {
            assert!(asked.contains(&(lead.to_string(), "status".to_string())));
        }
        for w in ["w1", "w2", "w3"] {
            assert!(!asked.contains(&(w.to_string(), "status".to_string())));
        }
    }

    #[tokio::test]
    async fn an_error_or_missing_inquiry_from_is_no_open_inquiry() {
        let peers = BundlesPeers::new(json!({"tasks": []}));
        {
            let mut st = peers.statuses.lock().unwrap();
            st.insert("pl".into(), json!({"error": "not granted"}));
            st.insert("sub".into(), json!({}));
        }
        let p: Arc<dyn Peers> = peers.clone();
        let (nodes, _) = crate::peers::run(|n| {
            read_bundles(p, "cad".into(), Some("tasks".into()), every_ai(), n)
        })
        .await
        .expect("the tree");
        for id in ["pl", "sub"] {
            assert!(!nodes.iter().find(|n| n.id == id).unwrap().open_inquiry);
        }
    }

    #[tokio::test]
    async fn bundles_heartbeat_when_idle_and_queued() {
        // `sub` and `w3` hold nothing (two idle children of `pl`); a waiting task with
        // no holder is queued work.
        let waiting =
            json!({"id": "q1", "source": "s", "holder": null, "status": "waiting", "history": []});
        let peers = BundlesPeers::new(
            json!({"tasks": [running("t1", "w1", 5.0), running("t2", "w2", 5.0), waiting]}),
        );
        let b = bundles_inner(peers.clone());
        crate::peers::run(|n| beat_once(Arc::clone(&b), n)).await;
        let first = peers.sent_to("pl");
        assert!(first.iter().all(|t| !t.contains("heartbeat")), "{first:?}");
        for _ in 0..HEARTBEAT_EVERY {
            crate::peers::run(|n| beat_once(Arc::clone(&b), n)).await;
        }
        let all = peers.sent_to("pl").join("\n");
        assert!(all.contains("heartbeat: 2 idle, 1 queued"), "{all}");
    }

    /// THE WAKES (#450).
    fn lone(task: &str, generating: bool) -> Inner {
        let mut l = n("L", None, true, "busy");
        l.lead = true;
        l.task = task.into();
        l.generating = generating;
        let mut i = Inner::default();
        i.tree = vec![l];
        i.prev = i.tree.clone();
        i
    }

    fn wakes_to(ds: &[Digest], to: &str) -> Vec<String> {
        ds.iter()
            .filter(|d| d.to == to)
            .flat_map(|d| d.lines.clone())
            .filter(|l| l.starts_with("wake:"))
            .collect()
    }

    #[test]
    fn a_lone_lead_holding_a_task_is_woken_at_once_then_every_third_beat() {
        let mut i = lone("T1", false);
        let woken: Vec<usize> = (1..=7)
            .map(|_| wakes_to(&beat(&mut i), "L").len())
            .collect();
        assert_eq!(woken, [1, 0, 0, 1, 0, 0, 1]);
        let mut i = lone("T1", false);
        assert_eq!(
            wakes_to(&beat(&mut i), "L"),
            ["wake: you hold T1, continue"]
        );
    }

    #[test]
    fn a_lone_lead_in_a_pass_or_without_a_task_is_not_woken_and_starts_over() {
        let mut i = lone("T1", true);
        for _ in 0..4 {
            assert!(wakes_to(&beat(&mut i), "L").is_empty());
        }
        let mut i = lone("", false);
        for _ in 0..4 {
            assert!(wakes_to(&beat(&mut i), "L").is_empty());
        }
        // woken, then a pass runs: the next idle beat wakes at once again
        let mut i = lone("T1", false);
        assert_eq!(wakes_to(&beat(&mut i), "L").len(), 1);
        i.tree[0].generating = true;
        assert!(wakes_to(&beat(&mut i), "L").is_empty());
        i.tree[0].generating = false;
        assert_eq!(wakes_to(&beat(&mut i), "L").len(), 1);
    }

    /// A tool or store under the lead (no AI): the stock lead's children.
    fn tool(id: &str, parent: &str) -> Node {
        let mut t = n(id, Some(parent), false, "idle");
        t.task = String::new();
        t
    }

    #[test]
    fn a_lead_with_only_tools_under_it_is_lone_and_woken() {
        // the stock lead: `github`, `tasks` and a key store under it, no AI member; it holds
        // a task and runs no pass (its pass was refused)
        let mut i = lone("T1", false);
        for id in ["github", "tasks", "github_credentials"] {
            i.tree.push(tool(id, "L"));
        }
        i.prev = i.tree.clone();
        let woken: Vec<usize> = (1..=7)
            .map(|_| wakes_to(&beat(&mut i), "L").len())
            .collect();
        assert_eq!(woken, [1, 0, 0, 1, 0, 0, 1]);
    }

    #[test]
    fn a_lead_with_an_ai_member_is_not_lone() {
        // its member's digest reaches it instead; no wake outside a restart
        let mut i = lone("T1", false);
        i.tree.push(tool("github", "L"));
        let mut w = n("W", Some("L"), true, "idle");
        w.task = String::new();
        i.tree.push(w);
        i.prev = i.tree.clone();
        for _ in 0..4 {
            assert!(wakes_to(&beat(&mut i), "L").is_empty());
        }
    }

    #[test]
    fn no_wake_in_a_nested_cadencers_scope() {
        // L holds a task, idle, under the root R, with a cadencer of its own
        let mut i = lone("T1", false);
        let mut r = n("R", None, true, "busy");
        r.task = String::new();
        i.tree[0].parent = Some("R".into());
        i.tree.insert(0, r);
        i.tree.push(cadencer_node("cadL", "L"));
        i.prev = i.tree.clone();
        i.fresh = true;
        for _ in 0..4 {
            assert!(wakes_to(&beat(&mut i), "L").is_empty());
        }
    }

    #[test]
    fn the_first_beat_after_a_restart_wakes_every_idle_agent_holding_a_task_once() {
        // A (a lead with members, its driver `drv`) and its members: A1 idle with a task,
        // A2 in a pass with a task, A3 idle with none
        let mut i = quiet_inner(["idle", "busy"], ["T1", "T2"], 0);
        i.tree[0].lead = true;
        i.tree[0].task = "T0".into();
        i.tree[2].generating = true;
        let mut a3 = n("A3", Some("A"), true, "idle");
        a3.task = String::new();
        i.tree.push(a3);
        i.prev = i.tree.clone();
        i.fresh = true;
        let ds = beat(&mut i);
        assert_eq!(wakes_to(&ds, "drv"), ["wake: you hold T0, continue"]);
        assert_eq!(wakes_to(&ds, "A1"), ["wake: you hold T1, continue"]);
        assert!(wakes_to(&ds, "A2").is_empty(), "in a pass");
        assert!(wakes_to(&ds, "A3").is_empty(), "holds nothing");
        for _ in 0..4 {
            assert!(
                beat(&mut i)
                    .iter()
                    .all(|d| !d.lines[0].starts_with("wake:")),
                "once"
            );
        }
    }

    /// One beat sends an agent one message: whoever this beat's digest already reaches gets no
    /// wake beside it, its members that hold a task still do.
    #[test]
    fn a_lead_that_gets_a_digest_gets_no_wake_in_the_same_beat() {
        let mut i = quiet_inner(["idle", "idle"], ["T1", ""], 0);
        i.tree[0].lead = true;
        i.tree[0].task = "T0".into();
        // the tree is new to this cadencer: a digest is due, and so are the wakes of a restart
        i.prev = Vec::new();
        i.fresh = true;
        let ds = beat(&mut i);
        let lead = to_a(&ds);
        assert_eq!(lead.len(), 1, "one message: {ds:?}");
        assert!(lead[0].lines[0].starts_with("A1: idle"), "{lead:?}");
        assert!(wakes_to(&ds, "drv").is_empty(), "{lead:?}");
        assert_eq!(wakes_to(&ds, "A1"), ["wake: you hold T1, continue"]);
    }

    /// A task held by a whole subtree is its root's to continue: after a restart the agents below
    /// are not told they hold it, and one with a task of its own shows and gets that one,
    /// whatever order the registry lists them in.
    #[test]
    fn a_subtrees_task_wakes_its_root_and_an_agents_own_task_comes_first() {
        let tree = json!({"id": "lead", "handler_module": "lead", "children": [
            {"id": "sub", "handler_module": "lead", "children": [
                {"id": "w1", "handler_module": "worker", "children": []},
                {"id": "w2", "handler_module": "worker", "children": []}]}]});
        let task = |id: &str, holder: Value| json!({"id": id, "source": "s", "holder": holder, "status": "running", "history": []});
        let tasks = json!({"tasks": [
            task("o/r#12", json!({"subtree": "sub"})), task("o/r#9", json!("w1"))]});
        let rows = crate::plan::rows(&tree, &tasks, 100, &|_| true);
        let nodes: Vec<Node> = rows.iter().filter_map(node_from).collect();
        let woken: Vec<(String, String)> =
            wakes(&nodes, &[], &BTreeSet::new(), &mut BTreeMap::new(), true)
                .into_iter()
                .map(|(id, d)| (id, d.lines.join("\n")))
                .collect();
        assert_eq!(
            woken,
            [
                ("sub".to_string(), wake_line("o/r#12")),
                ("w1".to_string(), wake_line("o/r#9"))
            ]
        );
        // the digest still says what a member below works on
        assert_eq!(nodes[3].task, "o/r#12");
    }

    #[test]
    fn boot_marks_the_next_beat_as_the_first_after_a_restart() {
        let b = shared();
        boot_from_meta(&b, &serde_json::Map::new());
        assert!(b.lock().unwrap().fresh);
        beat(&mut b.lock().unwrap());
        assert!(!b.lock().unwrap().fresh);
    }

    #[tokio::test]
    async fn the_tree_read_asks_every_task_holder_whether_a_pass_runs() {
        let peers = BundlesPeers::new(
            json!({"tasks": [running("t1", "w1", 5.0), running("t2", "pl", 5.0)]}),
        );
        peers.statuses.lock().unwrap().insert(
            "w1".into(),
            json!({"generating": true, "inquiry_from": ["x"]}),
        );
        let p: Arc<dyn Peers> = peers.clone();
        let (nodes, _) = crate::peers::run(|n| {
            read_bundles(p, "cad".into(), Some("tasks".into()), every_ai(), n)
        })
        .await
        .expect("the tree");
        let get = |id: &str| nodes.iter().find(|n| n.id == id).unwrap().clone();
        assert!(get("w1").generating && !get("w1").lead);
        assert!(!get("w1").open_inquiry, "an inquiry counts on a lead only");
        assert!(get("pl").lead && get("sub").lead && !get("pl").generating);
        let asked = peers.asked.lock().unwrap().clone();
        assert!(asked.contains(&("w1".to_string(), "status".to_string())));
        assert!(
            !asked.contains(&("w2".to_string(), "status".to_string())),
            "holds nothing"
        );
    }

    /// THE CHECK.
    fn checks_to(ds: &[Digest], to: &str) -> usize {
        ds.iter()
            .filter(|d| d.to == to)
            .flat_map(|d| &d.lines)
            .filter(|l| *l == CHECK.trim_end())
            .count()
    }

    #[test]
    fn an_idle_lead_is_asked_on_every_beat_and_one_in_a_pass_is_not() {
        let mut i = lone("", false);
        for _ in 0..5 {
            assert_eq!(checks_to(&beat(&mut i), "L"), 1);
        }
        i.tree[0].generating = true;
        assert_eq!(checks_to(&beat(&mut i), "L"), 0, "it works");
        i.tree[0].generating = false;
        assert_eq!(checks_to(&beat(&mut i), "L"), 1);
    }

    #[test]
    fn an_idle_lead_is_asked_while_its_worker_works() {
        let mut i = lone("", false);
        let mut w = n("W", Some("L"), true, "busy");
        w.generating = true;
        i.tree.push(w);
        i.prev = i.tree.clone();
        for _ in 0..3 {
            let ds = beat(&mut i);
            assert_eq!((checks_to(&ds, "L"), checks_to(&ds, "W")), (1, 0));
        }
    }

    #[test]
    fn the_check_goes_with_a_wake_in_one_message() {
        let mut i = lone("T1", false);
        let ds = beat(&mut i);
        assert_eq!(ds.len(), 1, "{ds:?}");
        assert_eq!((wakes_to(&ds, "L").len(), checks_to(&ds, "L")), (1, 1));
    }

    #[test]
    fn no_check_in_a_nested_cadencers_scope() {
        let mut i = lone("", false);
        let mut r = n("R", None, true, "busy");
        r.task = String::new();
        i.tree[0].parent = Some("R".into());
        i.tree.insert(0, r);
        i.tree.push(cadencer_node("cadL", "L"));
        i.prev = i.tree.clone();
        assert_eq!(checks_to(&beat(&mut i), "L"), 0);
    }

    #[tokio::test]
    async fn every_beat_of_the_timer_sends_the_check_to_each_idle_lead() {
        let peers = BundlesPeers::new(json!({"tasks": []}));
        peers.statuses.lock().unwrap().insert(
            "sub".into(),
            json!({"generating": true, "inquiry_from": []}),
        );
        let b = bundles_inner(peers.clone());
        for _ in 0..3 {
            crate::peers::run(|n| beat_once(Arc::clone(&b), n)).await;
        }
        let asked = |to: &str| {
            let sent = peers.sent_to(to);
            sent.iter().filter(|t| t.contains(CHECK.trim_end())).count()
        };
        assert_eq!((asked("pl"), asked("sub"), asked("w1")), (3, 0, 0));
    }

    /// NO MODEL, NO MESSAGE (team #524): nothing goes to a chat whose pass has no model,
    /// whatever the beat had for it, and everything again once it has one.
    #[test]
    fn a_chat_with_no_model_is_sent_nothing_until_it_has_one() {
        let mut i = lone("T1", false);
        let mut w = n("W", Some("L"), true, "busy");
        w.generating = true;
        i.tree.push(w);
        i.tree[0].no_model = true;
        for round in 0..4 {
            // a change below it every beat: a digest, a wake and a check would all be due
            i.tree[1].state = ["idle", "busy"][round % 2].into();
            let ds = beat(&mut i);
            assert!(ds.iter().all(|d| d.to != "L"), "beat {round}: {ds:?}");
        }
        i.tree[0].no_model = false;
        i.tree[1].state = "idle".into();
        let ds = beat(&mut i);
        assert_eq!(checks_to(&ds, "L"), 1, "{ds:?}");
        assert!(
            ds.iter()
                .any(|d| d.to == "L" && d.lines.iter().any(|l| l.contains("W"))),
            "the change below it is told too: {ds:?}"
        );
    }

    /// The timer's beat reads it from each lead's `status`: `no_model` there keeps the lead
    /// unasked, and the beat after it is gone asks. A status that errors is a lead with a
    /// model.
    #[tokio::test]
    async fn the_beat_reads_no_model_from_the_leads_status() {
        let peers = BundlesPeers::new(json!({"tasks": []}));
        {
            let mut st = peers.statuses.lock().unwrap();
            st.insert("pl".into(), json!({"no_model": true, "inquiry_from": []}));
            st.insert("sub".into(), json!({"error": "not granted"}));
        }
        let b = bundles_inner(peers.clone());
        for _ in 0..3 {
            crate::peers::run(|n| beat_once(Arc::clone(&b), n)).await;
        }
        let asked = |to: &str| {
            let sent = peers.sent_to(to);
            sent.iter().filter(|t| t.contains(CHECK.trim_end())).count()
        };
        assert_eq!(
            peers.sent_to("pl"),
            Vec::<String>::new(),
            "no model, no message"
        );
        assert_eq!(asked("sub"), 3, "a status that errors silences nobody");
        peers
            .statuses
            .lock()
            .unwrap()
            .insert("pl".into(), json!({"inquiry_from": []}));
        crate::peers::run(|n| beat_once(Arc::clone(&b), n)).await;
        assert_eq!(asked("pl"), 1, "asked from the next beat");
    }

    /// A paused lead holds what it is sent until it is resumed: it is not asked meanwhile.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_paused_lead_is_not_asked_until_it_is_resumed() {
        use fantastic_kernel::bootstrap::DEFAULT_ROOT_ID;
        use fantastic_kernel::Item;
        let dir = tempfile::tempdir().unwrap();
        let kernel =
            crate::test_boot::boot_at(dir.path(), crate::test_boot::Seed::Stock, &[], None).await;
        let call = |to: &str, payload: Value| {
            let (k, item) = (kernel.kernel(), Item::new(to, payload));
            async move {
                let r = fantastic_kernel::test_support::send_settled(&k, vec![item]).await;
                assert!(r[0].result.get("error").is_none(), "{}", r[0].result);
            }
        };
        let mk = json!({"type": "create_agent", "id": "mem", "parent_id": DEFAULT_ROOT_ID,
            "handler_module": "ram_store.tools"});
        call(DEFAULT_ROOT_ID, mk).await;
        let mk = json!({"type": "create_agent", "id": "L", "parent_id": DEFAULT_ROOT_ID,
            "handler_module": "ai_chat.tools", "memory_store_id": "mem",
            "can": {"mem": {"call": ["append", "read", "search"]}}});
        call(DEFAULT_ROOT_ID, mk).await;
        // its boot sets the pause its store says as its last step: a boot sent as a call settles then
        call("L", json!({"type": "boot"})).await;
        let mut i = lone("", false);
        i.kernel = Some(kernel.kernel());
        assert_eq!(checks_to(&beat(&mut i), "L"), 1);
        call("L", json!({"type": "pause"})).await;
        for _ in 0..3 {
            assert_eq!(checks_to(&beat(&mut i), "L"), 0, "paused");
        }
        call("L", json!({"type": "resume"})).await;
        assert_eq!(checks_to(&beat(&mut i), "L"), 1, "resumed");
        i.kernel = None;
        kernel.stop().await;
    }

    /// THE DIGEST MEMORY (#450).
    #[test]
    fn the_last_digest_row_restores_the_tree_and_the_digest_time() {
        let mut was = quiet_inner(["busy", "busy"], ["t", "t"], 0);
        was.prev = vec![];
        let first = beat(&mut was);
        assert_eq!(to_a(&first).len(), 1, "the first digest");
        let row = digest_row(&was.prev, &was.last_leads, 10_000);
        assert_eq!(row["leads"], json!(["A"]), "{row}");
        // a restart: a fresh cadencer with the same tree, and the row read back
        let mut now = quiet_inner(["busy", "busy"], ["t", "t"], 0);
        now.prev = vec![];
        restore_digest(&mut now, &json!({"rows": [row]}), 10_030);
        assert_eq!(now.prev.len(), 3);
        assert_eq!(
            now.last_digest_s.get("A"),
            Some(&0),
            "floored at the clock's zero"
        );
        assert!(
            beat(&mut now).is_empty(),
            "nothing changed since the last digest: none again"
        );
        // a change after the restart is sent
        now.tree[1].state = "idle".into();
        assert_eq!(to_a(&beat(&mut now)).len(), 1);
    }

    #[test]
    fn a_row_read_back_after_a_beat_restores_nothing() {
        let mut was = quiet_inner(["busy", "busy"], ["t", "t"], 0);
        was.prev = vec![];
        beat(&mut was);
        let row = digest_row(&was.prev, &was.last_leads, 10_000);
        let mut now = quiet_inner(["busy", "busy"], ["t", "t"], 0);
        now.prev = vec![];
        now.tree[1].state = "idle".into();
        beat(&mut now);
        let (prev, digests) = (now.prev.clone(), now.last_digest_s.clone());
        assert!(now.last_beat_s.is_some(), "a beat ran");
        restore_digest(&mut now, &json!({"rows": [row]}), 10_030);
        assert_eq!(now.prev, prev, "the beat's tree stays");
        assert_eq!(now.last_digest_s, digests, "the beat's digest times stay");
    }

    #[test]
    fn no_row_restores_nothing() {
        let mut i = quiet_inner(["busy", "busy"], ["t", "t"], 0);
        i.prev = vec![];
        restore_digest(&mut i, &json!({"rows": []}), 5);
        restore_digest(&mut i, &json!({"error": "down"}), 5);
        assert!(i.prev.is_empty() && i.last_digest_s.is_empty());
    }

    #[test]
    fn the_store_is_the_records_memory_store_id() {
        let mut i = Inner::default();
        let mut meta = serde_json::Map::new();
        meta.insert("memory_store_id".into(), json!("memory"));
        assert!(!load_from_record(&mut i, &meta), "not a saved setting");
        assert_eq!(i.store.as_deref(), Some("memory"));
    }

    #[tokio::test]
    async fn a_beat_that_built_digests_appends_its_row_to_the_store() {
        let peers = BundlesPeers::new(
            json!({"tasks": [running("t1", "w1", 5.0), running("t2", "w2", 5.0)]}),
        );
        let b = bundles_inner(peers.clone());
        b.lock().unwrap().store = Some("memory".into());
        crate::peers::run(|n| beat_once(Arc::clone(&b), n)).await;
        let appended = peers
            .asked
            .lock()
            .unwrap()
            .iter()
            .any(|(to, t)| to == "memory" && t == "append");
        assert!(appended, "{:?}", peers.asked.lock().unwrap());
    }

    /// A row is the tree the next beat compares against, so a beat that changed nothing of it
    /// (the question to an idle lead alone) writes none.
    #[tokio::test]
    async fn a_beat_that_only_asks_an_idle_lead_appends_no_row() {
        let peers = BundlesPeers::new(json!({"tasks": [running("t1", "w1", 5.0)]}));
        let b = bundles_inner(peers.clone());
        b.lock().unwrap().store = Some("memory".into());
        let rows = || {
            let asked = peers.asked.lock().unwrap();
            let row = ("memory".to_string(), "append".to_string());
            asked.iter().filter(|a| **a == row).count()
        };
        for _ in 0..3 {
            crate::peers::run(|n| beat_once(Arc::clone(&b), n)).await;
            // how long a task is held is no change
            for n in &mut b.lock().unwrap().prev {
                n.time_on_task_s += 60;
            }
        }
        assert!(peers.sent_to("pl").len() == 3, "asked on every beat");
        assert_eq!(rows(), 1, "the first tree, once");
        // what a digest tells changed: the new tree is kept
        b.lock().unwrap().prev[0].task = "t0".into();
        crate::peers::run(|n| beat_once(Arc::clone(&b), n)).await;
        assert_eq!(rows(), 2);
        // an agent left: the row that still names it is no more the last
        let gone = n("gone", Some("pl"), true, "idle");
        b.lock().unwrap().prev.push(gone);
        crate::peers::run(|n| beat_once(Arc::clone(&b), n)).await;
        assert_eq!(rows(), 3);
    }

    /// The fake team's peers over the kernel's own store: a call on `memory` is a real call,
    /// its reply told to the test too.
    struct StorePeers {
        team: Arc<BundlesPeers>,
        store: KernelPeers,
        replied: tokio::sync::mpsc::UnboundedSender<Value>,
    }

    impl Peers for StorePeers {
        fn ask(&self, to: &str, p: Value, next: Then<Value>) -> Fut {
            if to != "memory" {
                return self.team.ask(to, p, next);
            }
            let replied = self.replied.clone();
            self.store.ask(
                to,
                p,
                then(move |r: Value| {
                    let _ = replied.send(r.clone());
                    next(r)
                }),
            )
        }
    }

    /// The digest row goes through the real store and back: a cadencer started afresh on the
    /// same store tells a lead only what changed since the last digest.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_restarted_cadencer_tells_only_what_changed_since_the_row_in_the_store() {
        use fantastic_kernel::test_support::as_agent;
        let guard = Duration::from_secs(30);
        let dir = tempfile::TempDir::new().unwrap();
        let kernel =
            crate::test_boot::boot_at(dir.path(), crate::test_boot::Seed::Team, &[], None).await;
        let k = kernel.kernel();
        // the seeded cadencer's id: its record names the store and holds the line on it
        let id = AgentId::from("cadencer");
        let (replied, mut replies) = tokio::sync::mpsc::unbounded_channel();
        let beat_on = |b: Arc<Mutex<Inner>>, tasks: Value| {
            let team = BundlesPeers::new(json!({ "tasks": tasks }));
            {
                let mut g = b.lock().unwrap();
                g.peers = Some(Arc::new(StorePeers {
                    team: team.clone(),
                    store: KernelPeers(k.clone()),
                    replied: replied.clone(),
                }));
                g.store = Some("memory".into());
                g.self_id = Some(AgentId::from("cad"));
                g.has_ai = Some(every_ai());
            }
            async move {
                as_agent("cadencer", crate::peers::run(|n| beat_once(b, n))).await;
                team
            }
        };

        let first = bundles_inner(BundlesPeers::new(json!({"tasks": []})));
        let both = json!([running("t1", "w1", 5.0), running("t2", "w2", 5.0)]);
        let told = beat_on(first, both).await.sent_to("pl").join("\n");
        assert!(told.contains("w2:") && told.contains("w3:"), "{told}");
        let wrote = tokio::time::timeout(guard, replies.recv()).await;
        let wrote = wrote.expect("the store answers the append").unwrap();
        assert!(wrote.get("error").is_none(), "{wrote}");

        // the restart: a new bundle boots on the record and reads the row back on its own
        let fresh = CadencerBundle::default();
        let boot = <verbs::Call as fantastic_kernel::verbs::Parse>::parse(
            "cadencer",
            &json!({"type": "boot"}),
            &[],
        )
        .unwrap();
        as_agent("cadencer", fresh.handle(&id, boot, &k))
            .await
            .unwrap();
        let state = fresh.state_of(&id);
        tokio::time::timeout(guard, async {
            while state.lock().unwrap().prev.is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the row in the store is read back at boot");
        // `t2` ended meanwhile
        let team = beat_on(state, json!([running("t1", "w1", 5.0)])).await;
        let told = team.sent_to("pl").join("\n");
        assert!(told.contains("w2:"), "the change is told: {told}");
        assert!(!told.contains("w3:") && !told.contains("sub:"), "{told}");
        let sub = team.sent_to("sub").join("\n");
        assert!(!sub.contains("w1:"), "{sub}");
        fresh.on_delete(&id, &k).await.unwrap();
        kernel.stop().await;
    }
}

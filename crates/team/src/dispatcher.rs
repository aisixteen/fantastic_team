//! Dispatcher: the control of a worker or group. `control` starts, pauses, stops, hands
//! a task to, adds or removes a worker. The tree the page shows is fantastic's sidebar
//! agent, not this one; a worker opens in the base chat view (grant model v9: the page's
//! leg holds its lines in its own record, nothing is granted at run time).

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};

use crate::peers::{then, KernelPeers, Peers, Then};

/// The bundle's handler module name.
pub const HANDLER_MODULE: &str = "team_dispatcher.tools";
/// What the bundle is for: its one short man text; how to call it is rendered from its
/// declared verbs (`docs`, `reflect`).
const MAN: &str = "The control of a worker or group: start, pause, stop, hand a task to, add or remove a worker. No verb assigns work.";

pub mod record;
pub mod verbs;

/// The plan's `fleet` {running} from a registry's `get_count` reply: none when the
/// reply is an error or lacks a count.
pub fn fleet_of(count: &Value) -> Option<Value> {
    if count.get("error").is_some() {
        return None;
    }
    let running = count.get("running")?.as_u64()?;
    Some(json!({"running": running}))
}

/// `stop` and `remove_worker` need an explicit confirm; without it the answer is a question.
pub fn control_reply(node: &str, action: verbs::ControlAction, confirm: bool) -> Value {
    use verbs::ControlAction::{RemoveWorker, Stop};
    if action == Stop && !confirm {
        return json!({
            "question": format!("Stop {node}? Send again with confirm: true."),
            "sent": false,
        });
    }
    if action == RemoveWorker && !confirm {
        return json!({
            "question": format!("Remove {node}? Send again with confirm: true."),
            "sent": false,
        });
    }
    json!({"sent": true, "node": node, "action": action.as_str()})
}

/// The groups with `id` added to `group`. An unknown group or an id already in
/// any group is an error.
pub fn groups_with(
    groups: &BTreeMap<String, Vec<String>>,
    group: &str,
    id: &str,
) -> Result<BTreeMap<String, Vec<String>>, String> {
    if !groups.contains_key(group) {
        return Err(format!("team_dispatcher: unknown group '{group}'"));
    }
    if groups.values().any(|m| m.iter().any(|x| x == id)) {
        return Err(format!("team_dispatcher: '{id}' is already in a group"));
    }
    let mut out = groups.clone();
    out.entry(group.to_string())
        .or_default()
        .push(id.to_string());
    Ok(out)
}

/// The groups with `id` removed from every one.
pub fn groups_without(
    groups: &BTreeMap<String, Vec<String>>,
    id: &str,
) -> BTreeMap<String, Vec<String>> {
    groups
        .iter()
        .map(|(g, m)| (g.clone(), m.iter().filter(|x| *x != id).cloned().collect()))
        .collect()
}

fn groups_of(meta: &serde_json::Map<String, Value>) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    if let Some(obj) = meta.get("groups").and_then(Value::as_object) {
        for (g, v) in obj {
            let members = v
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            out.insert(g.clone(), members);
        }
    }
    out
}

/// The reply to a `control` that was relayed to a node: its refusal or no reply
/// is `sent: false` with the error; otherwise the node's reply rides along.
fn relayed(reply: Value, node: &str, action: &str, peer: Value) -> Value {
    let peer_error = if peer.is_null() {
        Some(json!(format!("team_dispatcher: no reply from '{node}'")))
    } else {
        peer.get("error").filter(|e| !e.is_null()).cloned()
    };
    match peer_error {
        Some(error) => json!({"sent": false, "node": node, "action": action, "error": error}),
        None => {
            let mut out = reply;
            out["reply"] = peer;
            out
        }
    }
}

fn refused(node: &str, action: &str, error: String) -> Value {
    json!({"sent": false, "node": node, "action": action, "error": error})
}

/// Write the new membership to the dispatcher's own record (`write_own`: nothing changes
/// its own record through `update_agent`, grant model v9); `next` gets the error, if any.
async fn save_groups(
    kernel: &Arc<fantastic_kernel::Kernel>,
    me: &str,
    groups: &BTreeMap<String, Vec<String>>,
    next: Then<Option<String>>,
) {
    let mut patch = serde_json::Map::new();
    patch.insert("groups".into(), json!(groups));
    kernel
        .write_own(
            &fantastic_kernel::AgentId::from(me),
            patch,
            move |r: Value| async move {
                next(
                    fantastic_kernel::error_text(&r)
                        .map(|e| format!("could not update the groups: {e}")),
                )
                .await;
            },
        )
        .await;
}

/// The tier `name` in the bundles registry `bundles`'s `reflect` reply (its `tiers`), as the
/// record fields of an AI agent. `Err` names the tiers the registry has, or its refusal.
fn tier_from(
    reflected: &Value,
    bundles: &str,
    name: &str,
) -> Result<serde_json::Map<String, Value>, String> {
    if let Some(e) = fantastic_kernel::error_text(reflected) {
        return Err(format!("team_dispatcher: the registry '{bundles}': {e}"));
    }
    let tiers = reflected
        .get("tiers")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("team_dispatcher: the registry '{bundles}' has no `tiers`"))?;
    match tiers.get(name).and_then(Value::as_object) {
        Some(t) => Ok(t.clone()),
        None => {
            let names: Vec<&str> = tiers.keys().map(String::as_str).collect();
            Err(format!(
                "team_dispatcher: no tier '{name}' in the registry '{bundles}' (have: {})",
                names.join(", ")
            ))
        }
    }
}

/// What one `add_worker` or `remove_worker` acts on.
struct Membership {
    kernel: Arc<fantastic_kernel::Kernel>,
    peers: Arc<dyn Peers>,
    me: String,
    bundles: Option<String>,
    groups: BTreeMap<String, Vec<String>>,
}

/// `add_worker {node: group, id, template}`: create the worker UNDER THE DISPATCHER (so it
/// controls it by position) from the tier `template` of the bundles registry's record
/// (`tiers`, in the dispatcher's `bundles` field), with its lines on the store and the provider
/// that tier names, and list it. No memory agent is made.
async fn add_worker(
    at: Membership,
    group: String,
    asked: (Option<String>, Option<String>),
    reply: Value,
    done: Then<Value>,
) {
    let action = "add_worker";
    let id = asked.0.as_deref().unwrap_or("").trim().to_string();
    let template = asked.1.as_deref().unwrap_or("").trim().to_string();
    if id.is_empty() || template.is_empty() {
        return done(refused(
            &group,
            action,
            "team_dispatcher: add_worker needs id and template".into(),
        ))
        .await;
    }
    let new_groups = match groups_with(&at.groups, &group, &id) {
        Ok(g) => g,
        Err(e) => return done(refused(&group, action, e)).await,
    };
    let Some(bundles) = at.bundles.clone() else {
        return done(refused(
            &group,
            action,
            "team_dispatcher: this dispatcher's record names no `bundles` registry, so \
                    it has no tiers to make a worker from"
                .into(),
        ))
        .await;
    };
    // the tiers are the registry's: asked with a call (its `reflect`), under the dispatcher's
    // own line on it
    let peers = Arc::clone(&at.peers);
    let registry = bundles.clone();
    peers
        .ask(
            &registry,
            json!({"type": "reflect"}),
            then(move |reflected: Value| async move {
                match tier_from(&reflected, &bundles, &template) {
                    Ok(tier) => {
                        make_worker(at, group, id, template, tier, new_groups, reply, done).await
                    }
                    Err(e) => done(refused(&group, action, e)).await,
                }
            }),
        )
        .await;
}

/// [`add_worker`]'s second step: the worker of `tier`, made under the dispatcher and listed.
#[allow(clippy::too_many_arguments)]
async fn make_worker(
    at: Membership,
    group: String,
    id: String,
    template: String,
    tier: serde_json::Map<String, Value>,
    new_groups: BTreeMap<String, Vec<String>>,
    reply: Value,
    done: Then<Value>,
) {
    let action = "add_worker";
    let Some(store) = tier
        .get("memory_store_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
    else {
        return done(refused(
            &group,
            action,
            format!("team_dispatcher: the tier '{template}' names no memory_store_id"),
        ))
        .await;
    };
    if !at.kernel.exists(&store) {
        return done(refused(
            &group,
            action,
            format!("could not create '{id}': the store agent `{store}` does not exist"),
        ))
        .await;
    }
    let root = fantastic_kernel::bootstrap::DEFAULT_ROOT_ID;
    // the tier's fields first: where and what is made are the dispatcher's alone
    let mut rec = tier.clone();
    rec.insert("type".into(), json!("create_agent"));
    rec.insert("parent_id".into(), json!(at.me));
    rec.insert("id".into(), json!(id));
    // the lines a chat of the tier runs on: its provider and its store
    rec.insert(
        "can".into(),
        Value::Object(team_agentic_resources::tier_lines(
            serde_json::Map::new(),
            &tier,
        )),
    );
    let peers = Arc::clone(&at.peers);
    peers
        .ask(
            root,
            Value::Object(rec),
            then(move |made: Value| async move {
                if let Some(e) = fantastic_kernel::error_text(&made) {
                    return done(refused(
                        &group,
                        action,
                        format!("could not create '{id}': {e}"),
                    ))
                    .await;
                }
                let k = Arc::clone(&at.kernel);
                save_groups(
                    &k,
                    &at.me,
                    &new_groups,
                    then(move |err: Option<String>| async move {
                        match err {
                            Some(e) => done(refused(&group, action, e)).await,
                            None => {
                                let mut out = reply;
                                out["id"] = json!(id);
                                done(out).await;
                            }
                        }
                    }),
                )
                .await;
            }),
        )
        .await;
}

/// `remove_worker {node: worker}`: delete the worker and drop it from its group. Its
/// rows stay in the team's one store agent.
async fn remove_worker(at: Membership, worker: String, reply: Value, done: Then<Value>) {
    let action = "remove_worker";
    // only one of its own group members
    if !at.groups.values().any(|ws| ws.contains(&worker)) {
        return done(refused(
            &worker,
            action,
            format!("team_dispatcher: '{worker}' is not in any of its groups"),
        ))
        .await;
    }
    let root = fantastic_kernel::bootstrap::DEFAULT_ROOT_ID;
    let peers = Arc::clone(&at.peers);
    peers
        .ask(
            root,
            json!({"type": "delete_agent", "id": worker}),
            then(move |r: Value| async move {
                if let Some(e) = fantastic_kernel::error_text(&r) {
                    return done(refused(
                        &worker,
                        action,
                        format!("could not remove '{worker}': {e}"),
                    ))
                    .await;
                }
                let left = groups_without(&at.groups, &worker);
                let k = Arc::clone(&at.kernel);
                save_groups(
                    &k,
                    &at.me,
                    &left,
                    then(move |err: Option<String>| async move {
                        match err {
                            Some(e) => done(refused(&worker, action, e)).await,
                            None => done(reply).await,
                        }
                    }),
                )
                .await;
            }),
        )
        .await;
}

/// The dispatcher bundle: `control`.
#[derive(Default)]
pub struct DispatcherBundle;

#[async_trait::async_trait]
impl fantastic_kernel::bundle::Handler for DispatcherBundle {
    type Call = verbs::Call;

    fn name(&self) -> &str {
        HANDLER_MODULE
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

    async fn handle(
        &self,
        agent_id: &fantastic_kernel::AgentId,
        call: Self::Call,
        kernel: &Arc<fantastic_kernel::Kernel>,
    ) -> Result<fantastic_kernel::bundle::Reply, fantastic_kernel::bundle::BundleError> {
        let a = match call {
            verbs::Call::Reflect(_) => {
                return Ok(Some(json!({"id": agent_id.as_str(), "sentence": MAN})))
            }
            verbs::Call::Control(a) => a,
        };
        let meta = kernel
            .resolve_target(agent_id.as_str())
            .map(|e| e.record().meta)
            .unwrap_or_default();
        let node = a.node.clone();
        let action = a.action;
        let reply = control_reply(&node, action, a.confirm);
        if reply["sent"] != json!(true) {
            return Ok(Some(reply));
        }
        if action == verbs::ControlAction::HandTask
            && a.task.as_deref().unwrap_or("").trim().is_empty()
        {
            return Ok(Some(
                json!({"error": "team_dispatcher: hand_task needs a task", "sent": false}),
            ));
        }
        // every action below is a call (#795): the verb defers its settle and the flow's
        // last step settles it
        let peers: Arc<dyn Peers> = Arc::new(KernelPeers(Arc::clone(kernel)));
        let at = Membership {
            kernel: Arc::clone(kernel),
            peers: Arc::clone(&peers),
            me: agent_id.as_str().to_string(),
            bundles: meta
                .get("bundles")
                .and_then(Value::as_str)
                .map(str::to_string),
            groups: groups_of(&meta),
        };
        let started = crate::peers::reply_later(kernel, move |done| async move {
            match action {
                verbs::ControlAction::HandTask => {
                    let task = a.task.as_deref().unwrap_or("").trim().to_string();
                    let to = node.clone();
                    peers
                        .ask(
                            &to,
                            json!({"type": "send", "text": format!("task {task}")}),
                            then(move |peer: Value| async move {
                                done(relayed(reply, &node, action.as_str(), peer)).await;
                            }),
                        )
                        .await;
                }
                verbs::ControlAction::AddWorker => {
                    add_worker(at, node, (a.id, a.template), reply, done).await
                }
                verbs::ControlAction::RemoveWorker => remove_worker(at, node, reply, done).await,
                _ => {
                    // The node's own answer decides: a refusal or no reply is not "sent".
                    let to = node.clone();
                    peers
                        .ask(
                            &to,
                            json!({"type": action.as_str()}),
                            then(move |peer: Value| async move {
                                done(relayed(reply, &node, action.as_str(), peer)).await;
                            }),
                        )
                        .await;
                }
            }
        })
        .await;
        match started {
            Ok(()) => Ok(None),
            Err(refused) => Ok(Some(refused)),
        }
    }
}

/// The descriptions of this crate's verb and record schemas, by key (#760).
pub(crate) static SCHEMA_TEXTS: fantastic_kernel::texts::Texts =
    fantastic_kernel::texts::Texts::new(include_str!("dispatcher/res/schema.txt"));

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_boot::{as_caller, boot_at, Booted, Seed};
    use fantastic_kernel::bootstrap::DEFAULT_ROOT_ID;

    #[test]
    fn stop_without_confirm_asks_first() {
        let r = control_reply("w1", verbs::ControlAction::Stop, false);
        assert_eq!(r["sent"], json!(false));
        assert!(r["question"].as_str().is_some());
    }

    fn groups_a() -> BTreeMap<String, Vec<String>> {
        let mut g = BTreeMap::new();
        g.insert("A".to_string(), vec!["w1".to_string()]);
        g
    }

    #[test]
    fn control_sends_start_and_pause_and_stop_with_confirm() {
        for action in [verbs::ControlAction::Start, verbs::ControlAction::Pause] {
            assert_eq!(control_reply("w1", action, false)["sent"], json!(true));
        }
        let stop = control_reply("w1", verbs::ControlAction::Stop, true);
        assert_eq!(stop["sent"], json!(true), "{stop}");
        assert_eq!(stop["action"], json!("stop"));
    }

    #[test]
    fn control_accepts_hand_task_add_and_remove_worker() {
        for action in [
            verbs::ControlAction::HandTask,
            verbs::ControlAction::AddWorker,
        ] {
            assert_eq!(
                control_reply("w1", action, false)["sent"],
                json!(true),
                "{action:?}"
            );
        }
        let r = control_reply("w1", verbs::ControlAction::RemoveWorker, true);
        assert_eq!(r["sent"], json!(true), "{r}");
        assert_eq!(r["action"], "remove_worker");
    }

    #[test]
    fn remove_worker_without_confirm_asks_first() {
        let r = control_reply("w1", verbs::ControlAction::RemoveWorker, false);
        assert_eq!(r["sent"], json!(false));
        assert!(r["question"].as_str().unwrap().contains("w1"), "{r}");
    }

    #[test]
    fn groups_with_adds_a_member_and_refuses_unknown_group_or_duplicate() {
        let g = groups_a();
        let out = groups_with(&g, "A", "w9").unwrap();
        assert_eq!(out["A"], vec!["w1".to_string(), "w9".to_string()]);
        assert_eq!(g["A"], vec!["w1".to_string()], "the input is not changed");
        assert!(groups_with(&g, "nope", "w9")
            .unwrap_err()
            .contains("unknown group"));
        assert!(groups_with(&g, "A", "w1").unwrap_err().contains("already"));
    }

    #[test]
    fn groups_without_removes_a_member_everywhere() {
        let mut g = groups_a();
        g.insert("B".to_string(), vec!["w1".to_string(), "w2".to_string()]);
        let out = groups_without(&g, "w1");
        assert!(out["A"].is_empty());
        assert_eq!(out["B"], vec!["w2".to_string()]);
    }

    #[test]
    fn fleet_of_reads_a_count_and_ignores_errors() {
        assert_eq!(
            fleet_of(&json!({"running": 1})),
            Some(json!({"running": 1}))
        );
        assert_eq!(fleet_of(&json!({"error": "x", "running": 1})), None);
        assert_eq!(fleet_of(&json!({})), None);
    }

    const PROBE: &str = "probe_test.tools";

    type Seen = Arc<std::sync::Mutex<Vec<Value>>>;

    /// What each folder's probe has been sent, by the kernel's work dir (an `Extra` is a
    /// plain fn and carries no state).
    static SEEN: std::sync::Mutex<BTreeMap<std::path::PathBuf, Seen>> =
        std::sync::Mutex::new(BTreeMap::new());

    fn register_probe(reg: &mut fantastic_kernel::BundleRegistry) {
        reg.register(PROBE, ProbeBundle);
    }

    /// Records every message it gets. It refuses `pause` as an unknown verb.
    struct ProbeBundle;

    fantastic_kernel::stand_in_verbs!(probe_verbs { StartV "start" {}, PauseV "pause" {}, StopV "stop" {}, SendV "send" { text: Option<String> } });

    #[async_trait::async_trait]
    impl fantastic_kernel::bundle::Handler for ProbeBundle {
        stand_in_body!(probe_verbs);

        fn name(&self) -> &str {
            PROBE
        }

        async fn handle(
            &self,
            _agent_id: &fantastic_kernel::AgentId,
            call: Self::Call,
            kernel: &Arc<fantastic_kernel::Kernel>,
        ) -> Result<fantastic_kernel::bundle::Reply, fantastic_kernel::bundle::BundleError>
        {
            let payload = &call.payload();
            let seen = SEEN
                .lock()
                .unwrap()
                .get(&kernel.work_dir().unwrap())
                .cloned();
            if let Some(seen) = seen {
                seen.lock().unwrap().push(payload.clone());
            }
            if payload["type"] == json!("pause") {
                return Ok(Some(json!({"error": "no such verb"})));
            }
            Ok(Some(json!({"ok": true})))
        }
    }

    async fn op(kernel: &Arc<fantastic_kernel::Kernel>, to: &str, payload: Value) -> Value {
        fantastic_kernel::test_support::send_settled(
            kernel,
            vec![fantastic_kernel::Item::new(to, payload)],
        )
        .await
        .remove(0)
        .result
    }

    /// A kernel booted with the probe registered, and a dispatcher whose line on the probe
    /// lets it call it.
    async fn kernel_with_probe(dir: &std::path::Path, seen: Seen) -> Booted {
        SEEN.lock().unwrap().insert(dir.to_path_buf(), seen);
        let kernel = boot_at(dir, Seed::Stock, &[register_probe], None).await;
        for item in [
            json!({"type": "create_agent", "parent_id": DEFAULT_ROOT_ID, "id": "probe", "handler_module": PROBE}),
            json!({"type": "create_agent", "parent_id": DEFAULT_ROOT_ID, "id": "dispatcher",
                "handler_module": HANDLER_MODULE, "can": {"probe": {"call": ["*"]}}}),
        ] {
            let r = op(&kernel, DEFAULT_ROOT_ID, item).await;
            assert!(r.get("error").is_none(), "{r}");
        }
        kernel
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn control_via_kernel_does_not_relay_an_unknown_action() {
        let dir = tempfile::TempDir::new().unwrap();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let kernel = kernel_with_probe(dir.path(), seen.clone()).await;
        let out = op(
            &kernel,
            "dispatcher",
            json!({"type": "control", "node": "probe", "action": "frobnicate"}),
        )
        .await;
        assert_eq!(out["reason"], json!("bad_arg"), "{out}");
        assert!(
            seen.lock().unwrap().is_empty(),
            "{:?}",
            seen.lock().unwrap()
        );
        kernel.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn control_via_kernel_reports_a_peer_refusal() {
        let dir = tempfile::TempDir::new().unwrap();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let kernel = kernel_with_probe(dir.path(), seen.clone()).await;
        let out = op(
            &kernel,
            "dispatcher",
            json!({"type": "control", "node": "probe", "action": "pause"}),
        )
        .await;
        assert_eq!(out["sent"], json!(false), "{out}");
        assert!(
            out["error"].as_str().unwrap_or("").contains("no such verb"),
            "{out}"
        );
        kernel.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn control_via_kernel_stop_needs_confirm_then_reaches_the_node() {
        let dir = tempfile::TempDir::new().unwrap();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let kernel = kernel_with_probe(dir.path(), seen.clone()).await;
        let asked = op(
            &kernel,
            "dispatcher",
            json!({"type": "control", "node": "probe", "action": "stop"}),
        )
        .await;
        assert_eq!(asked["sent"], json!(false), "{asked}");
        assert!(asked["question"].as_str().is_some(), "{asked}");
        assert!(seen.lock().unwrap().is_empty());
        let done = op(
            &kernel,
            "dispatcher",
            json!({"type": "control", "node": "probe", "action": "stop", "confirm": true}),
        )
        .await;
        assert_eq!(done["sent"], json!(true), "{done}");
        assert_eq!(*seen.lock().unwrap(), vec![json!({"type": "stop"})]);
        kernel.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_caller_without_a_line_on_the_node_is_refused_by_the_kernel() {
        let dir = tempfile::TempDir::new().unwrap();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let kernel = kernel_with_probe(dir.path(), seen.clone()).await;
        assert!(fantastic_kernel::test_support::revoke(
            &kernel,
            "dispatcher",
            "probe"
        ));
        let out = op(
            &kernel,
            "dispatcher",
            json!({"type": "control", "node": "probe", "action": "start"}),
        )
        .await;
        assert_eq!(out["sent"], json!(false), "{out}");
        assert!(seen.lock().unwrap().is_empty());
        kernel.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn hand_task_needs_a_task_text() {
        let dir = tempfile::TempDir::new().unwrap();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let kernel = kernel_with_probe(dir.path(), seen.clone()).await;
        for payload in [
            json!({"type": "control", "node": "probe", "action": "hand_task"}),
            json!({"type": "control", "node": "probe", "action": "hand_task", "task": "  "}),
        ] {
            let out = op(&kernel, "dispatcher", payload).await;
            assert_eq!(out["sent"], json!(false), "{out}");
            assert!(
                out["error"].as_str().unwrap().contains("needs a task"),
                "{out}"
            );
        }
        assert!(seen.lock().unwrap().is_empty());
        kernel.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn control_via_kernel_hand_task_reaches_the_worker() {
        let dir = tempfile::TempDir::new().unwrap();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let kernel = kernel_with_probe(dir.path(), seen.clone()).await;
        let out = op(
            &kernel,
            "dispatcher",
            json!({"type": "control", "node": "probe", "action": "hand_task", "task": "fix r#5"}),
        )
        .await;
        assert_eq!(out["sent"], json!(true), "{out}");
        assert_eq!(
            *seen.lock().unwrap(),
            vec![json!({"type": "send", "text": "task fix r#5"})]
        );
        kernel.stop().await;
    }

    /// A kernel with a dispatcher (`bundles` naming the registry, and its `reflect` line on it;
    /// a create line on itself and lines on the stock store and the tier's provider `prov`, the
    /// lines it hands its workers), a bundles registry whose `tiers` field holds the tier `t`, and one group `g`
    /// with `w1`.
    async fn kernel_with_groups(dir: &std::path::Path) -> Booted {
        let kernel = boot_at(dir, Seed::Stock, &[], None).await;
        for item in [
            json!({"type": "create_agent", "parent_id": DEFAULT_ROOT_ID, "id": "prov",
                "handler_module": "ai_chat.tools"}),
            json!({"type": "create_agent", "parent_id": DEFAULT_ROOT_ID, "id": "dispatcher",
                "handler_module": HANDLER_MODULE, "bundles": "bundles", "groups": {"g": ["w1"]},
                "can": {"dispatcher": {"create": {"who": ["*"], "what": "*"}},
                        "memory": {"call": ["append", "read", "search"]},
                        "prov": {"call": ["complete", "watch", "models"]},
                        "bundles": {"call": ["reflect"]}}}),
            json!({"type": "create_agent", "parent_id": DEFAULT_ROOT_ID, "id": "bundles",
                "handler_module": "agentic_resources.tools",
                "tiers": {"t": {"handler_module": "ai_chat.tools", "model": "m",
                    "provider_id": "prov", "memory_store_id": "memory"}}}),
        ] {
            let o = op(&kernel, DEFAULT_ROOT_ID, item).await;
            assert!(o.get("error").is_none(), "{o}");
        }
        kernel
    }

    fn meta_of(kernel: &Arc<fantastic_kernel::Kernel>, id: &str) -> serde_json::Map<String, Value> {
        kernel
            .resolve_target(id)
            .map(|a| a.record().meta)
            .unwrap_or_default()
    }

    /// The tiers are the registry's: the dispatcher reads them by a `reflect` call, under its own
    /// line. Without that line the call is refused and no worker is made.
    #[tokio::test(flavor = "multi_thread")]
    async fn add_worker_reads_the_tiers_by_a_call_under_the_dispatchers_line() {
        let dir = tempfile::TempDir::new().unwrap();
        let kernel = kernel_with_groups(dir.path()).await;
        let mut can = meta_of(&kernel, "dispatcher")["can"].clone();
        can.as_object_mut().unwrap().remove("bundles");
        let up = op(&kernel, DEFAULT_ROOT_ID, json!({"type": "update_agent", "id": "dispatcher", "can": can})).await;
        assert!(up.get("error").is_none(), "{up}");
        let out = op(&kernel, "dispatcher", json!({"type": "control", "node": "g", "action": "add_worker", "id": "w2", "template": "t"})).await;
        assert_eq!(out["sent"], json!(false), "{out}");
        assert!(!kernel.exists("w2"));
        assert_eq!(meta_of(&kernel, "dispatcher")["groups"], json!({"g": ["w1"]}));
        kernel.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn control_via_kernel_add_worker_creates_the_agent_under_the_dispatcher_and_lists_it() {
        let dir = tempfile::TempDir::new().unwrap();
        let kernel = kernel_with_groups(dir.path()).await;
        let out = op(&kernel, "dispatcher", json!({"type": "control", "node": "g", "action": "add_worker", "id": "w2", "template": "t"})).await;
        // An unknown template and a duplicate id are refused, nothing is created.
        let bad = op(&kernel, "dispatcher", json!({"type": "control", "node": "g", "action": "add_worker", "id": "w3", "template": "nope"})).await;
        let dup = op(&kernel, "dispatcher", json!({"type": "control", "node": "g", "action": "add_worker", "id": "w1", "template": "t"})).await;
        assert_eq!(out["sent"], json!(true), "{out}");
        assert_eq!(bad["sent"], json!(false), "{bad}");
        assert!(bad["error"].as_str().unwrap().contains("no tier"), "{bad}");
        assert_eq!(dup["sent"], json!(false), "{dup}");
        assert!(kernel.exists("w2"));
        assert!(!kernel.exists("w2_memory"));
        assert!(!kernel.exists("w3"));
        assert_eq!(
            kernel
                .resolve_target("w2")
                .unwrap()
                .parent_id
                .as_ref()
                .unwrap()
                .as_str(),
            "dispatcher"
        );
        assert_eq!(
            meta_of(&kernel, "dispatcher")["groups"],
            json!({"g": ["w1", "w2"]})
        );
        let w = meta_of(&kernel, "w2");
        assert_eq!(w["memory_store_id"], json!("memory"));
        assert_eq!(
            w["can"],
            json!({"memory": {"call": ["append", "read", "search"]},
                   "prov": {"call": ["complete", "watch", "models"]}}),
            "its lines on the tier's store and provider, nothing else"
        );
        // the dispatcher steers its own child by position
        let stop = op(
            &kernel,
            "dispatcher",
            json!({"type": "control", "node": "w2", "action": "stop", "confirm": true}),
        )
        .await;
        assert!(
            !stop["error"].to_string().contains("unknown_agent"),
            "{stop}"
        );
        kernel.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn add_worker_without_the_store_is_refused_and_leaves_no_worker() {
        let dir = tempfile::TempDir::new().unwrap();
        let kernel = kernel_with_groups(dir.path()).await;
        let gone = op(
            &kernel,
            "kernel",
            json!({"type": "delete_agent", "id": "memory"}),
        )
        .await;
        assert!(gone.get("error").is_none(), "{gone}");
        let out = op(&kernel, "dispatcher", json!({"type": "control", "node": "g", "action": "add_worker", "id": "w2", "template": "t"})).await;
        assert_eq!(out["sent"], json!(false), "{out}");
        assert!(
            out["error"]
                .as_str()
                .unwrap()
                .contains("the store agent `memory` does not exist"),
            "{out}"
        );
        assert!(!kernel.exists("w2"));
        assert_eq!(
            meta_of(&kernel, "dispatcher")["groups"],
            json!({"g": ["w1"]})
        );
        kernel.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn control_via_kernel_remove_worker_deletes_it_keeps_the_store_and_drops_it_from_the_groups(
    ) {
        let dir = tempfile::TempDir::new().unwrap();
        let kernel = kernel_with_groups(dir.path()).await;
        let made = op(&kernel, DEFAULT_ROOT_ID, json!({"type": "create_agent", "parent_id": "dispatcher", "id": "w1", "handler_module": "ram_store.tools"})).await;
        assert!(made.get("error").is_none(), "{made}");
        let asked = op(
            &kernel,
            "dispatcher",
            json!({"type": "control", "node": "w1", "action": "remove_worker"}),
        )
        .await;
        assert!(asked["question"].as_str().is_some(), "{asked}");
        assert!(kernel.exists("w1"));
        let out = op(
            &kernel,
            "dispatcher",
            json!({"type": "control", "node": "w1", "action": "remove_worker", "confirm": true}),
        )
        .await;
        assert_eq!(out["sent"], json!(true), "{out}");
        assert!(!kernel.exists("w1"));
        assert!(kernel.exists("memory"));
        assert_eq!(meta_of(&kernel, "dispatcher")["groups"], json!({"g": []}));
        // as_caller is the page leg's stand-in elsewhere; here: nobody else may remove it
        let _ = as_caller;
        kernel.stop().await;
    }
}

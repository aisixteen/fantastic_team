//! TEAM NOTICE: when an AI agent (an AI chat, by its handler's base) or a bridge to another
//! kernel is added under a lead, or removed from it, that lead and the AI agent added get the team's structure (who leads, every member
//! with its parent and bundle). A create sends nothing, so
//! without it a member cannot tell whom it reports to. Nobody else is told: a message starts a
//! pass over the reader's whole conversation, and a colleague that came or went is no work for
//! it. A start tells nobody, for the same reason: what a restart wakes is the cadencer's wakes.
//!
//! The cadencer runs it: one tap on the kernel's state stream (`added` / `removed`),
//! a short debounce so a burst of creates is one notice, and the lead's subtree. The
//! cadencer's own lines decide whom it may tell (grant model v9).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use fantastic_kernel::{AgentId, Item, Kernel, SubscriberToken};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// A burst of adds and removes within this is one notice per lead.
pub const DEBOUNCE: Duration = Duration::from_millis(1000);

/// The bundles of a bridge to another kernel.
const BRIDGES: [&str; 2] = ["ws_bridge.tools", "relay_connector.tools"];

/// One change seen on the state stream: `added` (with its parent) or `removed`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Change {
    Added { id: String, parent: String },
    Removed { id: String },
}

/// Whether a handler is an AI chat: the handler, or the base its bundle resolves to, is
/// `ai_chat.tools`. A provider is another bundle and takes no message.
pub(crate) fn is_chat(kernel: &Kernel, handler: Option<&str>) -> bool {
    handler.is_some_and(|h| {
        kernel.bundles.base_of(h) == fantastic_ai_core::chat_bundle::HANDLER_MODULE
    })
}

/// Whether a handler makes a member of a team: an AI chat, or a bridge (the agents of another
/// machine are reached through it).
fn is_member(kernel: &Kernel, handler: Option<&str>) -> bool {
    is_chat(kernel, handler)
        || handler.is_some_and(|h| BRIDGES.contains(&kernel.bundles.base_of(h).as_str()))
}

/// An AI agent: an AI chat, by its handler's base.
fn is_ai(kernel: &Kernel, id: &str) -> bool {
    kernel
        .resolve_target(id)
        .is_some_and(|a| is_chat(kernel, a.handler_module.as_deref()))
}

/// The leads whose team changed in `batch`, each with the members added to it. `parents` remembers each AI member's lead,
/// so a removal (its event names no parent) still finds it. A non-AI agent (a tool)
/// changes no team. `is_ai` says whether an agent is an AI, or `None` when it is gone
/// already: an agent added and removed before it was read may have been a member, so it is
/// counted (its lead is told its team as it is now; a tool that came and went that fast
/// costs one notice more, a member that did is never missed).
pub(crate) fn leads_of(
    batch: Vec<Change>,
    parents: &mut BTreeMap<String, String>,
    is_member: impl Fn(&str) -> Option<bool>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut leads: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for c in batch {
        match c {
            Change::Added { id, parent } => {
                if is_member(&id) != Some(false) {
                    parents.insert(id.clone(), parent.clone());
                    leads.entry(parent).or_default().insert(id);
                }
            }
            Change::Removed { id } => {
                if let Some(p) = parents.remove(&id) {
                    leads.entry(p).or_default();
                }
            }
        }
    }
    leads
}

/// Whether `id` is a member of a team, or `None` when it is gone.
fn member_now(kernel: &Kernel, id: &str) -> Option<bool> {
    kernel
        .resolve_target(id)
        .map(|a| is_member(kernel, a.handler_module.as_deref()))
}

/// A member of a team: its id, its parent and its bundle (its `handler_module`).
pub(crate) type Member = (String, String, String);

/// The AI agents and the bridges in `lead`'s subtree (the lead itself not included).
pub(crate) fn members(kernel: &Kernel, lead: &str) -> Vec<Member> {
    let Some(a) = kernel.resolve_target(lead) else {
        return Vec::new();
    };
    // the subtree, depth first, in creation order
    let mut ids = Vec::new();
    let mut stack: Vec<AgentId> = a.child_ids().into_iter().rev().collect();
    while let Some(id) = stack.pop() {
        if let Some(c) = kernel.resolve_target(id.as_str()) {
            stack.extend(c.child_ids().into_iter().rev());
        }
        ids.push(id.0);
    }
    ids.into_iter()
        .filter_map(|id| {
            let a = kernel.resolve_target(&id)?;
            if !is_member(kernel, a.handler_module.as_deref()) {
                return None;
            }
            let parent = a
                .parent_id
                .as_ref()
                .map(|p| p.0.clone())
                .unwrap_or_default();
            let bundle = a.handler_module.clone().unwrap_or_default();
            Some((id, parent, bundle))
        })
        .collect()
}

/// The notice text: who leads the team, and each member with its parent and bundle.
pub(crate) fn message(lead: &str, members: &[Member]) -> String {
    let mut s = format!(
        "[team] The team of `{lead}` changed. `{lead}` leads it. Report to your parent (below) \
         with `send` when you are done.\nMembers:"
    );
    if members.is_empty() {
        s.push_str(" none");
    }
    for (id, parent, bundle) in members {
        let bundle = if bundle.is_empty() {
            String::new()
        } else {
            format!(" ({bundle})")
        };
        s.push_str(&format!("\n- `{id}`{bundle}, parent `{parent}`"));
    }
    s
}

/// Who gets `lead`'s notice and what it says: the lead (when it is an AI) and each of `added`
/// that is still a member (a bridge takes no message), one text for all. Empty when there is nobody to tell.
pub(crate) fn plan(kernel: &Kernel, lead: &str, added: &BTreeSet<String>) -> (Vec<String>, String) {
    if !kernel.exists(lead) {
        return (Vec::new(), String::new());
    }
    let ms = members(kernel, lead);
    let mut to: Vec<String> = ms
        .iter()
        .map(|m| m.0.clone())
        .filter(|id| added.contains(id) && is_ai(kernel, id))
        .collect();
    if is_ai(kernel, lead) {
        to.insert(0, lead.to_string());
    }
    (to, message(lead, &ms))
}

/// Whether the cadencer `me` tells `lead`'s team: `lead` is in its scope (its parent's subtree)
/// and no cadencer sits nearer to it, as with the digests.
fn serves(kernel: &Kernel, me: &str, lead: &str) -> bool {
    let mut at = kernel.resolve_target(lead);
    while let Some(a) = at {
        let below = a.child_ids();
        if below.iter().any(|c| c.as_str() == me) {
            return true;
        }
        if below.iter().any(|c| {
            kernel.resolve_target(c.as_str()).is_some_and(|c| {
                c.handler_module.as_deref() == Some(crate::cadencer::HANDLER_MODULE)
            })
        }) {
            return false;
        }
        at = a
            .parent_id
            .as_ref()
            .and_then(|p| kernel.resolve_target(p.as_str()));
    }
    false
}

async fn notify(kernel: &Arc<Kernel>, me: &str, lead: &str, added: &BTreeSet<String>) {
    let (to, text) = plan(kernel, lead, added);
    if to.is_empty() {
        return;
    }
    // fire and forget: each notice is a call whose settle nobody needs
    let items = to
        .into_iter()
        .map(|id| {
            Item::new(
                AgentId::from(id.as_str()),
                json!({"type": "send", "text": text, "client_id": me}),
            )
        })
        .collect();
    let _acks = kernel.send(items).await;
}

/// Tap the state stream and send each changed team its notice, debounced. Returns the
/// tap and its task; the caller keeps them so the tap is started once per cadencer and ends
/// with it. It runs as the code
/// that starts it (the cadencer's boot): its notices are the cadencer's calls, and name the
/// cadencer `me` as their client.
pub fn start(kernel: &Arc<Kernel>, me: &str) -> (SubscriberToken, JoinHandle<()>) {
    let me = me.to_string();
    let (tx, mut rx) = mpsc::unbounded_channel::<Change>();
    // The tap only queues: the kernel is not touched from inside its own publish.
    let token = kernel.add_state_subscriber(Arc::new(move |ev: &Value, _body| {
        let id = ev
            .get("agent_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let change = match ev.get("kind").and_then(Value::as_str) {
            Some("added") => ev
                .get("parent_id")
                .and_then(Value::as_str)
                .map(|p| Change::Added {
                    id,
                    parent: p.to_string(),
                }),
            Some("removed") => Some(Change::Removed { id }),
            _ => None,
        };
        if let Some(c) = change {
            let _ = tx.send(c);
        }
    }));
    let weak = Arc::downgrade(kernel);
    let task = fantastic_kernel::spawn_inherit(async move {
        // the members that exist already, so their removal is seen too
        let mut parents: BTreeMap<String, String> = match weak.upgrade() {
            Some(k) => k
                .agent_ids()
                .into_iter()
                .filter_map(|id| k.resolve_target(id.as_str()))
                .filter(|a| is_member(&k, a.handler_module.as_deref()))
                .filter_map(|a| Some((a.id.0.clone(), a.parent_id.as_ref()?.0.clone())))
                .collect(),
            None => return,
        };
        // EACH CHANGE IS READ THE MOMENT IT ARRIVES: whether the agent is a member (and so
        // whose team it changes) is looked up then, while it still exists. Only the notice
        // waits (the debounce), so an agent added and removed inside one window (a worker
        // created, done and deleted within it) still changes its lead's team.
        while let Some(first) = rx.recv().await {
            let Some(k) = weak.upgrade() else { return };
            let mut leads = leads_of(vec![first], &mut parents, |id| member_now(&k, id));
            drop(k);
            let window = tokio::time::Instant::now() + DEBOUNCE;
            while let Ok(Some(c)) = tokio::time::timeout_at(window, rx.recv()).await {
                let Some(k) = weak.upgrade() else { return };
                for (lead, added) in leads_of(vec![c], &mut parents, |id| member_now(&k, id)) {
                    leads.entry(lead).or_default().extend(added);
                }
            }
            let Some(k) = weak.upgrade() else { return };
            // a team is an AI lead and its subtree: a change under a non-AI agent (the user) tells nobody
            for (lead, added) in leads {
                if is_ai(&k, &lead) && serves(&k, &me, &lead) {
                    notify(&k, &me, &lead, &added).await;
                }
            }
        }
    });
    (token, task)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::test_boot::{boot_at, Booted, Seed};
    use fantastic_kernel::bootstrap::DEFAULT_ROOT_ID;

    #[test]
    fn leads_of_takes_ai_adds_and_known_removes_only() {
        let mut parents = BTreeMap::new();
        let ai = |id: &str| Some(id.starts_with("ai"));
        let told = |of: &[(&str, &str)]| -> BTreeMap<String, BTreeSet<String>> {
            of.iter()
                .map(|(l, a)| (l.to_string(), BTreeSet::from([a.to_string()])))
                .collect()
        };
        let leads = leads_of(
            vec![
                Change::Added {
                    id: "ai1".into(),
                    parent: "L".into(),
                },
                Change::Added {
                    id: "tool".into(),
                    parent: "L2".into(),
                },
                Change::Added {
                    id: "ai2".into(),
                    parent: "M".into(),
                },
            ],
            &mut parents,
            ai,
        );
        assert_eq!(
            leads,
            told(&[("L", "ai1"), ("M", "ai2")]),
            "a tool changes no team"
        );
        let leads = leads_of(
            vec![
                Change::Removed { id: "ai1".into() },
                Change::Removed {
                    id: "unknown".into(),
                },
            ],
            &mut parents,
            ai,
        );
        assert_eq!(leads, BTreeMap::from([("L".to_string(), BTreeSet::new())]));
        assert!(!parents.contains_key("ai1"));
        // an agent gone before it was read (added and removed inside one window) is counted
        let leads = leads_of(
            vec![
                Change::Added {
                    id: "y".into(),
                    parent: "P".into(),
                },
                Change::Removed { id: "y".into() },
            ],
            &mut parents,
            |_: &str| None,
        );
        assert_eq!(leads, told(&[("P", "y")]));
        assert!(!parents.contains_key("y"));
    }

    #[test]
    fn message_names_the_lead_and_each_member_with_parent_and_bundle() {
        let m = message(
            "lead",
            &[
                ("w1".into(), "lead".into(), "worker".into()),
                ("w2".into(), "w1".into(), "ai_chat.tools".into()),
            ],
        );
        assert!(
            m.starts_with("[team] The team of `lead` changed. `lead` leads it."),
            "{m}"
        );
        assert!(m.contains("\n- `w1` (worker), parent `lead`"), "{m}");
        assert!(m.contains("\n- `w2` (ai_chat.tools), parent `w1`"), "{m}");
        assert!(message("x", &[]).ends_with("Members: none"));
    }

    /// WHO WAS SENT A NOTICE, kept as the rows land. The kernel's RAM rows are transient (its flusher
    /// removes a row once the store has it, and a settled call is not what it was), so a test that
    /// reads the rows afterwards sees a notice or not by the flusher's timing. This listens to the row
    /// tail from before the tap starts and keeps each notice (target, text), so what was heard stays.
    pub(crate) struct Heard {
        pub(crate) seen: Arc<std::sync::Mutex<Vec<(String, String)>>>,
        changed: tokio::sync::watch::Receiver<usize>,
    }

    impl Heard {
        pub(crate) fn listen(k: &Arc<Kernel>) -> Heard {
            let after = k.rows.ids().last().copied().unwrap_or(0);
            let mut tail = k.tail_rows(after);
            let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
            let (tx, changed) = tokio::sync::watch::channel(0usize);
            let keep = Arc::clone(&seen);
            tokio::spawn(async move {
                while let Some((_, row)) = tail.recv_row().await {
                    let text = serde_json::to_string(&row).unwrap_or_default();
                    if !text.contains("[team] The team of") {
                        continue;
                    }
                    let agent = row
                        .get("agent")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let n = {
                        let mut v = keep.lock().unwrap();
                        v.push((agent, text));
                        v.len()
                    };
                    let _ = tx.send(n);
                }
            });
            Heard { seen, changed }
        }

        /// Whether agent `id` was sent the team's notice.
        pub(crate) fn told(&self, id: &str) -> bool {
            self.seen.lock().unwrap().iter().any(|(a, _)| a == id)
        }

        /// What agent `id` was sent, one text per notice.
        pub(crate) fn texts(&self, id: &str) -> Vec<String> {
            let seen = self.seen.lock().unwrap();
            seen.iter()
                .filter(|(a, _)| a == id)
                .map(|(_, t)| t.clone())
                .collect()
        }

        /// Whether agent `id` was sent a notice that its team changed.
        fn told_changed(&self, id: &str) -> bool {
            let want = format!("[team] The team of `{id}` changed");
            self.seen
                .lock()
                .unwrap()
                .iter()
                .any(|(a, t)| a == id && t.contains(&want))
        }

        /// Wait until `cond` holds, re-checked on each notice heard; the 20 s bound is a failure
        /// guard only.
        pub(crate) async fn until(&mut self, cond: impl Fn(&Heard) -> bool) {
            let _ = tokio::time::timeout(Duration::from_secs(20), async {
                while !cond(self) {
                    if self.changed.changed().await.is_err() {
                        break;
                    }
                }
            })
            .await;
        }
    }

    /// Records: `L` (AI) → `a` (AI, worker), `t` (a tool) ; `a` → `c` (AI) ; and apart, `M` (AI) → `x` (AI).
    async fn tree() -> (tempfile::TempDir, Booted) {
        let dir = tempfile::tempdir().unwrap();
        let kernel = boot_at(dir.path(), Seed::Stock, &[], None).await;
        for (id, parent, handler) in [
            ("L", DEFAULT_ROOT_ID, "ai_chat.tools"),
            ("a", "L", "worker"),
            ("t", "L", "ram_store.tools"),
            ("c", "a", "ai_chat.tools"),
            ("M", DEFAULT_ROOT_ID, "ai_chat.tools"),
            ("x", "M", "ai_chat.tools"),
        ] {
            let mk = json!({"type": "create_agent", "id": id, "parent_id": parent, "handler_module": handler});
            let r = fantastic_kernel::test_support::send_settled(
                &kernel,
                vec![Item::new(DEFAULT_ROOT_ID, mk)],
            )
            .await
            .remove(0)
            .result;
            assert!(r.get("error").is_none(), "{id}: {r}");
        }
        (dir, kernel)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn plan_tells_the_lead_and_the_added_member_the_ai_subtree() {
        let (_dir, k) = tree().await;
        let added = |id: &str| BTreeSet::from([id.to_string()]);
        let (to, text) = plan(&k, "L", &added("a"));
        assert_eq!(to, ["L", "a"], "the lead, then the member added");
        assert!(
            text.contains("`a` (worker), parent `L`")
                && text.contains("`c` (ai_chat.tools), parent `a`"),
            "{text}"
        );
        assert!(!text.contains("`x`") && !text.contains("`t`"), "{text}");
        let (to, _) = plan(&k, "gone", &added("a"));
        assert!(to.is_empty());
        k.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_ai_added_under_a_lead_makes_the_tap_tell_that_lead_and_the_added_one_only() {
        let (_dir, k) = tree().await;
        let mk = json!({"type": "create_agent", "id": crate::tree::CADENCER_ID, "parent_id": DEFAULT_ROOT_ID,
            "handler_module": "ram_store.tools",
            "can": {"L": {"call": ["send"]}, "M": {"call": ["send"]}}});
        fantastic_kernel::test_support::send_settled(&k, vec![Item::new(DEFAULT_ROOT_ID, mk)])
            .await;
        // the tap runs as the cadencer that starts it (its boot, in production)
        let mut heard = Heard::listen(&k);
        let _tap = fantastic_kernel::test_support::as_agent(crate::tree::CADENCER_ID, async {
            Some(start(&k, crate::tree::CADENCER_ID))
        })
        .await;
        let mk = json!({"type": "create_agent", "id": "b", "parent_id": "L", "handler_module": "ai_chat.tools"});
        fantastic_kernel::test_support::send_settled(&k, vec![Item::new(DEFAULT_ROOT_ID, mk)])
            .await;
        heard.until(|h| h.told("L") && h.told("b")).await;
        let told = |id: &str| heard.told(id);
        assert!(told("L") && told("b"), "the lead and the new member");
        assert!(
            !told("a") && !told("c"),
            "a message starts a pass: the others are left alone"
        );
        assert!(!told("M") && !told("x"), "another team");
        k.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_ai_added_and_removed_inside_one_window_still_tells_its_lead() {
        let (_dir, k) = tree().await;
        let mk = json!({"type": "create_agent", "id": crate::tree::CADENCER_ID, "parent_id": DEFAULT_ROOT_ID,
            "handler_module": "ram_store.tools",
            "can": {"L": {"call": ["send"]}, "M": {"call": ["send"]}}});
        fantastic_kernel::test_support::send_settled(&k, vec![Item::new(DEFAULT_ROOT_ID, mk)])
            .await;
        let mut heard = Heard::listen(&k);
        let _tap = fantastic_kernel::test_support::as_agent(crate::tree::CADENCER_ID, async {
            Some(start(&k, crate::tree::CADENCER_ID))
        })
        .await;
        // a worker created, done and deleted well inside one debounce window
        let mk = json!({"type": "create_agent", "id": "y", "parent_id": "M", "handler_module": "ai_chat.tools"});
        fantastic_kernel::test_support::send_settled(&k, vec![Item::new(DEFAULT_ROOT_ID, mk)])
            .await;
        let rm = json!({"type": "delete_agent", "id": "y"});
        fantastic_kernel::test_support::send_settled(&k, vec![Item::new(DEFAULT_ROOT_ID, rm)])
            .await;
        // the notice comes on the tap's own clock (the debounce): wait on the rows it lands
        heard.until(|h| h.told_changed("M")).await;
        assert!(
            heard.told_changed("M"),
            "M's team changed (y came and went) and M is told"
        );
        assert!(!heard.told_changed("L"), "L's team did not change");
        k.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn at_boot_no_team_is_told() {
        let (_dir, k) = tree().await;
        let mk = json!({"type": "create_agent", "id": crate::tree::CADENCER_ID, "parent_id": DEFAULT_ROOT_ID,
            "handler_module": "ram_store.tools",
            "can": {"L": {"call": ["send"]}, "M": {"call": ["send"]}}});
        fantastic_kernel::test_support::send_settled(&k, vec![Item::new(DEFAULT_ROOT_ID, mk)])
            .await;
        // the tap runs as the cadencer that starts it (its boot, in production)
        let mut heard = Heard::listen(&k);
        let _tap = fantastic_kernel::test_support::as_agent(crate::tree::CADENCER_ID, async {
            Some(start(&k, crate::tree::CADENCER_ID))
        })
        .await;
        // a change after the start is the first thing the tap tells
        let mk = json!({"type": "create_agent", "id": "y", "parent_id": "M", "handler_module": "ai_chat.tools"});
        fantastic_kernel::test_support::send_settled(&k, vec![Item::new(DEFAULT_ROOT_ID, mk)])
            .await;
        heard.until(|h| h.told_changed("M")).await;
        assert!(heard.told_changed("M"));
        assert!(
            ["L", "a", "c", "x"].iter().all(|i| !heard.told(i)),
            "a restart wakes no agent with a notice"
        );
        k.stop().await;
    }

    /// A cadencer tells the teams of its scope: a lead with a cadencer of its own is told by
    /// that one alone, so nobody is told twice.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_nested_cadencer_tells_its_leads_team_and_the_outer_one_does_not() {
        let (_dir, k) = tree().await;
        for (id, parent) in [("cad", "L"), ("cad_a", "a")] {
            let mk = json!({"type": "create_agent", "id": id, "parent_id": parent,
                "handler_module": crate::cadencer::HANDLER_MODULE});
            fantastic_kernel::test_support::send_settled(&k, vec![Item::new(DEFAULT_ROOT_ID, mk)])
                .await;
        }
        for (me, lead, want) in [
            ("cad", "L", true),
            ("cad", "a", false),
            ("cad", "c", false),
            ("cad_a", "a", true),
            ("cad_a", "c", true),
            ("cad_a", "L", false),
            ("cad", "M", false),
        ] {
            assert_eq!(serves(&k, me, lead), want, "{me} tells {lead}'s team");
        }
        k.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_agent_on_a_bundle_over_the_chat_is_a_member() {
        let (_dir, k) = tree().await;
        let mk = json!({"type": "create_agent", "id": "r", "parent_id": "L", "handler_module": "worker"});
        let r =
            fantastic_kernel::test_support::send_settled(&k, vec![Item::new(DEFAULT_ROOT_ID, mk)])
                .await
                .remove(0)
                .result;
        assert!(r.get("error").is_none(), "{r}");
        let (to, text) = plan(&k, "L", &BTreeSet::from(["r".to_string()]));
        assert!(to.contains(&"r".to_string()), "{to:?}");
        assert!(text.contains("`r`"), "{text}");
        assert!(members(&k, "L").iter().any(|m| m.0 == "r"));
        k.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_agent_with_only_a_provider_id_and_no_chat_is_not_told() {
        let (_dir, k) = tree().await;
        let mk = json!({"type": "create_agent", "id": "p1", "parent_id": "L", "handler_module": "ram_store.tools",
            "can": {"L": {"call": ["send"]}, "M": {"call": ["send"]}}});
        let r =
            fantastic_kernel::test_support::send_settled(&k, vec![Item::new(DEFAULT_ROOT_ID, mk)])
                .await
                .remove(0)
                .result;
        assert!(r.get("error").is_none(), "{r}");
        // a store has no `provider_id` of its own: set it after the create
        let mut stamp = serde_json::Map::new();
        stamp.insert("provider_id".into(), json!("p"));
        fantastic_kernel::test_support::update(&k, &fantastic_kernel::AgentId::from("p1"), stamp);
        let (to, text) = plan(&k, "L", &BTreeSet::from(["p1".to_string()]));
        assert!(!to.contains(&"p1".to_string()), "{to:?}");
        assert!(!text.contains("`p1`"), "{text}");
        k.stop().await;
    }

    /// A bridge reaches the agents of another machine: its coming and going changes the team of
    /// the lead it sits under, and that lead is told; the bridge itself takes no message.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_bridge_added_and_then_removed_is_told_to_its_lead() {
        let (_dir, k) = tree().await;
        let mk = json!({"type": "create_agent", "id": crate::tree::CADENCER_ID, "parent_id": DEFAULT_ROOT_ID,
            "handler_module": "ram_store.tools",
            "can": {"L": {"call": ["send"]}, "M": {"call": ["send"]}}});
        fantastic_kernel::test_support::send_settled(&k, vec![Item::new(DEFAULT_ROOT_ID, mk)])
            .await;
        let mut heard = Heard::listen(&k);
        let _tap = fantastic_kernel::test_support::as_agent(crate::tree::CADENCER_ID, async {
            Some(start(&k, crate::tree::CADENCER_ID))
        })
        .await;
        let mk = json!({"type": "create_agent", "id": "far", "parent_id": "L", "handler_module": "ws_bridge.tools",
            "transport": "ws", "host": "127.0.0.1", "port": 1});
        let made =
            fantastic_kernel::test_support::send_settled(&k, vec![Item::new(DEFAULT_ROOT_ID, mk)])
                .await
                .remove(0)
                .result;
        assert!(made.get("error").is_none(), "{made}");
        let line = "`far` (ws_bridge.tools), parent `L`";
        let notices = |h: &Heard, with: bool| {
            let seen = h.seen.lock().unwrap();
            seen.iter()
                .filter(|(a, t)| a == "L" && t.contains(line) == with)
                .count()
        };
        heard.until(|h| notices(h, true) > 0).await;
        assert!(notices(&heard, true) > 0, "the bridge added is told");
        let rm = json!({"type": "delete_agent", "id": "far"});
        fantastic_kernel::test_support::send_settled(&k, vec![Item::new(DEFAULT_ROOT_ID, rm)])
            .await;
        heard.until(|h| notices(h, false) > 0).await;
        assert!(notices(&heard, false) > 0, "the bridge removed is told");
        assert!(!heard.told("far") && !heard.told("a") && !heard.told("M"));
        k.stop().await;
    }
}

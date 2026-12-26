//! TEAM NOTICE: when an AI agent (an AI chat, by its handler's base) or a bridge to another
//! kernel is added under a lead, or removed from it, the AI agent added and that lead get the
//! change (which agents were added and which were removed) and the team's structure (who leads,
//! every member with its parent and bundle). A create sends nothing, so
//! without it a member cannot tell whom it reports to. A LEAD IS NOT TOLD WHAT IT DID ITSELF
//! (team #539): it knows, and a message starts a
//! pass over the reader's whole conversation; what somebody else changed is told. Nobody else is
//! told: a colleague that came or went is no work for
//! it. A start tells nobody, for the same reason: what a restart wakes is the cadencer's wakes.
//!
//! The cadencer runs it: one tap on the kernel's state stream (`added` / `removed`),
//! a short debounce so a burst of creates is one notice, and the lead's subtree. The
//! cadencer's own lines decide whom it may tell (grant model v9). WHO MADE A CHANGE is the origin
//! of the call that publishes it, or, for an agent the registry makes, the agent that asked the
//! registry for it ([`Makes`]).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use fantastic_kernel::{AgentId, Item, Kernel, SubscriberToken};
use serde_json::{json, Value};
use team_agentic_resources::makes::Makes;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// A burst of adds and removes within this is one notice per lead.
pub const DEBOUNCE: Duration = Duration::from_millis(1000);

/// The notice's texts (#760).
static TEXTS: fantastic_kernel::texts::Texts =
    fantastic_kernel::texts::Texts::new(include_str!("res/team_notice.txt"));

/// The bundles of a bridge to another kernel.
const BRIDGES: [&str; 2] = ["ws_bridge.tools", "relay_connector.tools"];

/// One change seen on the state stream: `added` (with its parent) or `removed`, and the agent
/// that made it (`by`; none for the operator).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Change {
    Added {
        id: String,
        parent: String,
        by: Option<String>,
    },
    Removed {
        id: String,
        by: Option<String>,
    },
}

/// An agent a team gained or lost: its id, its bundle (empty when it was gone before it was
/// read) and the agent that made the change.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Seen {
    id: String,
    bundle: String,
    by: Option<String>,
}

/// What changed in one lead's team within one window, in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Changes {
    added: Vec<Seen>,
    removed: Vec<Seen>,
}

impl Changes {
    fn extend(&mut self, more: Changes) {
        self.added.extend(more.added);
        self.removed.extend(more.removed);
    }

    /// The changes `who` did not make.
    fn not_by(&self, who: &str) -> Changes {
        let theirs = |of: &[Seen]| {
            of.iter()
                .filter(|s| s.by.as_deref() != Some(who))
                .cloned()
                .collect()
        };
        Changes {
            added: theirs(&self.added),
            removed: theirs(&self.removed),
        }
    }

    fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty()
    }
}

/// What an agent is when its add is read.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Look {
    /// A member of a team, on this bundle.
    Member(String),
    /// No member: a tool.
    Tool,
    /// Gone already.
    Gone,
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

/// The members known: each one's lead and bundle.
type Known = BTreeMap<String, (String, String)>;

/// The leads whose team changed in `batch`, each with what changed. `known` remembers each AI
/// member's lead and bundle,
/// so a removal (its event names neither) still finds them. A non-AI agent (a tool)
/// changes no team. An agent gone before it was read (added and removed at once) may have been a
/// member, so it is
/// counted (a tool that came and went that fast
/// costs one notice more, a member that did is never missed).
pub(crate) fn leads_of(
    batch: Vec<Change>,
    known: &mut Known,
    look: impl Fn(&str) -> Look,
) -> BTreeMap<String, Changes> {
    let mut leads: BTreeMap<String, Changes> = BTreeMap::new();
    for c in batch {
        match c {
            Change::Added { id, parent, by } => {
                let bundle = match look(&id) {
                    Look::Tool => continue,
                    Look::Member(b) => b,
                    Look::Gone => String::new(),
                };
                known.insert(id.clone(), (parent.clone(), bundle.clone()));
                let team = leads.entry(parent).or_default();
                team.added.push(Seen { id, bundle, by });
            }
            Change::Removed { id, by } => {
                if let Some((parent, bundle)) = known.remove(&id) {
                    let team = leads.entry(parent).or_default();
                    team.removed.push(Seen { id, bundle, by });
                }
            }
        }
    }
    leads
}

/// What `id` is to a team now.
fn look_now(kernel: &Kernel, id: &str) -> Look {
    match kernel.resolve_target(id) {
        None => Look::Gone,
        Some(a) if is_member(kernel, a.handler_module.as_deref()) => {
            Look::Member(a.handler_module.clone().unwrap_or_default())
        }
        Some(_) => Look::Tool,
    }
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

/// An agent as the notice names it: its id and its bundle.
fn named(id: &str, bundle: &str) -> String {
    if bundle.is_empty() {
        format!("`{id}`")
    } else {
        format!("`{id}` ({bundle})")
    }
}

/// The notice text: whose team changed, which agents were added and which removed, for the agent
/// added (`report`) whom to report to, and each member with its parent and bundle.
pub(crate) fn message(lead: &str, changes: &Changes, members: &[Member], report: bool) -> String {
    let mut lines = vec![TEXTS.render("changed", &[("lead", lead)])];
    for (key, of) in [("added", &changes.added), ("removed", &changes.removed)] {
        if !of.is_empty() {
            let names: Vec<String> = of.iter().map(|s| named(&s.id, &s.bundle)).collect();
            lines.push(TEXTS.render(key, &[("names", &names.join(", "))]));
        }
    }
    if report {
        lines.push(TEXTS.text("report").to_string());
    }
    let mut list: String = members
        .iter()
        .map(|(id, parent, bundle)| format!("\n- {}, parent `{parent}`", named(id, bundle)))
        .collect();
    if list.is_empty() {
        list = " none".to_string();
    }
    lines.push(TEXTS.render("members", &[("members", &list)]));
    lines.join("\n")
}

/// Who gets a notice of `lead`'s team and what each is told: the lead (when it is an AI) the
/// changes it did not make itself, nothing when it made them all; each agent added that is still
/// a member (a bridge takes no message) all of them, and whom it reports to. Empty when there is
/// nobody to tell.
pub(crate) fn plan(kernel: &Kernel, lead: &str, changes: &Changes) -> Vec<(String, String)> {
    if !kernel.exists(lead) {
        return Vec::new();
    }
    let ms = members(kernel, lead);
    let mut out = Vec::new();
    let theirs = changes.not_by(lead);
    if !theirs.is_empty() && is_ai(kernel, lead) {
        out.push((lead.to_string(), message(lead, &theirs, &ms, false)));
    }
    let added: BTreeSet<&str> = changes.added.iter().map(|s| s.id.as_str()).collect();
    let new = ms
        .iter()
        .filter(|m| added.contains(m.0.as_str()) && is_ai(kernel, &m.0));
    let text = message(lead, changes, &ms, true);
    out.extend(new.map(|m| (m.0.clone(), text.clone())));
    out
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

async fn notify(kernel: &Arc<Kernel>, me: &str, lead: &str, changes: &Changes) {
    let told = plan(kernel, lead, changes);
    if told.is_empty() {
        return;
    }
    // fire and forget: each notice is a call whose settle nobody needs
    let items = told
        .into_iter()
        .map(|(id, text)| {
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
    let makes = Makes::of(kernel);
    // The tap only queues: the kernel is not touched from inside its own publish. Who made the
    // change is read here, inside the call that publishes it.
    let token = kernel.add_state_subscriber(Arc::new(move |ev: &Value, _body| {
        let id = ev
            .get("agent_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let by = || {
            let who = makes.asker(&id).or_else(fantastic_kernel::current_origin)?;
            Some(who.as_str().to_string())
        };
        let change = match ev.get("kind").and_then(Value::as_str) {
            Some("added") => ev
                .get("parent_id")
                .and_then(Value::as_str)
                .map(|p| Change::Added {
                    by: by(),
                    id: id.clone(),
                    parent: p.to_string(),
                }),
            Some("removed") => Some(Change::Removed { by: by(), id }),
            _ => None,
        };
        if let Some(c) = change {
            let _ = tx.send(c);
        }
    }));
    let weak = Arc::downgrade(kernel);
    let task = fantastic_kernel::spawn_inherit(async move {
        // the members that exist already, so their removal is seen too
        let mut known: Known = match weak.upgrade() {
            Some(k) => k
                .agent_ids()
                .into_iter()
                .filter_map(|id| k.resolve_target(id.as_str()))
                .filter(|a| is_member(&k, a.handler_module.as_deref()))
                .filter_map(|a| {
                    let bundle = a.handler_module.clone().unwrap_or_default();
                    Some((a.id.0.clone(), (a.parent_id.as_ref()?.0.clone(), bundle)))
                })
                .collect(),
            None => return,
        };
        // EACH CHANGE IS READ THE MOMENT IT ARRIVES: whether the agent is a member (and so
        // whose team it changes) is looked up then, while it still exists. Only the notice
        // waits (the debounce), so an agent added and removed inside one window (a worker
        // created, done and deleted within it) still changes its lead's team.
        while let Some(first) = rx.recv().await {
            let Some(k) = weak.upgrade() else { return };
            let mut leads = leads_of(vec![first], &mut known, |id| look_now(&k, id));
            drop(k);
            let window = tokio::time::Instant::now() + DEBOUNCE;
            while let Ok(Some(c)) = tokio::time::timeout_at(window, rx.recv()).await {
                let Some(k) = weak.upgrade() else { return };
                for (lead, more) in leads_of(vec![c], &mut known, |id| look_now(&k, id)) {
                    leads.entry(lead).or_default().extend(more);
                }
            }
            let Some(k) = weak.upgrade() else { return };
            // a team is an AI lead and its subtree: a change under a non-AI agent (the user) tells nobody
            for (lead, changes) in leads {
                if is_ai(&k, &lead) && serves(&k, &me, &lead) {
                    notify(&k, &me, &lead, &changes).await;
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

    fn seen(id: &str, bundle: &str, by: Option<&str>) -> Seen {
        Seen {
            id: id.into(),
            bundle: bundle.into(),
            by: by.map(String::from),
        }
    }

    /// One agent added, by the operator.
    fn added(id: &str) -> Changes {
        Changes {
            added: vec![seen(id, "worker", None)],
            removed: Vec::new(),
        }
    }

    #[test]
    fn leads_of_takes_ai_adds_and_known_removes_only() {
        let mut known = Known::new();
        let look = |id: &str| match id.strip_prefix("ai") {
            Some(_) => Look::Member("worker".into()),
            None => Look::Tool,
        };
        let add = |id: &str, parent: &str, by: Option<&str>| Change::Added {
            id: id.into(),
            parent: parent.into(),
            by: by.map(String::from),
        };
        let remove = |id: &str, by: Option<&str>| Change::Removed {
            id: id.into(),
            by: by.map(String::from),
        };
        let leads = leads_of(
            vec![
                add("ai1", "L", Some("L")),
                add("tool", "L2", None),
                add("ai2", "M", None),
            ],
            &mut known,
            look,
        );
        let gained = |id: &str, by: Option<&str>| Changes {
            added: vec![seen(id, "worker", by)],
            removed: Vec::new(),
        };
        assert_eq!(
            leads,
            BTreeMap::from([
                ("L".to_string(), gained("ai1", Some("L"))),
                ("M".to_string(), gained("ai2", None)),
            ]),
            "a tool changes no team; each change keeps who made it"
        );
        let leads = leads_of(
            vec![remove("ai1", Some("x")), remove("unknown", None)],
            &mut known,
            look,
        );
        let lost = Changes {
            added: Vec::new(),
            removed: vec![seen("ai1", "worker", Some("x"))],
        };
        assert_eq!(
            leads,
            BTreeMap::from([("L".to_string(), lost)]),
            "a removal names the bundle the agent had"
        );
        assert!(!known.contains_key("ai1"));
        // an agent gone before it was read (added and removed inside one window) is counted
        let leads = leads_of(
            vec![add("y", "P", None), remove("y", None)],
            &mut known,
            |_: &str| Look::Gone,
        );
        let both = Changes {
            added: vec![seen("y", "", None)],
            removed: vec![seen("y", "", None)],
        };
        assert_eq!(leads, BTreeMap::from([("P".to_string(), both)]));
        assert!(!known.contains_key("y"));
    }

    #[test]
    fn message_names_what_changed_and_each_member_with_parent_and_bundle() {
        let changes = Changes {
            added: vec![seen("w1", "worker", None), seen("w2", "", None)],
            removed: vec![seen("old", "worker", None)],
        };
        let members = [
            ("w1".into(), "lead".into(), "worker".into()),
            ("w2".into(), "w1".into(), "ai_chat.tools".into()),
        ];
        assert_eq!(
            message("lead", &changes, &members, false),
            "[team] The team of `lead` changed. `lead` leads it.\nAdded: `w1` (worker), `w2`.\n\
             Removed: `old` (worker).\nMembers:\n- `w1` (worker), parent `lead`\n\
             - `w2` (ai_chat.tools), parent `w1`"
        );
        let told = message("lead", &added("w1"), &members, true);
        assert!(
            told.contains("Added: `w1` (worker).\nReport to your parent (below) with `send`"),
            "{told}"
        );
        assert!(!told.contains("Removed:"), "{told}");
        assert!(message("x", &added("w1"), &[], false).ends_with("Members: none"));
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
        let told = plan(&k, "L", &added("a"));
        let to: Vec<&str> = told.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(to, ["L", "a"], "the lead, then the member added");
        for (id, text) in &told {
            assert!(
                text.contains("`a` (worker), parent `L`")
                    && text.contains("`c` (ai_chat.tools), parent `a`"),
                "{text}"
            );
            assert!(!text.contains("`x`") && !text.contains("`t`"), "{text}");
            assert_eq!(
                text.contains("Report to your parent"),
                id == "a",
                "the line about reporting is the added agent's alone: {text}"
            );
        }
        assert!(plan(&k, "gone", &added("a")).is_empty());
        k.stop().await;
    }

    /// A lead is not told what it did itself; of a window with both, it is told the others' part.
    #[tokio::test(flavor = "multi_thread")]
    async fn plan_leaves_a_leads_own_changes_out_of_its_notice() {
        let (_dir, k) = tree().await;
        let own = Changes {
            added: vec![seen("a", "worker", Some("L"))],
            removed: vec![seen("old", "worker", Some("L"))],
        };
        let told = plan(&k, "L", &own);
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0].0, "a", "the member added gets its own");
        let gone = Changes {
            added: Vec::new(),
            ..own.clone()
        };
        assert!(plan(&k, "L", &gone).is_empty(), "nobody to tell");
        let mut both = own;
        both.removed.push(seen("b", "worker", Some("M")));
        let told = plan(&k, "L", &both);
        assert_eq!(told[0].0, "L");
        assert!(
            told[0].1.contains("Removed: `b` (worker).") && !told[0].1.contains("Added:"),
            "{told:?}"
        );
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
        let told = plan(&k, "L", &added("r"));
        assert!(
            told.iter()
                .any(|(id, text)| id == "r" && text.contains("`r`")),
            "{told:?}"
        );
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
        let told = plan(&k, "L", &added("p1"));
        assert!(
            told.iter()
                .all(|(id, text)| id != "p1" && !text.contains("`p1`, parent")),
            "{told:?}"
        );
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

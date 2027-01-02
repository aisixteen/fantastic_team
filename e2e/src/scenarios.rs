//! THE FIVE SCENARIOS OF THE CLI GROUP, defined once (and the busy/stuck one): a `cli/` test
//! plays one on the scripted model; its `gpu_cli/` twin plays the same on a real model. Both
//! start on the same fleet, under the same ids and bundle cards, and run the same checks on
//! the result. Each scenario is a `*_start` that boots the team on its fleet (and checks it) and
//! a `*_end` that checks the outcome.

use crate::check::V;
use crate::cli::{self, Start, LEAD, LEAD_BUNDLE, PROVIDER, PROVIDER_STORE, SCHEDULER};
use crate::ctx::TeamCtx;
use crate::scripted;
use crate::team;
use crate::Result;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The precreated trees: (id, parent), parents first; the lead sits at the top, under the root.
pub const ONE_TWO: [(&str, &str); 3] = [("lead", team::ROOT), ("w1", "lead"), ("w2", "lead")];
pub const TREE: [(&str, &str); 4] = [
    ("lead", team::ROOT),
    ("s1", "lead"),
    ("w1", "s1"),
    ("w2", "s1"),
];

/// A shape: id → (handler, parent).
pub type Shape = BTreeMap<String, (String, String)>;

fn hp(h: &str, p: &str) -> (String, String) {
    (h.to_string(), p.to_string())
}

/// Every agent of `expect` is there, under its parent.
pub async fn fleet_there(v: &mut V, t: &TeamCtx, label: &str, expect: &Shape) {
    let tree = cli::tree(t.team()).await;
    let wrong: BTreeMap<&String, Option<&(String, String)>> = expect
        .iter()
        .filter(|(i, s)| tree.get(*i) != Some(*s))
        .map(|(i, _)| (i, tree.get(i)))
        .collect();
    v.check(
        label,
        wrong.is_empty(),
        format!("wanted {expect:?}, found {wrong:?}"),
    );
}

/// The shipped provider and its store, as `fleet_there` wants them (the store is the
/// provider's own child, v9: reached by position).
#[must_use]
pub fn provider_there(t: &TeamCtx) -> Shape {
    let mut m = Shape::new();
    m.insert(
        PROVIDER.into(),
        hp(
            t.plug.ai_record()["handler_module"].as_str().unwrap_or(""),
            team::ROOT,
        ),
    );
    m.insert(PROVIDER_STORE.into(), hp("ram_store.tools", PROVIDER));
    if cli::model_credentials(t).is_some() {
        m.insert(
            cli::PROVIDER_KEYS.into(),
            hp("credential_store.tools", PROVIDER),
        );
    }
    m
}

fn keys<T>(m: &BTreeMap<String, T>) -> BTreeSet<String> {
    m.keys().cloned().collect()
}

// ---- single_lead ------------------------------------------------------------------------------

/// A: `--headless` in the folder `sub`, `records` laid on the seed before the start, set up by
/// calls: the shipped lead on its provider (with its store), the cadencer. Returns (lead id,
/// the records before the task).
///
/// # Errors
/// The start failed.
pub async fn single_by_hand(
    t: &mut TeamCtx,
    v: &mut V,
    sub: &str,
    records: Vec<(String, Map<String, Value>)>,
) -> Result<(String, BTreeMap<String, String>)> {
    cli::start(
        t,
        Start {
            sub: Some(sub.into()),
            records,
            ..Start::default()
        },
    )
    .await?;
    let mut expect = provider_there(t);
    expect.insert(LEAD.into(), hp(LEAD_BUNDLE, team::ROOT));
    expect.insert("cadencer".into(), hp("team_cadencer.tools", LEAD));
    fleet_there(
        v,
        t,
        "A: the lead (and its provider with its store) and the cadencer are there, under their ids",
        &expect,
    )
    .await;
    let before = cli::ids(t.team()).await;
    let handler = t.plug.ai_record()["handler_module"]
        .as_str()
        .unwrap_or("")
        .to_string();
    v.check(
        format!("A: the lead is the shipped `{LEAD_BUNDLE}` on the team's provider"),
        before.get(LEAD).map(String::as_str) == Some(LEAD_BUNDLE)
            && before.get(PROVIDER) == Some(&handler),
        format!("{before:?}"),
    );
    Ok((LEAD.into(), before))
}

/// The outcome of one single_lead run: solved, and nothing added to the records.
pub async fn single_end(
    t: &TeamCtx,
    v: &mut V,
    label: &str,
    before: &BTreeMap<String, String>,
) -> bool {
    let after = cli::ids(t.team()).await;
    let (ok, why) = cli::solved(t, &t.repo);
    v.check(
        format!("{label}: solved (the test passes on HEAD, the fix is committed)"),
        ok,
        why,
    );
    let after = cli::without_new_schedulers(t.team(), &after, &keys(before)).await;
    v.check(
        format!("{label}: the records are the ones it started with (a lead's scheduler may stay)"),
        &after == before,
        format!("before {:?} after {:?}", keys(before), keys(&after)),
    );
    ok
}

// ---- lead_creates_two -----------------------------------------------------------------------

/// The `t.vars` key of how many run on the cards right after start: the shipped lead runs on a card,
/// so a test's count returns to it, not to zero.
pub const RUNNING_AT_START: &str = "running_at_start";

/// How many run on the cards right after start ([`RUNNING_AT_START`]).
#[must_use]
pub fn running_at_start(t: &TeamCtx) -> Value {
    t.vars
        .get(RUNNING_AT_START)
        .and_then(|n| serde_json::from_str(n).ok())
        .unwrap_or(Value::Null)
}

async fn registry_lead(
    t: &mut TeamCtx,
    v: &mut V,
    bundles: Vec<std::path::PathBuf>,
) -> Result<Shape> {
    cli::start(
        t,
        Start {
            bundles,
            ..Start::default()
        },
    )
    .await?;
    let start = t.team().runs_on(&[]).await;
    t.vars
        .insert(RUNNING_AT_START.into(), start.len().to_string());
    let mut expect = provider_there(t);
    expect.insert(LEAD.into(), hp(LEAD_BUNDLE, team::ROOT));
    expect.insert("bundles".into(), hp("agentic_resources.tools", LEAD));
    fleet_there(
        v,
        t,
        "the lead, its provider (and store) and the bundles registry under it are there",
        &expect,
    )
    .await;
    Ok(cli::tree(t.team()).await)
}

/// A lead with the registry and the `worker` card. Returns the tree before.
///
/// # Errors
/// The start failed.
pub async fn create_two_start(t: &mut TeamCtx, v: &mut V) -> Result<Shape> {
    let before = registry_lead(t, v, cli::create_bundles("lead_creates_two")).await?;
    let running = t.team().runs_on(&[]).await;
    v.check(
        "the registry is on and what runs is what ran at start",
        json!(running.len()) == running_at_start(t),
        format!("{running:?}"),
    );
    Ok(before)
}

/// The AI agents the registry MADE (in order for the scripted twin): each `[bundles create done]` end an asker got (a
/// refused create is no agent; a tool, its check-ins scheduler, is no create). The scripted
/// twin reads them in its recorded bodies; a real plug records nothing between the team and the
/// model, so they come from the team's memory store (every asker's rows, read-only).
#[must_use]
pub fn creates_of(t: &TeamCtx) -> Vec<String> {
    match &t.plug {
        crate::ctx::Plug::Scripted(s) => created_ids(&s.raw_bodies()),
        _ => match stored_ends(&t.work.join(".fantastic").join("memory.db")) {
            Ok(rows) => created_ids(&rows),
            // the check shows why nothing was read, not an empty count
            Err(e) => vec![format!("memory store unread: {e}")],
        },
    }
}

/// How many rows the agents' memory store holds (`-1` when it cannot be read).
#[must_use]
pub fn stored_rows(db: &std::path::Path) -> i64 {
    rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|c| {
            c.busy_timeout(std::time::Duration::from_secs(10))?;
            c.query_row("SELECT count(*) FROM rows", [], |r| r.get(0))
        })
        .unwrap_or(-1)
}

/// How many rows of the agents' memory store hold a copy of the task `task` (`-1` when it
/// cannot be read): the tasks agent keeps one (team #524).
#[must_use]
pub fn stored_task_rows(db: &std::path::Path, task: &str) -> i64 {
    rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|c| {
            c.busy_timeout(std::time::Duration::from_secs(10))?;
            c.query_row(
                "SELECT count(*) FROM rows WHERE doc ->> 'kind' = 'task' AND doc ->> 'task_id' = ?1",
                [task],
                |r| r.get(0),
            )
        })
        .unwrap_or(-1)
}

/// How many of `agent`'s rows in the agents' memory store hold `needle` in their text (`-1`
/// when the store cannot be read).
#[must_use]
pub fn stored_holding(db: &std::path::Path, agent: &str, needle: &str) -> i64 {
    rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|c| {
            c.busy_timeout(std::time::Duration::from_secs(10))?;
            c.query_row(
                "SELECT count(*) FROM rows WHERE (owner = ?1 OR owner LIKE '%|' || ?1) \
                 AND instr(doc, ?2) > 0",
                [agent, needle],
                |r| r.get(0),
            )
        })
        .unwrap_or(-1)
}

/// Whether the kernel's own store (`kernel_memory.db`) holds the call `caller` made of `verb` on
/// `target`: the row a restart reads. The kernel prints a call when it goes out and writes its row
/// behind it, so the team's log says a call that a kill at that moment leaves no row of
/// (team #501). A store that cannot be read holds none.
#[must_use]
pub fn call_stored(db: &std::path::Path, caller: &str, target: &str, verb: &str) -> bool {
    let read = || {
        let c =
            rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        c.busy_timeout(std::time::Duration::from_secs(10))?;
        c.query_row(
            "SELECT count(*) FROM rows WHERE doc ->> 'kind' = 'call' AND doc ->> 'caller' = ?1 \
             AND doc ->> 'agent' = ?2 AND doc ->> 'verb' = ?3",
            [caller, target, verb],
            |r| r.get::<_, i64>(0),
        )
    };
    read().is_ok_and(|n| n > 0)
}

/// Every stored row that holds a create's end, as its JSON text; the store is read while the
/// team still writes it, so a busy moment waits.
fn stored_ends(db: &std::path::Path) -> rusqlite::Result<Vec<String>> {
    let c = rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    c.busy_timeout(std::time::Duration::from_secs(10))?;
    let mut q =
        c.prepare("SELECT doc FROM rows WHERE doc LIKE '%[bundles create done]%' ORDER BY id")?;
    let rows = q.query_map([], |r| r.get::<_, String>(0))?;
    rows.collect()
}

/// The ids of the AI agents the registry made, each once, in order: the `[bundles create done]`
/// ends in the request bodies (an ack is no agent yet; a tool the lead starts there, its
/// check-ins scheduler, is no create).
#[must_use]
pub fn created_ids(bodies: &[String]) -> Vec<String> {
    fn texts(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) => out.push(s.clone()),
            Value::Array(a) => a.iter().for_each(|x| texts(x, out)),
            Value::Object(o) => o.values().for_each(|x| texts(x, out)),
            _ => {}
        }
    }
    const END: &str = "[bundles create done]";
    let mut ids: Vec<String> = Vec::new();
    for b in bodies {
        let mut all = Vec::new();
        texts(
            &serde_json::from_str::<Value>(b).unwrap_or(Value::Null),
            &mut all,
        );
        for s in &all {
            for (at, _) in s.match_indices(END) {
                // the whole JSON after the head (a clone's end nests `from`)
                let made: Value =
                    serde_json::Deserializer::from_str(s[at + END.len()..].trim_start())
                        .into_iter::<Value>()
                        .next()
                        .and_then(std::result::Result::ok)
                        .unwrap_or(Value::Null);
                let Some(id) = made["id"].as_str() else {
                    continue;
                };
                let tool = made["bundle"]
                    .as_str()
                    .is_some_and(|b| b.ends_with(".tools"));
                if !tool && !ids.iter().any(|i| i == id) {
                    ids.push(id.to_string());
                }
            }
        }
    }
    ids
}

/// The outcome of lead_creates_two.
pub async fn create_two_end(t: &TeamCtx, v: &mut V, before: &Shape) {
    let (ok, why) = cli::solved(t, &t.repo);
    v.check(
        "solved (the test passes on HEAD, the fix is committed)",
        ok,
        why,
    );
    let after = cli::tree(t.team()).await;
    let after = cli::without_new_schedulers(t.team(), &after, &keys(before)).await;
    v.check(
        "the records are the ones it started with (a lead's scheduler may stay) (both workers deleted)",
        &after == before,
        format!("before {:?} after {:?}", keys(before), keys(&after)),
    );
    let running = t.team().runs_on(&[]).await;
    v.check(
        "only what ran at start runs",
        json!(running.len()) == running_at_start(t),
        format!("{running:?}"),
    );
    others_changes_told(t, v).await;
}

/// THE TEAM NOTICE (team #539): the workers the lead made and deleted itself gave it no notice;
/// a worker added and removed under the lead by somebody else (this probe, as the coding CLI) is
/// named to the lead both times, and gets a notice of its own.
async fn others_changes_told(t: &TeamCtx, v: &mut V) {
    const HEAD: &str = "[team] The team of `lead` changed";
    const REPORT: &str = "Report to your parent";
    const THEIRS: &str = "added_by_cli";
    let made_by_lead = creates_of(t);
    // it holds its store and no line on the provider: it keeps what it is sent and asks no model
    let made = json!({"id": THEIRS, "parent_id": LEAD, "handler_module": "worker", "provider_id": PROVIDER,
        "memory_store_id": "memory", "can": {"memory": {"call": ["append", "read", "search"]}}});
    let made = team::create(t.team(), made).await;
    v.check(
        "somebody else adds a worker under the lead",
        made.is_ok(),
        format!("{made:?}"),
    );
    // each notice comes on the cadencer's own clock, after the team changed
    let line = format!("Added: `{THEIRS}` (worker).");
    let added = notice(t, LEAD, &line).await;
    v.check(
        "the cadencer told the lead its team when somebody else added a worker, by its name",
        added.contains(HEAD) && !added.contains(REPORT),
        crate::cut(&added, 400),
    );
    let own = notice(t, THEIRS, &line).await;
    v.check(
        "the worker added got its own notice, which says whom to report to",
        own.contains(HEAD) && own.contains(REPORT),
        crate::cut(&own, 400),
    );
    let gone = t
        .team()
        .send("kernel", json!({"type": "delete_agent", "id": THEIRS}))
        .await;
    v.check(
        "and removes it",
        gone["status"] == "completed",
        gone.to_string(),
    );
    let removed = notice(t, LEAD, &format!("Removed: `{THEIRS}` (worker).")).await;
    v.check(
        "the lead was told the worker removed by its name",
        removed.contains(HEAD) && !removed.contains(REPORT),
        crate::cut(&removed, 400),
    );
    // the two came after every change of the lead's own, so a notice of those would be there
    let told: Vec<String> = cli::whole_rows(t.team(), LEAD)
        .await
        .iter()
        .filter_map(|r| r["content"].as_str())
        // a notice is a message of the cadencer: a worker's history the lead reads quotes others'
        .filter(|c| c.starts_with("[from cadencer]") && c.contains(HEAD))
        .map(str::to_string)
        .collect();
    v.check(
        "the lead was told nothing of the workers it made and deleted itself",
        !made_by_lead.is_empty()
            && !told
                .iter()
                .any(|r| made_by_lead.iter().any(|id| r.contains(id))),
        format!("{made_by_lead:?}: {told:?}"),
    );
}

/// The row of `agent` holding `needle`, whole; empty when none came within 20 s (a failure guard).
async fn notice(t: &TeamCtx, agent: &str, needle: &str) -> String {
    let end = crate::now() + 20.0;
    loop {
        let rows = cli::whole_rows(t.team(), agent).await;
        if let Some(r) = rows.iter().find(|r| r.to_string().contains(needle)) {
            return r.to_string();
        }
        if crate::now() > end {
            return String::new();
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

// ---- precreated_1_2 and precreated_tree ---------------------------------------------------

/// The tree of `expect` made by calls (each agent under its parent; the lead the shipped one,
/// every other an AI chat), then the team stopped and started again: it rehydrates the tree
/// from disk. The tree before the task.
///
/// # Errors
/// The start or the restart failed.
pub async fn precreate(t: &mut TeamCtx, v: &mut V, expect: &[(&str, &str)]) -> Result<Shape> {
    cli::start(t, Start::default()).await?;
    let made = cli::tree(t.team()).await;
    t.team_mut().stop().await;
    t.team_mut().start_headless().await?;
    let parents: BTreeSet<&str> = expect.iter().map(|(_, p)| *p).collect();
    let mut shape = provider_there(t);
    for (i, p) in expect {
        // a lead or sub-lead runs the `lead` bundle, a worker the `worker` one
        let h = if parents.contains(i) {
            LEAD_BUNDLE
        } else {
            "worker"
        };
        shape.insert((*i).into(), hp(h, p));
    }
    shape.insert("cadencer".into(), hp("team_cadencer.tools", LEAD));
    fleet_there(
        v,
        t,
        "after a restart the tree is the one made: each agent under the parent it was made under",
        &shape,
    )
    .await;
    let back = cli::tree(t.team()).await;
    v.check(
        "the restart rehydrated every agent, and nothing else",
        back == made,
        format!("made {:?} back {:?}", keys(&made), keys(&back)),
    );
    Ok(back)
}

/// The outcome of a precreated tree: solved, the same agents under the same parents.
pub async fn precreated_end(t: &TeamCtx, v: &mut V, before: &Shape) {
    let (ok, why) = cli::solved(t, &t.repo);
    v.check(
        "solved (the test passes on HEAD, the fix is committed)",
        ok,
        why,
    );
    let after = cli::tree(t.team()).await;
    let scheds: BTreeMap<&String, &String> = after
        .iter()
        .filter(|(i, (h, _))| h == SCHEDULER && !before.contains_key(*i))
        .map(|(i, (_, p))| (i, p))
        .collect();
    let rest: Shape = after
        .iter()
        .filter(|(i, _)| !scheds.contains_key(i))
        .map(|(i, s)| (i.clone(), s.clone()))
        .collect();
    v.check(
        "the same agents under the same parents, nothing extra (a lead's scheduler may stay)",
        &rest == before,
        format!("before {:?} after {:?}", keys(before), keys(&rest)),
    );
    let mut per: BTreeMap<&String, usize> = BTreeMap::new();
    for p in scheds.values() {
        *per.entry(*p).or_insert(0) += 1;
    }
    v.check(
        "no more than one scheduler per lead",
        per.values().all(|n| *n <= 1),
        format!("{per:?}"),
    );
}

// ---- leads_create_leads ---------------------------------------------------------------------

/// A lead with the registry and the `sublead` and `worker` cards.
///
/// # Errors
/// The start failed.
pub async fn create_leads_start(t: &mut TeamCtx, v: &mut V) -> Result<Shape> {
    registry_lead(t, v, cli::create_bundles("leads_create_leads")).await
}

/// The outcome of leads_create_leads.
pub async fn create_leads_end(t: &TeamCtx, v: &mut V, before: &Shape) {
    let team = t.team();
    let (ok, why) = cli::solved(t, &t.repo);
    v.check(
        "solved (the test passes on HEAD, the fix is committed)",
        ok,
        why,
    );
    let after = cli::tree(team).await;
    let orphans: Vec<&String> = after
        .iter()
        .filter(|(_, (_, p))| !p.is_empty() && !after.contains_key(p))
        .map(|(i, _)| i)
        .collect();
    v.check(
        "no orphans: every agent's parent exists",
        orphans.is_empty(),
        format!("{orphans:?}"),
    );
    let after = cli::without_new_schedulers(team, &after, &keys(before)).await;
    v.check(
        "the records are the ones it started with (a lead's scheduler may stay)",
        &after == before,
        format!("before {:?} after {:?}", keys(before), keys(&after)),
    );
    let running = team.runs_on(&[]).await;
    v.check(
        "only what ran at start runs",
        json!(running.len()) == running_at_start(t),
        format!("{running:?}"),
    );
}

// ---- checkins_busy_stuck (#284) -------------------------------------------------------------

/// A lead with the registry and the `sublead` card. The tree before.
///
/// # Errors
/// The start failed.
pub async fn busy_stuck_start(t: &mut TeamCtx, v: &mut V) -> Result<Shape> {
    registry_lead(t, v, vec![cli::bundles_dir("checkins_busy_stuck")]).await
}

/// The order of the scripted run (a real model has no script): s1's slow work ends once the lead
/// has said that it waits.
///
/// # Errors
/// The script has no such turn.
pub fn busy_stuck_order(t: &TeamCtx) -> Result<()> {
    // s1 goes on to its commit and its report once the lead has said that it waits: a report the
    // lead reads before those words wakes it no more, and its next turn is never asked for
    let (m, go) = (t.model().clone(), t.repo.join(".git/lead_waits"));
    let said = m
        .script()
        .iter()
        .filter(|x| x["lane"].is_null())
        .position(|x| {
            x["say"]
                .as_str()
                .is_some_and(|s| s.starts_with("Neither loops"))
        })
        .ok_or("the script has no turn in which the lead waits")?;
    tokio::spawn(async move {
        let asked = |m: &scripted::Scripted| {
            m.request_lanes().iter().filter(|l| *l == "main").count() > said
        };
        if m.until(asked, 240.0).await {
            std::fs::write(go, "").expect("the repo takes the file");
        }
    });
    Ok(())
}

/// s1's report.
pub const S1_REPORT: &str = "s1 done: adder.py is fixed and committed";

/// The outcome of the busy/quiet run: the lead read the slow sub-lead `generating` on both
/// check-ins and left it; it read the quiet one NOT generating with no new row on both and left it
/// too (it may be waiting for its own long command); both are deleted and none of them runs.
pub async fn busy_stuck_end(t: &TeamCtx, v: &mut V, before: &Shape, report: &str) {
    let team = t.team();
    let m = t.model();
    let raw = m
        .raw_bodies()
        .into_iter()
        .zip(m.request_lanes())
        .filter(|(_, l)| l == "main")
        .map(|(b, _)| b)
        .next_back()
        .unwrap_or_default();
    let body: Value = serde_json::from_str(&raw).unwrap_or_else(|_| json!({}));
    let msgs = body["messages"].as_array().cloned().unwrap_or_default();
    let bl: Vec<String> = msgs.iter().flat_map(scripted::blocks).collect();
    let lead = bl.join("\n\n");
    let idr = Regex::new(r#""id":\s*"(sublead_[0-9a-f]+)""#).expect("a valid pattern");
    let mut ids: Vec<String> = Vec::new();
    for c in idr.captures_iter(&lead) {
        if !ids.contains(&c[1].to_string()) {
            ids.push(c[1].to_string());
        }
    }
    ids.truncate(2);
    v.check(
        "the lead saw the two minted sub-lead ids",
        ids.len() == 2,
        format!("{ids:?}"),
    );
    let busy = ids.first().cloned().unwrap_or_default();
    let quiet = ids.get(1).cloned().unwrap_or_default();
    let gr = Regex::new(r#""source":"(\w+)","client_id":[^,]*,"generating":(true|false)"#)
        .expect("a valid pattern");
    let seen: Vec<(String, String)> = gr
        .captures_iter(&lead.replace('\\', ""))
        .map(|c| (c[1].to_string(), c[2].to_string()))
        .collect();
    let got = |who: &str| -> Vec<String> {
        seen.iter()
            .filter(|(s, _)| s == who)
            .map(|(_, g)| g.clone())
            .collect()
    };
    let gb = got(&busy);
    let gs = got(&quiet);
    v.check(
        "the slow sub-lead read `generating` on both check-ins",
        gb.iter().filter(|g| *g == "true").count() >= 2 && !gb.contains(&"false".to_string()),
        format!("{gb:?}"),
    );
    v.check(
        "the idle sub-lead read NOT generating on both check-ins",
        gs.iter().filter(|g| *g == "false").count() >= 2 && !gs.contains(&"true".to_string()),
        format!("{gs:?}"),
    );
    let reads: Vec<String> = bl
        .iter()
        .filter(|b| {
            b.starts_with("[reply to")
                && !quiet.is_empty()
                && b.split('\n')
                    .next()
                    .unwrap_or("")
                    .contains(&format!("· {quiet} history"))
        })
        .map(|b| {
            b.split_once('\n')
                .map_or(String::new(), |(_, r)| r.to_string())
        })
        .collect();
    v.check(
        "the idle sub-lead's history had no new row on the second check-in (the reply is the first's)",
        reads.len() >= 2 && reads[reads.len() - 1] == reads[reads.len() - 2],
        format!("{} history replies", reads.len()),
    );
    let stops: Vec<String> = team::log_calls(&team.log())
        .into_iter()
        .filter(|(_, verb)| verb == "stop")
        .map(|(a, _)| a)
        .collect();
    v.check(
        "the lead stopped neither: a generating one is busy, a quiet one may be waiting",
        !busy.is_empty() && !quiet.is_empty() && !stops.contains(&busy) && !stops.contains(&quiet),
        format!("{stops:?}"),
    );
    cli::reports_reached(t, v, &[report], "main");
    let tree = cli::tree(team).await;
    let tree = cli::without_new_schedulers(team, &tree, &keys(before)).await;
    v.check(
        "the records are the ones it started with (a lead's scheduler may stay) (both sub-leads deleted)",
        &tree == before,
        format!("before {:?} after {:?}", keys(before), keys(&tree)),
    );
    let running = team.runs_on(&[]).await;
    v.check(
        "only what ran at start runs",
        json!(running.len()) == running_at_start(t),
        format!("{running:?}"),
    );
}

/// The tree a creating run leaves (the real-model twins): no created agent, no orphan, the
/// records the run started with (a lead's scheduler may stay), as many running as at start.
pub async fn created_cleaned_up(t: &TeamCtx, v: &mut V, before: &Shape) {
    let team = t.team();
    let after = cli::tree(team).await;
    let orphans: Vec<&String> = after
        .iter()
        .filter(|(_, (_, p))| !p.is_empty() && !after.contains_key(p))
        .map(|(i, _)| i)
        .collect();
    v.check(
        "no orphans: every agent's parent exists",
        orphans.is_empty(),
        format!("{orphans:?}"),
    );
    let after = cli::without_new_schedulers(team, &after, &keys(before)).await;
    v.check(
        "the records are the ones it started with (a lead's scheduler may stay)",
        &after == before,
        format!("before {:?} after {:?}", keys(before), keys(&after)),
    );
    let running = team.runs_on(&[]).await;
    v.check(
        "only what ran at start runs",
        json!(running.len()) == running_at_start(t),
        format!("{running:?}"),
    );
}

#[cfg(test)]
mod tests {
    use super::{call_stored, created_ids, stored_ends};
    use serde_json::json;

    #[test]
    fn a_stored_end_is_a_made_agent_and_a_refused_create_is_none() {
        let dir = std::env::temp_dir().join(format!("stored_ends_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("memory.db");
        let _ = std::fs::remove_file(&db);
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch("CREATE TABLE rows (owner TEXT NOT NULL, id INTEGER NOT NULL, doc TEXT NOT NULL, PRIMARY KEY (owner, id))").unwrap();
        for (id, text) in [
            (1, "[bundles create error] {\"error\":\"bad_arg\"}"),
            (2, "[bundles create done] {\"id\":\"worker_adder\",\"bundle\":\"worker\"}"),
            (3, "[bundles create done] {\"id\":\"scheduler_5bd732\",\"bundle\":\"scheduler.tools\"}"),
            // the create doc quoted in a reflect reply is no end
            (4, "[reply to 9 · bundles reflect] ITS END reaches you as `[bundles create done] {id, bundle}`"),
        ] {
            let doc = serde_json::json!({"role": "user", "content": text}).to_string();
            c.execute("INSERT INTO rows VALUES ('sublead', ?1, ?2)", rusqlite::params![id, doc]).unwrap();
        }
        drop(c);
        assert_eq!(created_ids(&stored_ends(&db).unwrap()), ["worker_adder"]);
        assert!(
            stored_ends(&dir.join("none.db")).is_err(),
            "a missing store is an error"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_call_is_stored_once_the_kernels_store_holds_its_row() {
        let dir = std::env::temp_dir().join(format!("call_stored_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("kernel_memory.db");
        let _ = std::fs::remove_file(&db);
        let held = || call_stored(&db, "lead", "worker_exec", "run");
        assert!(!held(), "no store holds no call");
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch("CREATE TABLE rows (owner TEXT NOT NULL, id INTEGER NOT NULL, doc TEXT NOT NULL, PRIMARY KEY (owner, id))").unwrap();
        let put = |id: i64, doc: serde_json::Value| {
            c.execute(
                "INSERT INTO rows VALUES ('kernel', ?1, ?2)",
                rusqlite::params![id, doc.to_string()],
            )
            .unwrap();
        };
        put(
            1,
            json!({"kind": "call", "verb": "run", "caller": "w1", "agent": "worker_exec"}),
        );
        put(
            2,
            json!({"kind": "call", "verb": "status", "caller": "lead", "agent": "worker_exec"}),
        );
        put(
            3,
            json!({"kind": "task", "verb": "run", "caller": "lead", "agent": "worker_exec"}),
        );
        assert!(!held(), "another caller's, another verb, no call");
        put(
            4,
            json!({"kind": "call", "verb": "run", "caller": "lead", "agent": "worker_exec"}),
        );
        assert!(held());
        drop(c);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn created_ids_reads_each_ai_create_end_once_from_every_lane() {
        let reply = |n: u32, id: &str| {
            format!("[from bundles · msg {n}]\n[bundles create done] {{\"id\":\"{id}\",\"bundle\":\"w\"}}")
        };
        let body = |texts: &[String]| {
            json!({"messages": texts.iter().map(|t| json!({"role": "user",
                "content": [{"type": "text", "text": t}]})).collect::<Vec<_>>()})
            .to_string()
        };
        let bodies = vec![
            body(&[reply(4, "sublead_4edc1f")]),
            body(&[reply(4, "sublead_4edc1f"), reply(9, "sublead_23dd70")]),
            body(&[
                reply(7, "worker_02a483"),
                "[reply to 8 · tasks list · ↑7]\n{\"id\": \"t1\"}".into(),
                // a clone's end nests `from`
                "[from bundles · msg 13]\n[bundles create done] {\"id\":\"worker_c10e\",\"bundle\":\"w\",\"from\":{\"agent\":\"worker_02a483\",\"at\":5},\"copied\":3}".into(),
                // an ack is no agent yet
                "[reply to 11 · bundles create · ↑10]\n{\"id\":\"worker_9\",\"bundle\":\"w\",\"status\":\"running\"}".into(),
                // a tool started there is no create
                "[from bundles · msg 12]\n[bundles create done] {\"id\":\"lead_checkins\",\"bundle\":\"scheduler.tools\"}".into(),
            ]),
        ];
        assert_eq!(
            created_ids(&bodies),
            [
                "sublead_4edc1f",
                "sublead_23dd70",
                "worker_02a483",
                "worker_c10e"
            ]
        );
    }
}

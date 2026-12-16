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

/// The precreated trees: (id, parent), parents first.
pub const ONE_TWO: [(&str, &str); 3] = [("lead", "user"), ("w1", "lead"), ("w2", "lead")];
pub const TREE: [(&str, &str); 4] = [
    ("lead", "user"),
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
            "user",
        ),
    );
    m.insert(PROVIDER_STORE.into(), hp("ram_store.tools", PROVIDER));
    if cli::model_credentials(t).is_some() {
        m.insert(cli::PROVIDER_KEYS.into(), hp("credential_store.tools", PROVIDER));
    }
    m
}

/// The leads whose records carry the check-ins paragraph (a model test).
pub fn check_in_leads(t: &mut TeamCtx, leads: &[&str]) {
    if cli::check_ins_on(t) {
        t.check_in_leads = leads.iter().map(|s| (*s).to_string()).collect();
    }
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
    expect.insert(LEAD.into(), hp(LEAD_BUNDLE, "user"));
    expect.insert("cadencer".into(), hp("team_cadencer.tools", "user"));
    fleet_there(v, t, "A: the lead (and its provider with its store) and the cadencer are there, under their ids", &expect).await;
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

// ---- lead_spawns_two -----------------------------------------------------------------------

/// The `t.vars` key of how many run on the spawnable bundles right after start: the shipped lead runs on a card,
/// so a test's count returns to it, not to zero.
pub const RUNNING_AT_START: &str = "running_at_start";

/// How many run on the spawnable bundles right after start ([`RUNNING_AT_START`]).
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
            registry: true,
            bundles,
            ..Start::default()
        },
    )
    .await?;
    check_in_leads(t, &[LEAD]);
    let start = t.team().runs_on(&[]).await;
    t.vars.insert(RUNNING_AT_START.into(), start.len().to_string());
    let mut expect = provider_there(t);
    expect.insert(LEAD.into(), hp(LEAD_BUNDLE, "user"));
    expect.insert("bundles".into(), hp("agentic_resources.tools", "user"));
    fleet_there(v, t, "the lead, its provider (and store) and the bundles registry beside it are there", &expect).await;
    Ok(cli::tree(t.team()).await)
}

/// A lead with the registry and the `worker` card. Returns the tree before.
///
/// # Errors
/// The start failed.
pub async fn spawn_two_start(t: &mut TeamCtx, v: &mut V) -> Result<Shape> {
    let before = registry_lead(t, v, cli::spawn_bundles("lead_spawns_two")).await?;
    let running = t.team().runs_on(&[]).await;
    v.check(
        "the registry is on and what runs is what ran at start",
        json!(running.len()) == running_at_start(t),
        format!("{running:?}"),
    );
    Ok(before)
}

/// The agents the registry spawned, in order: the id of each `bundles spawn` reply a spawner
/// read in its next model request (the scripted twin's recorded bodies, every lane's). The
/// team's `--headless` trace prints only the rows its tail catches, so it can miss a spawn. A
/// real plug records nothing between the team and the model: the trace's `bundles spawn` lines.
#[must_use]
pub fn spawns_of(t: &TeamCtx) -> Vec<String> {
    let crate::ctx::Plug::Scripted(s) = &t.plug else {
        // a real model's `bundles create` calls, less the schedulers they made (a tool the
        // lead starts there, its check-ins: each runs its `tick_loop` task)
        let log = t.team().log();
        let mut creates: Vec<String> = team::log_calls(&log)
            .into_iter()
            .filter(|(a, b)| a == "bundles" && b == "create")
            .map(|(a, b)| format!("{a} {b}"))
            .collect();
        creates.truncate(creates.len().saturating_sub(schedulers_in(&log)));
        return creates;
    };
    spawned_ids(&s.raw_bodies())
}

/// How many distinct schedulers the team log shows running (`[n] <id> task tick_loop`).
#[must_use]
pub fn schedulers_in(log: &str) -> usize {
    let r = Regex::new(r"\[\d+\] (\w+) task tick_loop").expect("a valid pattern");
    let mut ids: Vec<&str> = r.captures_iter(log).map(|c| c.get(1).map_or("", |m| m.as_str())).collect();
    ids.sort_unstable();
    ids.dedup();
    ids.len()
}

/// The ids of the AI agents the `bundles create` replies in request bodies name, each once, in
/// order (a tool the lead starts there, its check-ins scheduler, is no spawn).
#[must_use]
pub fn spawned_ids(bodies: &[String]) -> Vec<String> {
    fn texts(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) => out.push(s.clone()),
            Value::Array(a) => a.iter().for_each(|x| texts(x, out)),
            Value::Object(o) => o.values().for_each(|x| texts(x, out)),
            _ => {}
        }
    }
    let reply = Regex::new(r#"\[reply to [^\]]*· bundles create\b[^\]]*\]\s*(\{[^}]*\})"#)
        .expect("a valid pattern");
    let mut ids: Vec<String> = Vec::new();
    for b in bodies {
        let mut all = Vec::new();
        texts(
            &serde_json::from_str::<Value>(b).unwrap_or(Value::Null),
            &mut all,
        );
        for s in &all {
            for c in reply.captures_iter(s) {
                let made: Value = serde_json::from_str(&c[1]).unwrap_or(Value::Null);
                let Some(id) = made["id"].as_str() else { continue };
                let tool = made["bundle"].as_str().is_some_and(|b| b.ends_with(".tools"));
                if !tool && !ids.iter().any(|i| i == id) {
                    ids.push(id.to_string());
                }
            }
        }
    }
    ids
}

/// The outcome of lead_spawns_two.
pub async fn spawn_two_end(t: &TeamCtx, v: &mut V, before: &Shape) {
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
    // the cadencer's word comes on its own clock, after the team changed: it wakes the lead, a
    // request the plug answers as a notice (the plug's event); 10 s is a failure guard
    if let crate::ctx::Plug::Scripted(m) = &t.plug {
        cli::wait_model_body(m, "[team] The team of `lead` changed", 10.0, true).await;
    }
    let rows = cli::history_rows(t.team(), LEAD).await;
    let told = rows
        .iter()
        .any(|r| r.to_string().contains("[team] The team of `lead` changed"));
    if !told {
        for r in rows
            .iter()
            .filter(|r| r.to_string().contains("cadencer") || r.to_string().contains("team"))
            .take(4)
            .chain(rows.iter().take(2))
        {
            println!(
                "  (debug) a cadencer row: {}",
                crate::cut(&r.to_string(), 400)
            );
        }
    }
    v.check(
        "the cadencer told the lead its team when the team changed",
        told,
        format!("{} rows", rows.len()),
    );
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
    let leads: Vec<&str> = expect
        .iter()
        .map(|(i, _)| *i)
        .filter(|i| parents.contains(i))
        .collect();
    check_in_leads(t, &leads);
    let mut shape = provider_there(t);
    for (i, p) in expect {
        // a lead or sub-lead runs the `lead` bundle, a worker the `worker` one
        let h = if parents.contains(i) { LEAD_BUNDLE } else { "worker" };
        shape.insert((*i).into(), hp(h, p));
    }
    shape.insert("cadencer".into(), hp("team_cadencer.tools", "user"));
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

// ---- leads_spawn_leads ---------------------------------------------------------------------

/// A lead with the registry and the `sublead` and `worker` cards.
///
/// # Errors
/// The start failed.
pub async fn spawn_leads_start(t: &mut TeamCtx, v: &mut V) -> Result<Shape> {
    registry_lead(t, v, cli::spawn_bundles("leads_spawn_leads")).await
}

/// The outcome of leads_spawn_leads.
pub async fn spawn_leads_end(t: &TeamCtx, v: &mut V, before: &Shape) {
    let team = t.team();
    let (ok, why) = cli::solved(t, &t.repo);
    v.check(
        "solved (the test passes on HEAD, the fix is committed)",
        ok,
        why,
    );
    let spawns = spawns_of(t);
    v.check(
        "3 spawns: 1 sub-lead by the lead, 2 workers by it",
        spawns.len() == 3,
        format!("{spawns:?}"),
    );
    let after = cli::tree(team).await;
    let left: Vec<String> = team
        .agents()
        .await
        .into_iter()
        .filter(|(_, a)| fantastic_e2e::value::truthy(&a["spawned_by"]))
        .map(|(i, _)| i)
        .collect();
    v.check(
        "no spawned agent is left",
        left.is_empty(),
        format!("{left:?}"),
    );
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

/// s1's report.
pub const S1_REPORT: &str = "s1 done: adder.py is fixed and committed";

/// The outcome of the busy/stuck run: the lead read the slow sub-lead `generating` on both
/// check-ins and left it; it read the idle one NOT generating with no new row on both, stopped it
/// and said `task failed: …`; both are deleted and none of them runs.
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
    let stuck = ids.get(1).cloned().unwrap_or_default();
    let gr = Regex::new(r#""source":"(\w+)","client_id":[^,]*,"generating":(true|false)"#).expect("a valid pattern");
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
    let gs = got(&stuck);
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
                && !stuck.is_empty()
                && b.split('\n')
                    .next()
                    .unwrap_or("")
                    .contains(&format!("· {stuck} history"))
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
        "the lead stopped the idle sub-lead",
        !stuck.is_empty() && stops.contains(&stuck),
        format!("{stops:?}"),
    );
    v.check(
        "the lead did not stop the generating one",
        busy.is_empty() || !stops.contains(&busy),
        format!("{stops:?}"),
    );
    cli::reports_reached(t, v, &[report], "main");
    let rows = cli::history_rows(team, LEAD).await;
    v.check(
        "the lead said `task failed: …` for the stopped one",
        rows.iter().any(|r| r.to_string().contains("task failed:")),
        format!("{} rows", rows.len()),
    );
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

/// The tree a spawning run leaves (the real-model twins): no spawned agent, no orphan, the
/// records the run started with (a lead's scheduler may stay), as many running as at start.
pub async fn spawned_cleaned_up(t: &TeamCtx, v: &mut V, before: &Shape) {
    let team = t.team();
    let after = cli::tree(team).await;
    let left: Vec<String> = team
        .agents()
        .await
        .into_iter()
        .filter(|(_, a)| fantastic_e2e::value::truthy(&a["spawned_by"]))
        .map(|(i, _)| i)
        .collect();
    v.check("no spawned agent is left", left.is_empty(), format!("{left:?}"));
    let orphans: Vec<&String> = after
        .iter()
        .filter(|(_, (_, p))| !p.is_empty() && !after.contains_key(p))
        .map(|(i, _)| i)
        .collect();
    v.check("no orphans: every agent's parent exists", orphans.is_empty(), format!("{orphans:?}"));
    let after = cli::without_new_schedulers(team, &after, &keys(before)).await;
    v.check(
        "the records are the ones it started with (a lead's scheduler may stay)",
        &after == before,
        format!("before {:?} after {:?}", keys(before), keys(&after)),
    );
    let running = team.runs_on(&[]).await;
    v.check("only what ran at start runs", json!(running.len()) == running_at_start(t), format!("{running:?}"));
}

#[cfg(test)]
mod tests {
    use super::{schedulers_in, spawned_ids};
    use serde_json::json;

    #[test]
    fn schedulers_in_counts_each_ticking_scheduler_once() {
        let log = "[1] scheduler_4f2ec3 task tick_loop\n[2] bundles call create by lead\n\
                   [9] scheduler_4f2ec3 task tick_loop\n[12] lead_checkins task tick_loop\n[13] lead task pass";
        assert_eq!(schedulers_in(log), 2);
    }

    #[test]
    fn spawned_ids_reads_each_ai_spawn_reply_once_from_every_lane() {
        let reply = |n: u32, id: &str| {
            format!(
                "[reply to {n} · bundles create · ↑{}]\n{{\"id\": \"{id}\", \"bundle\": \"w\"}}",
                n - 1
            )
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
                // a tool started there is no spawn
                "[reply to 10 · bundles create · ↑9]\n{\"id\": \"lead_checkins\", \"bundle\": \"scheduler.tools\"}".into(),
            ]),
        ];
        assert_eq!(
            spawned_ids(&bodies),
            ["sublead_4edc1f", "sublead_23dd70", "worker_02a483"]
        );
    }
}

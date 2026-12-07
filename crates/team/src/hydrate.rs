//! The team hydrates the way fantastic does (#261): its fixed agents are written ONCE, at
//! the first run, from a blueprint, and every later run rehydrates them from disk.
//!
//! * FIRST RUN: [`seed`] is fantastic's `seed_dir_with` over [`BLUEPRINT`]
//!   (`crates/team/blueprint.yaml`), before the kernel boots; ids as written, the grants and
//!   the config as the yaml says (fantastic `src/tui/src/boot/seed.rs`, `seed_dir_with`
//!   and `write_blueprint`).
//!   The same first run adds the team's lines to the stock records it just wrote
//!   ([`STOCK_LINES`]: the sidebar's lists and the page leg `canvas_ws`): the seed writer
//!   takes no line on a stock entry.
//! * EVERY RUN AFTER: the fs loader (`kernel_state`) is the root loader. It rehydrates
//!   `.fantastic/agents/**/agent.yaml` and writes every change back, and fantastic's own
//!   boot (`kern/host.rs`, `Host::boot`) does the rest (`bundle_watch` follows the
//!   bundles). The blueprint is never read again, so an agent deleted from disk stays
//!   deleted and a field changed on disk stays changed, exactly as for fantastic's own
//!   stock agents (`seed.rs`, module doc: "Every later run rehydrates what is on disk and
//!   never reads the blueprint again").
//!
//! The team has no boot code of its own for this: nothing creates, updates or grants an
//! agent at a boot. Every line is a record's (grant model v9).

use std::path::Path;

use serde_json::Value;

/// The team's fixed agents, compiled in.
pub const BLUEPRINT: &str = include_str!("../blueprint.yaml");

/// The lines the stock records hold as the cap of the team's own, compiled in.
pub const STOCK_LINES: &str = include_str!("../stock_lines.yaml");

/// The team folder's work dir, as a blueprint value: the one value that is not the same on
/// every machine (an absolute path), so the first run fills it in.
const WORK_PLACEHOLDER: &str = "@work";

/// The blueprint with the first run's placeholders of `dir` filled in. `@root` stays: the
/// seed writer resolves it.
fn filled(text: &str, dir: &Path) -> Result<Value, String> {
    let mut doc: Value = serde_yaml::from_str(text).map_err(|e| format!("blueprint: {e}"))?;
    fill(&mut doc, dir);
    Ok(doc)
}

fn fill(v: &mut Value, dir: &Path) {
    match v {
        Value::String(s) if s == WORK_PLACEHOLDER => {
            *s = crate::worker_exec::work_dir(dir)
                .to_string_lossy()
                .into_owned();
        }
        Value::Array(a) => a.iter_mut().for_each(|x| fill(x, dir)),
        Value::Object(o) => {
            // The worker's exec record has one source, `worker_exec_record`; the
            // blueprint's own fields win (`allowed` is the blueprint's alone).
            if o.get("id").and_then(Value::as_str) == Some(crate::new_team::WORKER_EXEC) {
                if let Value::Object(rec) = crate::worker_exec::worker_exec_record(dir) {
                    for (k, x) in rec {
                        o.entry(k).or_insert(x);
                    }
                }
            }
            o.values_mut().for_each(|x| fill(x, dir));
        }
        _ => {}
    }
}

/// The blueprint as the text `seed_dir_with` takes, the placeholders of `dir` filled in.
pub fn blueprint_text(dir: &Path) -> Result<String, String> {
    let doc = filled(BLUEPRINT, dir)?;
    serde_yaml::to_string(&doc).map_err(|e| format!("blueprint: {e}"))
}

/// FIRST RUN: write the team's agents into the state folder `state` after fantastic's stock
/// tree (`fantastic_tui::seed_dir_with`); `work` is the team folder the blueprint's work dir
/// is in. Returns whether it wrote: a state folder already there means nothing is written.
pub fn seed_at(state: &Path, work: &Path) -> Result<bool, String> {
    // the stock bundles are the kernel's own (embedded, `crate::bundles::register`): nothing
    // of them is written here
    let text = blueprint_text(work)?;
    if !fantastic_tui::seed_dir_with(state, &[&text])? {
        return Ok(false);
    }
    // the cap belongs to the same first run: a failed one leaves no half-seeded folder,
    // so the next run seeds again
    let capped = stock_caps().and_then(|caps| {
        caps.iter()
            .try_for_each(|(id, lines)| add_lines(&stock_record(state, id), lines))
    });
    if let Err(e) = capped {
        let _ = std::fs::remove_dir_all(state);
        return Err(e);
    }
    Ok(true)
}

/// Lines by stock record id.
type Caps = Vec<(String, serde_json::Map<String, Value>)>;

/// The lines each stock record gets: [`STOCK_LINES`].
fn stock_caps() -> Result<Caps, String> {
    let stock: Value =
        serde_yaml::from_str(STOCK_LINES).map_err(|e| format!("stock_lines: {e}"))?;
    Ok(stock
        .as_object()
        .ok_or("stock_lines: top level must be a map of stock ids")?
        .iter()
        .map(|(id, l)| (id.clone(), l.as_object().cloned().unwrap_or_default()))
        .collect())
}

/// Where the stock record `id` sits: `user` and `sidebar` at the top, `agents` under the
/// sidebar, `canvas_ws` under the stock `web`, every other one under `user`.
fn stock_record(state: &Path, id: &str) -> std::path::PathBuf {
    let agents = state.join("agents");
    match id {
        "user" | "sidebar" => agents.join(id).join("agent.yaml"),
        "agents" => agents
            .join("sidebar")
            .join("agents")
            .join(id)
            .join("agent.yaml"),
        "canvas_ws" => agents
            .join("user")
            .join("agents")
            .join("web")
            .join("agents")
            .join(id)
            .join("agent.yaml"),
        _ => agents
            .join("user")
            .join("agents")
            .join(id)
            .join("agent.yaml"),
    }
}

/// Add `lines` to the record at `path`: a `call` line on a target it already holds a
/// `call` line on gets the verbs it lacks; a line on a target the record holds no line on
/// is written as given; any other pair (a level other than `call` on either side) is
/// refused, so no stock line is ever narrowed or replaced. `@root` is the kernel's root.
fn add_lines(path: &Path, lines: &serde_json::Map<String, Value>) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut rec: Value =
        serde_yaml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let can = rec
        .as_object_mut()
        .ok_or_else(|| format!("{}: not a record", path.display()))?
        .entry("can")
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    let can = can
        .as_object_mut()
        .ok_or_else(|| format!("{}: `can` is not a map", path.display()))?;
    for (target, level) in lines {
        let target = if target == "@root" {
            fantastic_kernel::bootstrap::DEFAULT_ROOT_ID.to_string()
        } else {
            target.clone()
        };
        let merged = match can.get(&target) {
            None => level.clone(),
            Some(held) => match (held["call"].as_array(), level["call"].as_array()) {
                (Some(held), Some(more)) => {
                    let mut verbs = held.clone();
                    verbs.extend(more.iter().filter(|v| !held.contains(v)).cloned());
                    serde_json::json!({"call": verbs})
                }
                _ => {
                    return Err(format!(
                        "{}: the stock line on {target} is {held}; the team's {level} does not merge into it",
                        path.display()
                    ))
                }
            },
        };
        can.insert(target, merged);
    }
    let out = serde_yaml::to_string(&rec).map_err(|e| format!("{}: {e}", path.display()))?;
    std::fs::write(path, out).map_err(|e| format!("{}: {e}", path.display()))
}

/// [`seed_at`] for a team folder `dir`: its state folder is `dir/.fantastic`.
pub fn seed(dir: &Path) -> Result<bool, String> {
    seed_at(&dir.join(".fantastic"), dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::new_team::{BUNDLES, GITHUB, LEAD, TASKS, WORKER_EXEC, WORKER_FILES};
    /// The stock web host and its leg: the page is fantastic's canvas page.
    const WEB_ID: &str = "web";
    const WS_ID: &str = "canvas_ws";
    use crate::test_boot::{as_caller, boot_at, Seed};
    use crate::test_common::free_port;
    use fantastic_kernel::bootstrap::DEFAULT_ROOT_ID;
    use fantastic_kernel::AgentId;
    use serde_json::{json, Map};
    use std::collections::BTreeMap;

    /// The blueprint's ids with their parents, in order.
    const TREE: [(&str, &str); 7] = [
        (LEAD, "user"),
        (GITHUB, "user"),
        (BUNDLES, "user"),
        (TASKS, "user"),
        (WORKER_EXEC, "user"),
        (WORKER_FILES, "user"),
        ("github_credentials", "credentials"),
    ];

    /// The agents of `doc` with their parents and records, parents first.
    fn walk<'a>(
        list: &'a Value,
        parent: &'a str,
        out: &mut Vec<(&'a str, &'a str, &'a Map<String, Value>)>,
    ) {
        for e in list.as_array().into_iter().flatten() {
            let o = e.as_object().unwrap();
            let id = o["id"].as_str().unwrap();
            // a parent entry (`id` and `agents`, no `handler_module`) names an agent the stock
            // tree wrote
            if o.contains_key("handler_module") {
                out.push((id, parent, o));
            }
            walk(&e["agents"], id, out);
        }
    }

    /// The team's blueprint for `/team`, as the first run writes it.
    fn declared(dir: &Path) -> Value {
        serde_yaml::from_str(&blueprint_text(dir).unwrap()).unwrap()
    }

    fn rec_in<'a>(doc: &'a Value, id: &str) -> &'a Map<String, Value> {
        let mut out = Vec::new();
        walk(&doc["agents"], DEFAULT_ROOT_ID, &mut out);
        out.into_iter().find(|(i, _, _)| *i == id).unwrap().2
    }

    #[test]
    fn the_blueprint_declares_the_fixed_ids_under_their_parents() {
        let doc = declared(Path::new("/team"));
        let mut out = Vec::new();
        walk(&doc["agents"], DEFAULT_ROOT_ID, &mut out);
        let got: Vec<(&str, &str)> = out.iter().map(|(i, p, _)| (*i, *p)).collect();
        assert_eq!(got, TREE);
        // disk position is the parent, and the stock tree wrote `user` and `credentials`
        assert!(out.iter().all(|(_, _, r)| !r.contains_key("parent_id")));
        let parents: Vec<&str> = doc["agents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["id"].as_str().unwrap())
            .collect();
        assert_eq!(parents, ["user", "credentials"]);
        for e in doc["agents"].as_array().unwrap() {
            let keys: Vec<&String> = e.as_object().unwrap().keys().collect();
            assert_eq!(
                keys,
                ["id", "agents"],
                "a parent entry carries only its id and agents"
            );
        }
    }

    #[test]
    fn the_blueprint_holds_v9_lines_only() {
        let doc = declared(Path::new("/team"));
        let mut out = Vec::new();
        walk(&doc["agents"], DEFAULT_ROOT_ID, &mut out);
        for (id, _, r) in out {
            if let Some(can) = r.get("can") {
                let mut rec = Map::new();
                rec.insert("can".into(), can.clone());
                assert!(
                    fantastic_kernel::lifecycle::bad_can(&rec).is_none(),
                    "{id}: {can}"
                );
            }
        }
    }

    #[test]
    fn the_blueprint_fills_the_dirs_paths_and_the_workers_exec_record() {
        let dir = Path::new("/team");
        let doc = declared(dir);
        let work = crate::worker_exec::work_dir(dir)
            .to_string_lossy()
            .into_owned();
        assert_eq!(rec_in(&doc, WORKER_FILES)["root"], work.as_str());
        // the exec record is the one `worker_exec_record` makes, with the blueprint's
        // `allowed` on top
        let want = crate::worker_exec::worker_exec_record(dir);
        for (k, v) in want.as_object().unwrap() {
            assert_eq!(&rec_in(&doc, WORKER_EXEC)[k], v, "{k}");
        }
        // `@root` stays for the seed writer, which resolves it to the kernel's id
        assert!(rec_in(&doc, LEAD)["can"].get("@root").is_some());
        // no placeholder is left in the text the seed writes
        assert!(!blueprint_text(dir).unwrap().contains(WORK_PLACEHOLDER));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn every_declared_module_is_registered() {
        let folder = tempfile::TempDir::new().unwrap();
        let booted = boot_at(folder.path(), Seed::Stock, &[], None).await;
        let reg = &booted.bundles;
        let doc = declared(Path::new("/team"));
        let mut out = Vec::new();
        walk(&doc["agents"], DEFAULT_ROOT_ID, &mut out);
        // a record of a bundle (`lead`) runs on that bundle's base
        let bundles: Vec<&str> = crate::bundles::ALL.iter().map(|(n, _)| *n).collect();
        let mut modules: Vec<String> = out
            .iter()
            .map(|(_, _, r)| r["handler_module"].as_str().unwrap().to_string())
            .filter(|m| !bundles.contains(&m.as_str()))
            .collect();
        for (name, text) in crate::bundles::ALL {
            modules.push(crate::bundles::parse_card(text, name).unwrap().base);
        }
        let missing: Vec<&String> = modules.iter().filter(|m| reg.get(m).is_none()).collect();
        assert!(missing.is_empty(), "not registered: {missing:?}");
        booted.stop().await;
    }

    #[test]
    fn every_card_line_names_an_agent_the_team_or_the_stock_tree_declares() {
        let doc = declared(Path::new("/team"));
        let mut out = Vec::new();
        walk(&doc["agents"], DEFAULT_ROOT_ID, &mut out);
        let ids: Vec<&str> = out.iter().map(|(i, _, _)| *i).collect();
        for (file, text) in crate::bundles::ALL {
            let c = crate::bundles::parse_card(text, file).unwrap();
            for target in c.grants.keys() {
                let known = ids.contains(&target.as_str())
                    || ["user", "prompt_file", "memory"].contains(&target.as_str());
                assert!(
                    known,
                    "{file} holds a line on `{target}`, which the team does not declare"
                );
            }
        }
    }

    fn on_disk(dir: &Path, id: &str) -> std::path::PathBuf {
        let mut path = vec![id.to_string()];
        // the stock leg sits under the stock web host
        let mut at = if id == WS_ID { WEB_ID } else { id };
        if id == WS_ID {
            path.push(WEB_ID.to_string());
        }
        while let Some((_, parent)) = TREE.iter().find(|(i, _)| *i == at) {
            path.push(parent.to_string());
            at = parent;
        }
        // every top parent is the stock `user` or under it
        if at != "user" {
            path.push("user".into());
        }
        let mut p = dir.join(".fantastic/agents");
        for seg in path.iter().rev() {
            p = p.join(seg).join("agents");
        }
        p.parent().unwrap().join("agent.yaml")
    }

    fn disk_record(dir: &Path, id: &str) -> Value {
        let text = std::fs::read_to_string(on_disk(dir, id))
            .unwrap_or_else(|e| panic!("`{id}` is not on disk: {e}"));
        serde_yaml::from_str(&text).unwrap()
    }

    /// Every agent record under `dir/.fantastic/agents`, by relative path.
    fn tree_of(dir: &Path) -> BTreeMap<String, String> {
        fn go(at: &Path, root: &Path, out: &mut BTreeMap<String, String>) {
            for e in std::fs::read_dir(at).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    go(&p, root, out);
                } else if p.file_name().is_some_and(|n| n == "agent.yaml") {
                    out.insert(
                        p.strip_prefix(root).unwrap().to_string_lossy().into_owned(),
                        std::fs::read_to_string(&p).unwrap(),
                    );
                }
            }
        }
        let root = dir.join(".fantastic/agents");
        let mut out = BTreeMap::new();
        go(&root, &root, &mut out);
        out
    }

    /// A kernel that hydrates `dir` and writes records, as it is after a boot, then stopped.
    async fn boot_and_stop(dir: &Path) -> BTreeMap<String, Value> {
        let k = boot_at(dir, Seed::Team, &[], None).await;
        k.flush_records().await;
        let live = live_metas(&k);
        k.stop().await;
        live
    }

    /// The live meta of every agent of `k`.
    fn live_metas(k: &std::sync::Arc<fantastic_kernel::Kernel>) -> BTreeMap<String, Value> {
        k.agent_ids()
            .into_iter()
            .filter_map(|id| {
                Some((
                    id.0.clone(),
                    Value::Object(k.resolve_target(id.as_str())?.record().meta),
                ))
            })
            .collect()
    }

    /// Boot and stop `dir` once with the web port `port`.
    async fn boot_and_stop_on(dir: &Path, port: u16) {
        boot_at(dir, Seed::Team, &[], Some(port)).await.stop().await;
    }

    /// FIRST RUN: a fresh directory gets every blueprint id on disk, under its parent, as
    /// written, with the lines and the config the yaml says; the stock `user` and `web` get
    /// the cap of the team's lines; a directory that has a kernel is not seeded again.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_first_run_seeds_the_fixed_ids_with_their_lines_and_config_from_the_yaml() {
        let dir = tempfile::TempDir::new().unwrap();
        assert!(seed(dir.path()).unwrap());
        let doc = declared(dir.path());
        for (id, _) in TREE {
            let on = disk_record(dir.path(), id);
            assert_eq!(on["id"], id, "{id}");
            assert!(on.get("parent_id").is_none(), "{id}");
            // every field the yaml declares is on disk as written (`@root` resolved)
            for (k, v) in rec_in(&doc, id)
                .iter()
                .filter(|(k, _)| !["id", "agents"].contains(&k.as_str()))
            {
                let mut want = v.clone();
                if k == "can" {
                    let g = want.as_object_mut().unwrap();
                    if let Some(x) = g.remove("@root") {
                        g.insert(DEFAULT_ROOT_ID.into(), x);
                    }
                }
                assert_eq!(on[k], want, "{id}.{k}");
            }
        }
        // the lines and the config, by name
        let lead = disk_record(dir.path(), LEAD);
        assert_eq!(lead["memory_store_id"], "memory");
        assert_eq!(lead["can"][DEFAULT_ROOT_ID], json!({"call": ["reflect"]}));
        assert_eq!(
            lead["can"]["bundles"],
            json!({"call": crate::new_team::LEAD_BUNDLES_VERBS})
        );
        let tasks = disk_record(dir.path(), TASKS);
        assert_eq!(tasks["task_store_id"], "memory");
        assert_eq!(tasks["task_tracker_id"], GITHUB);
        assert_eq!(tasks["can"][GITHUB], json!({"call": ["reflect", "issues"]}));
        assert_eq!(
            disk_record(dir.path(), GITHUB)["can"]["github_credentials"],
            json!({"call": ["get"]})
        );
        // the stock records, with the cap of the team's lines
        let user = disk_record(dir.path(), "user");
        assert_eq!(user["handler_module"], "user.tools");
        assert_eq!(user["can"][DEFAULT_ROOT_ID], json!({"call": ["reflect"]}));
        assert_eq!(
            user["can"]["credentials"],
            json!({"call": ["get"]}),
            "the stock line stays"
        );
        // the page leg (the stock `canvas_ws`) holds the team's lines on the lead and its tools
        let leg = disk_record(dir.path(), WS_ID);
        assert_eq!(leg["can"][LEAD], json!({"call": ["reflect", "watch", "web_call"]}));
        for tool in [TASKS, GITHUB, BUNDLES] {
            assert_eq!(leg["can"][tool], leg["can"][LEAD], "{tool}");
        }
        assert_eq!(leg["can"]["canvas_root"], json!({"call": ["web_call", "reflect", "watch"]}), "the stock line stays");
        let web = disk_record(dir.path(), WEB_ID);
        assert!(
            web["can"]["canvas_root"].is_object(),
            "the stock lines stay: {web}"
        );
        // no second seed
        assert!(!seed(dir.path()).unwrap());
        // each is live under that id at the boot
        let live = boot_and_stop(dir.path()).await;
        for (id, _) in TREE {
            assert!(live.contains_key(id), "{id} is live");
        }
    }

    /// A LATER BOOT changes nothing: the records of the team and of fantastic's stock tree
    /// are the same bytes after one boot as after the next. The first boot settles what
    /// fantastic's own boot writes into a fresh folder (the free port of the `web` host, the
    /// home stores' records), so the baseline is taken after it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_second_boot_changes_nothing() {
        let dir = tempfile::TempDir::new().unwrap();
        seed(dir.path()).unwrap();
        boot_and_stop(dir.path()).await;
        let first = boot_and_stop(dir.path()).await;
        let on_first = tree_of(dir.path());
        let second = boot_and_stop(dir.path()).await;
        assert_eq!(tree_of(dir.path()), on_first, "the records on disk");
        // the kernel's own id counter moves with every boot; nothing else does
        let steady = |mut m: BTreeMap<String, Value>| {
            m.get_mut(DEFAULT_ROOT_ID)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .remove("next_id");
            m
        };
        assert_eq!(steady(second), steady(first), "the agents as they are live");
        let port = free_port();
        boot_and_stop_on(dir.path(), port).await;
        let after = tree_of(dir.path());
        boot_and_stop_on(dir.path(), port).await;
        assert_eq!(tree_of(dir.path()), after);
    }

    /// A fixed agent deleted from disk stays deleted at the next boot: the blueprint is not
    /// read again, as fantastic does for its own stock agents.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_deleted_fixed_agent_stays_deleted_like_fantastics_own_stock_agents() {
        let dir = tempfile::TempDir::new().unwrap();
        seed(dir.path()).unwrap();
        let port = free_port();
        boot_and_stop_on(dir.path(), port).await;
        let stock = dir.path().join(".fantastic/agents/user/agents/exec");
        assert!(stock.is_dir());
        std::fs::remove_dir_all(on_disk(dir.path(), WORKER_EXEC).parent().unwrap()).unwrap();
        std::fs::remove_dir_all(&stock).unwrap();
        boot_and_stop_on(dir.path(), port).await;
        let live = boot_and_stop(dir.path()).await;
        assert!(
            !live.contains_key(WORKER_EXEC),
            "the team's worker_exec is not made again"
        );
        assert!(!live.contains_key("exec"), "nor fantastic's stock exec");
        for id in [LEAD, GITHUB, BUNDLES, WORKER_FILES, WEB_ID, WS_ID] {
            assert!(live.contains_key(id), "{id}");
        }
    }

    /// A field changed on disk stays as it is at the next boot (the blueprint is not read
    /// again): a team agent's declared field and line, the same as a stock agent's.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_drifted_field_stays_as_it_is_like_fantastics_own_stock_agents() {
        let dir = tempfile::TempDir::new().unwrap();
        seed(dir.path()).unwrap();
        let port = free_port();
        boot_and_stop_on(dir.path(), port).await;
        let edit = |id_path: std::path::PathBuf, f: &dyn Fn(&mut Value)| {
            let mut rec: Value =
                serde_yaml::from_str(&std::fs::read_to_string(&id_path).unwrap()).unwrap();
            f(&mut rec);
            std::fs::write(id_path, serde_yaml::to_string(&rec).unwrap()).unwrap();
        };
        edit(on_disk(dir.path(), TASKS), &|r| {
            r["can"] = json!({"memory": {"call": ["read"]}});
            r["display_name"] = json!("changed");
        });
        edit(on_disk(dir.path(), GITHUB), &|r| {
            r["repos"] = json!(["me/mine"])
        });
        let files = dir
            .path()
            .join(".fantastic/agents/user/agents/files/agent.yaml");
        edit(files, &|r| r["allow"] = json!(["docs"]));
        boot_and_stop_on(dir.path(), port).await;
        let live = boot_and_stop(dir.path()).await;
        let q = &live[TASKS];
        assert_eq!(q["display_name"], "changed", "{q}");
        assert_eq!(
            q["can"],
            json!({"memory": {"call": ["read"]}}),
            "the declared line is not put back"
        );
        assert_eq!(live[GITHUB]["repos"], json!(["me/mine"]));
        assert_eq!(
            live["files"]["allow"],
            json!(["docs"]),
            "a stock agent's field too"
        );
    }

    /// The lines on stock agents work from the records alone: the task registry's store
    /// line, the page leg's inquiry line on `user` and the connector's key line (through
    /// `user`, whose tree holds the store). An agent with no line is refused.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_records_lines_on_stock_agents_are_admitted_and_nothing_else() {
        let dir = tempfile::TempDir::new().unwrap();
        assert!(seed(dir.path()).unwrap());
        let k = boot_at(dir.path(), Seed::Team, &[], None).await;
        let r = as_caller(
            &k,
            TASKS,
            "memory",
            json!({"type": "read", "kinds": ["task"]}),
        )
        .await;
        assert!(r.get("error").is_none(), "tasks -> memory read: {r}");
        for (who, target, verb) in [
            (WORKER_EXEC, "memory", "read"),
            (WS_ID, "memory", "read"),
            (WS_ID, "user", "forward"),
        ] {
            let r = as_caller(&k, who, target, json!({"type": verb})).await;
            assert!(r.get("error").is_some(), "{who} -> {target} {verb}: {r}");
        }
        // a boot made nothing of its own
        assert!(!k.exists("key_mode_setup"));
        k.stop().await;
    }

    /// The lead's tools sit beside it under `user`, not under it: the lead reaches them only by
    /// its written lines (never the connector's `merge`), holds no line on the connector's key
    /// store, and the connector still reads its key (the cap is `user`'s tree). The page's leg
    /// reaches each tool's renderer.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_lead_calls_its_tools_by_its_lines_only() {
        let dir = tempfile::TempDir::new().unwrap();
        assert!(seed(dir.path()).unwrap());
        let k = boot_at(dir.path(), Seed::Team, &[], None).await;
        let kernel = k.kernel();
        let may = |who: &str, verb: &str, target: &str| {
            kernel.may_call(&AgentId::from(who), verb, &AgentId::from(target))
        };
        assert!(!may(LEAD, "merge", GITHUB), "the lead may not merge");
        for verb in ["issues", "pr_create", "push"] {
            assert!(may(LEAD, verb, GITHUB), "the lead's line: {verb}");
        }
        assert!(!may(LEAD, "get", "github_credentials"), "the lead reads no key");
        let lead = disk_record(dir.path(), LEAD);
        assert!(lead["can"].get("github_credentials").is_none(), "{lead}");
        assert!(may(GITHUB, "get", "github_credentials"), "the connector reads its key");
        for tool in [LEAD, TASKS, GITHUB, BUNDLES] {
            assert!(may(WS_ID, "reflect", tool), "the page leg -> {tool}");
        }
        k.stop().await;
    }

    /// The page leg is the stock `canvas_ws`: its stock lines stay and the team adds its lines on the
    /// lead (whose tree holds every chat it spawns and the agents a lead makes under itself) and on
    /// the lead's tools beside it: each `reflect`, `watch` and `web_call`. Nothing else and never
    /// `*`. The stock `web` holds the cap already (its line on `user`).
    #[test]
    fn the_seeded_page_leg_holds_exactly_its_stock_and_team_lines() {
        let dir = tempfile::TempDir::new().unwrap();
        seed(dir.path()).unwrap();
        let can = &disk_record(dir.path(), WS_ID)["can"];
        let stock = json!({"call": ["web_call", "reflect", "watch"]});
        let drawn = json!({"call": ["reflect", "watch", "web_call"]});
        let want = json!({
            "canvas_root": stock, "sidebar": stock, "kernels": stock, "agents": stock,
            LEAD: drawn, TASKS: drawn, GITHUB: drawn, BUNDLES: drawn,
        });
        assert_eq!(can, &want, "{can}");
        assert!(!can.to_string().contains("\"*\""), "never `*`: {can}");
        let web = &disk_record(dir.path(), WEB_ID)["can"];
        for v in ["web_call", "reflect", "watch"] {
            assert!(
                web["user"]["call"].as_array().unwrap().contains(&json!(v)),
                "web user {v}: {web}"
            );
        }
    }

    /// The worker's tools are children of `user`, outside the lead's tree: the page's leg holds a
    /// `web_call` line on the lead (and so its whole tree), and it must not reach them. The lead
    /// holds its own lines on them.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_page_leg_is_refused_web_call_on_the_workers_tools() {
        let dir = tempfile::TempDir::new().unwrap();
        assert!(seed(dir.path()).unwrap());
        let k = boot_at(dir.path(), Seed::Team, &[], None).await;
        for tool in [WORKER_EXEC, WORKER_FILES] {
            assert!(k.exists(tool), "{tool} is made");
            // a caller with no line reaches no agent: the refusal reads as an unknown agent
            let r = as_caller(&k, WS_ID, tool, json!({"type": "web_call", "payload": {"type": "reflect"}})).await;
            assert!(r.get("error").is_some(), "{WS_ID} -> {tool} web_call: {r}");
            // the lead holds its own line on the tool
            let ok = as_caller(&k, LEAD, tool, json!({"type": "reflect"})).await;
            assert!(ok.get("error").is_none(), "{LEAD} -> {tool} reflect: {ok}");
        }
        k.stop().await;
    }
}

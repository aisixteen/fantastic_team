//! The team hydrates the way fantastic does (#261): its fixed agents are written ONCE, at
//! the first run, from a blueprint, and every later run rehydrates them from disk.
//!
//! * FIRST RUN: [`seed`] is fantastic's `seed_dir_with` over [`BLUEPRINT`]
//!   (`crates/team/blueprint.yaml`), before the kernel boots; ids as written, the grants and
//!   the config as the yaml says (fantastic `src/tui/src/boot/seed.rs`, `seed_dir_with`
//!   and `write_blueprint`).
//!   The team's lines on stock records (the web host and its two legs) are the blueprint's
//!   `bundle:` entries, which select those records by bundle (base#1271); the same writer adds
//!   and checks them.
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
            // The worker's exec record has one source, `worker_exec_record`: an entry on its
            // bundle (`handler_module`) gets it; the blueprint's own fields win (`allowed` is
            // the blueprint's alone).
            if o.get("handler_module").and_then(Value::as_str)
                == Some(crate::worker_exec::EXEC_HANDLER)
            {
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

/// The blueprint's key of the lines [`seed_at`] writes itself, once the tree is there.
const AFTER_SEED: &str = "after_seed";

/// The blueprint as the text `seed_dir_with` takes, the placeholders of `dir` filled in. Its
/// `after_seed` lines are no part of it.
pub fn blueprint_text(dir: &Path) -> Result<String, String> {
    let mut doc = filled(BLUEPRINT, dir)?;
    if let Some(o) = doc.as_object_mut() {
        o.remove(AFTER_SEED);
    }
    serde_yaml::to_string(&doc).map_err(|e| format!("blueprint: {e}"))
}

/// Merge the blueprint's `after_seed` lines into the records of the state folder `state` just
/// seeded: each entry's `can` into every agent whose `handler_module` is its `bundle`.
fn write_after_seed(state: &Path) -> Result<(), String> {
    let doc: Value = serde_yaml::from_str(BLUEPRINT).map_err(|e| format!("blueprint: {e}"))?;
    let entries = doc[AFTER_SEED].as_array().cloned().unwrap_or_default();
    let mut dirs = vec![state.join("agents")];
    while let Some(dir) = dirs.pop() {
        let named = |e: std::io::Error| format!("{}: {e}", dir.display());
        for entry in std::fs::read_dir(&dir).map_err(named)? {
            let path = entry.map_err(named)?.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.file_name().is_some_and(|n| n == "agent.yaml") {
                add_lines(&path, &entries)?;
            }
        }
    }
    Ok(())
}

/// The record at `path` with the `can` of each of `entries` on its bundle merged in; a record no
/// entry names is not written.
fn add_lines(path: &Path, entries: &[Value]) -> Result<(), String> {
    let named = |e: String| format!("{}: {e}", path.display());
    let text = std::fs::read_to_string(path).map_err(|e| named(e.to_string()))?;
    let mut rec: Value = serde_yaml::from_str(&text).map_err(|e| named(e.to_string()))?;
    let mine: Vec<&Value> = entries
        .iter()
        .filter(|e| e["bundle"] == rec["handler_module"])
        .collect();
    if mine.is_empty() {
        return Ok(());
    }
    for (target, line) in mine.iter().filter_map(|e| e["can"].as_object()).flatten() {
        let target = match target.as_str() {
            "@root" => fantastic_kernel::bootstrap::DEFAULT_ROOT_ID,
            t => t,
        };
        merge(&mut rec["can"][target], line);
    }
    let text = serde_yaml::to_string(&rec).map_err(|e| named(e.to_string()))?;
    std::fs::write(path, text).map_err(|e| named(e.to_string()))
}

/// `more` over `into`: a map key by key, anything else as given.
fn merge(into: &mut Value, more: &Value) {
    match (into, more) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                merge(a.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (a, b) => *a = b.clone(),
    }
}

/// Make the worker tools' folders (on every start), then, on the FIRST RUN, write the team's agents into the state folder `state` after fantastic's stock
/// tree (`fantastic_tui::seed_dir_with`); `work` is the team folder the blueprint's work dir
/// is in. Returns whether it wrote: a state folder already there means nothing is written.
pub fn seed_at(state: &Path, work: &Path) -> Result<bool, String> {
    // the folders the seeded worker tools point at (exec `cwd` and `HOME`, the file bridge's
    // `root`): made on every start, so a team folder never lacks them
    for d in [
        crate::worker_exec::work_dir(work),
        crate::worker_exec::sandbox_home(work),
    ] {
        std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    // the stock bundles are the kernel's own (embedded, `crate::bundles::register`): nothing
    // of them is written here
    let text = blueprint_text(work)?;
    let wrote = fantastic_tui::seed_dir_with(state, &[&text])?;
    if wrote {
        write_after_seed(state)?;
    }
    Ok(wrote)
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

    /// The blueprint's ids with their parents, in order: the lead and the provider at the top,
    /// under the root, and everything else of the team under the lead (team #491).
    const TREE: [(&str, &str); 10] = [
        (LEAD, DEFAULT_ROOT_ID),
        (GITHUB, LEAD),
        (BUNDLES, LEAD),
        (TASKS, LEAD),
        ("cadencer", LEAD),
        (WORKER_EXEC, LEAD),
        (WORKER_FILES, LEAD),
        ("github_credentials", LEAD),
        ("provider", DEFAULT_ROOT_ID),
        ("provider_store", "provider"),
    ];

    /// The agents of `doc` with their parents and records, parents first.
    fn walk<'a>(
        list: &'a Value,
        parent: &'a str,
        out: &mut Vec<(&'a str, &'a str, &'a Map<String, Value>)>,
    ) {
        for e in list.as_array().into_iter().flatten() {
            let o = e.as_object().unwrap();
            // a `bundle:` entry patches stock agents by their bundle: it writes no agent
            let Some(id) = o.get("id").and_then(Value::as_str) else {
                continue;
            };
            // `'@root'` writes its agents at the top, under the kernel's root
            let id = match id {
                "@root" => DEFAULT_ROOT_ID,
                id => id,
            };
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
        // disk position is the parent; the top entries: the root (the team's agents), the main
        // canvas, which names the page's lists, and the stock bundles it adds the team's lines to, each selected by bundle (base#1271), never by id
        assert!(out.iter().all(|(_, _, r)| !r.contains_key("parent_id")));
        let parents: Vec<String> = doc["agents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| match (e["id"].as_str(), e["bundle"].as_str()) {
                (Some(id), None) => id.to_string(),
                (None, Some(b)) => format!("bundle: {b}"),
                _ => panic!("a top entry names an id or a bundle: {e}"),
            })
            .collect();
        assert_eq!(
            parents,
            [
                "@root",
                "bundle: canvas.tools",
                "bundle: setup_backend.tools",
                "bundle: web_ws.tools",
                "bundle: web.tools",
                "bundle: web_mcp.tools"
            ]
        );
        for e in doc["agents"].as_array().unwrap() {
            let keys: Vec<&String> = e.as_object().unwrap().keys().collect();
            assert!(
                keys == ["id", "agents"]
                    || keys == ["bundle", "can"]
                    || keys == ["bundle", "sidebar_id"],
                "a parent entry carries its id and its agents, a bundle entry its bundle and its lines or its bundle's own record field: {keys:?}"
            );
        }
    }

    /// The page stands beside the lists: the team's main canvas names the stock sidebar.
    #[test]
    fn the_blueprint_gives_the_page_its_lists() {
        let doc = declared(Path::new("/team"));
        let canvas = doc["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["bundle"] == "canvas.tools")
            .unwrap();
        assert_eq!(canvas["sidebar_id"], "sidebar");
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

    /// Every bundle a create line of the blueprint names is one the program ships.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_blueprints_create_lines_name_shipped_bundles_only() {
        fn named(v: &Value, out: &mut std::collections::BTreeSet<String>) {
            match v {
                Value::Object(o) => {
                    if let Some(what) = o.get("create").and_then(|c| c["what"].as_object()) {
                        out.extend(what.keys().cloned());
                    }
                    o.values().for_each(|v| named(v, out));
                }
                Value::Array(a) => a.iter().for_each(|v| named(v, out)),
                _ => {}
            }
        }
        let mut names = std::collections::BTreeSet::new();
        named(&declared(Path::new("/team")), &mut names);
        assert!(names.contains("worker"), "{names:?}");
        let dir = tempfile::TempDir::new().unwrap();
        let k = boot_at(dir.path(), Seed::Team, &[], None).await;
        // `*` is every bundle, not one's name
        names.remove("*");
        names.retain(|n| k.bundles.get(n).is_none() && k.bundles.meta_record(n).is_none());
        k.stop().await;
        assert!(names.is_empty(), "not shipped: {names:?}");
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
    fn every_rule_line_names_an_agent_the_team_or_the_stock_tree_declares() {
        let doc = declared(Path::new("/team"));
        let mut out = Vec::new();
        walk(&doc["agents"], DEFAULT_ROOT_ID, &mut out);
        let ids: Vec<&str> = out.iter().map(|(i, _, _)| *i).collect();
        let reg = out
            .iter()
            .find(|(i, _, _)| *i == "bundles")
            .map(|(_, _, r)| (*r).clone())
            .unwrap();
        let lines = reg["rules"]["lines"].as_object().cloned().unwrap();
        assert!(!lines.is_empty());
        for (bundle, l) in lines {
            for target in l.as_object().unwrap().keys() {
                // a team resource by its kind (`bundle:<handler_module>`, team #491 U4): the team
                // declares an agent of that bundle, and the registry holds a line on it
                if let Some(kind) = target.strip_prefix("bundle:") {
                    let of_kind: Vec<&str> = out
                        .iter()
                        .filter(|(_, _, r)| r["handler_module"] == kind)
                        .map(|(i, _, _)| *i)
                        .collect();
                    assert!(
                        of_kind.iter().any(|i| reg["can"].get(*i).is_some()),
                        "the rules give `{bundle}` `{target}`; the registry holds a line on none of the team's {of_kind:?}"
                    );
                    continue;
                }
                // a placeholder the registry fills from the child (`$parent`, `$provider`, `$store`,
                // `$self`) or the root, or an id the trees declare
                let known = ids.contains(&target.as_str())
                    || [
                        "prompt_file",
                        "memory",
                        "setup",
                        "@root",
                        "$parent",
                        "$provider",
                        "$store",
                        "$self",
                    ]
                    .contains(&target.as_str());
                assert!(known, "the rules give `{bundle}` a line on `{target}`, which the team does not declare");
            }
        }
    }

    fn on_disk(dir: &Path, id: &str) -> std::path::PathBuf {
        let mut path = vec![id.to_string()];
        // the stock legs sit under the stock web host
        let leg = [WS_ID, "mcp"].contains(&id);
        let mut at = if leg { WEB_ID } else { id };
        if leg {
            path.push(WEB_ID.to_string());
        }
        while let Some((_, parent)) = TREE.iter().find(|(i, p)| *i == at && *p != DEFAULT_ROOT_ID) {
            path.push(parent.to_string());
            at = parent;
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
    /// written, with the lines and the config the yaml says; the stock `web` gets the cap of
    /// the team's lines; a directory that has a kernel is not seeded again.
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
        assert_eq!(lead["can"][DEFAULT_ROOT_ID]["call"], json!(["reflect"]));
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
        // the page leg (the stock `canvas_ws`) holds the team's lines on the lead and its tools
        let leg = disk_record(dir.path(), WS_ID);
        assert_eq!(
            leg["can"][LEAD],
            json!({"call": ["reflect", "watch", "history", "rows", "status", "send", "stop", "context_clear", "context_fold", "unembed", "inquiries", "setup", "set"],
                "create": {"who": ["exec_bridge_*", "scheduler_*"], "what": {"exec_bridge.tools": {}, "scheduler.tools": {}}}})
        );
        assert_eq!(
            leg["can"][TASKS],
            json!({"call": ["reflect", "watch", "list", "get"]})
        );
        assert_eq!(
            leg["can"][GITHUB],
            json!({"call": ["reflect", "watch", "pr_status"]})
        );
        assert_eq!(leg["can"][BUNDLES], json!({"call": ["reflect", "watch"]}));
        assert_eq!(
            leg["can"]["canvas_root"],
            stock_leg()["canvas_root"],
            "the stock line stays"
        );
        let web = disk_record(dir.path(), WEB_ID);
        assert!(
            web["can"]["canvas_root"].is_object(),
            "the stock lines stay: {web}"
        );
        // the cap of the page's line on the leads' terminals (#540): beside what `web` holds
        // there already, and no line of the coding CLI's leg
        let mut makes = web["can"][DEFAULT_ROOT_ID]["create"].clone();
        let terminals = makes["what"]
            .as_object_mut()
            .unwrap()
            .remove("exec_bridge.tools");
        assert_eq!(terminals, Some(json!({})), "{web}");
        assert_eq!(
            makes,
            disk_record(dir.path(), "mcp")["can"][DEFAULT_ROOT_ID]["create"]
        );
        // no second seed
        assert!(!seed(dir.path()).unwrap());
        // each is live under that id at the boot
        let live = boot_and_stop(dir.path()).await;
        for (id, _) in TREE {
            assert!(live.contains_key(id), "{id} is live");
        }
    }

    /// The worker tools' folders (exec `cwd` and `HOME`, the file bridge's `root`) exist
    /// after the first seed, and again on a later start after they were removed.
    #[test]
    fn the_seed_makes_the_worker_folders_on_every_start() {
        let dir = tempfile::TempDir::new().unwrap();
        let (work, home) = (
            crate::worker_exec::work_dir(dir.path()),
            crate::worker_exec::sandbox_home(dir.path()),
        );
        assert!(seed(dir.path()).unwrap());
        assert!(
            work.is_dir() && home.is_dir(),
            "{} {}",
            work.display(),
            home.display()
        );
        std::fs::remove_dir_all(&work).unwrap();
        std::fs::remove_dir_all(dir.path().join("sandbox")).unwrap();
        assert!(
            !seed(dir.path()).unwrap(),
            "the records are not written again"
        );
        assert!(work.is_dir() && home.is_dir());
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
        let stock = dir.path().join(".fantastic/agents/exec");
        assert!(stock.is_dir());
        // deleted by the operator (the lines on a deleted id go with it)
        let k = boot_at(dir.path(), Seed::Team, &[], Some(port)).await;
        for id in [WORKER_EXEC, "exec"] {
            let r = fantastic_kernel::test_support::send_settled(
                &k,
                vec![fantastic_kernel::Item::new(
                    "kernel",
                    json!({"type": "delete_agent", "id": id}),
                )],
            )
            .await
            .remove(0)
            .result;
            assert!(r.get("error").is_none(), "{id}: {r}");
        }
        k.flush_records().await;
        k.stop().await;
        assert!(!stock.is_dir());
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

    /// The lead deletes the agents below it, but not its cadencer, which the blueprint locks:
    /// the lead changes the settings all the same (#536).
    #[tokio::test(flavor = "multi_thread")]
    async fn the_lead_sets_its_cadencer_and_deletes_it_not() {
        let dir = tempfile::TempDir::new().unwrap();
        seed(dir.path()).unwrap();
        let k = boot_at(dir.path(), Seed::Team, &[], None).await;
        let cadencer = crate::tree::CADENCER_ID;
        let rm = |id: &str| json!({"type": "delete_agent", "id": id, "keep_memory": true});
        let gone = as_caller(&k, LEAD, DEFAULT_ROOT_ID, rm(cadencer)).await;
        assert_eq!(gone["reason"], "locked", "{gone}");
        let set = json!({"type": "set", "cadence": 90});
        let set = as_caller(&k, LEAD, cadencer, set).await;
        assert_eq!(set["cadence"], 90, "{set}");
        let other = as_caller(&k, LEAD, DEFAULT_ROOT_ID, rm(WORKER_FILES)).await;
        assert_eq!(other["deleted"], true, "{other}");
        k.stop().await;
    }

    /// The lock is on the cadencer's stored record (#536): a stop and a new start of the
    /// same folder keep it, so the lead's delete is still refused. Once an update clears
    /// the lock the lead deletes the cadencer, and the next start does not seed it again.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_cadencers_lock_outlives_a_restart_and_a_deleted_cadencer_stays_deleted() {
        let dir = tempfile::TempDir::new().unwrap();
        seed(dir.path()).unwrap();
        let k = boot_at(dir.path(), Seed::Team, &[], None)
            .await
            .restart()
            .await;
        let cadencer = crate::tree::CADENCER_ID;
        let rm = json!({"type": "delete_agent", "id": cadencer, "keep_memory": true});
        let gone = as_caller(&k, LEAD, DEFAULT_ROOT_ID, rm.clone()).await;
        assert_eq!(gone["reason"], "locked", "{gone}");
        assert!(live_metas(&k).contains_key(cadencer), "refused, so kept");
        let clear = json!({"type": "update_agent", "id": cadencer, "delete_lock": null});
        let cleared = as_caller(&k, LEAD, DEFAULT_ROOT_ID, clear).await;
        assert_eq!(cleared["updated"], true, "{cleared}");
        let gone = as_caller(&k, LEAD, DEFAULT_ROOT_ID, rm).await;
        assert_eq!(gone["deleted"], true, "{gone}");
        let k = k.restart().await;
        assert!(
            !live_metas(&k).contains_key(cadencer),
            "the next start made the deleted cadencer again"
        );
        assert!(live_metas(&k).contains_key(LEAD), "the lead is there");
        k.stop().await;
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
        let files = dir.path().join(".fantastic/agents/files/agent.yaml");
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
    /// line and the connector's key line. An agent with no line is refused.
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
        let r = as_caller(&k, WORKER_EXEC, "memory", json!({"type": "read"})).await;
        assert!(r.get("error").is_some(), "worker_exec -> memory read: {r}");
        // the page reads what a view asks; it writes nothing there, and a store's rows are the caller's own
        let row = json!({"type": "append", "rows": [{"kind": "task", "content": {}}]});
        let r = as_caller(&k, WS_ID, "memory", row).await;
        assert!(r.get("error").is_some(), "the page -> memory append: {r}");
        let r = as_caller(&k, WS_ID, "memory", json!({"type": "read"})).await;
        assert_eq!(r["total"], 0, "no row of another agent: {r}");
        // a boot made nothing of its own
        assert!(!k.exists("key_mode_setup"));
        k.stop().await;
    }

    /// The lead holds `prune` on the store for the tasks agent below it (team #524: a line is
    /// never wider than its parent's). The store keeps rows under the caller's key, so the
    /// lead's prune reaches the lead's rows and no other agent's, whatever ids it names; and
    /// the registry, which writes the lines of every agent the team makes, holds none.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_leads_prune_reaches_its_own_rows_and_no_other_agents() {
        let dir = tempfile::TempDir::new().unwrap();
        assert!(seed(dir.path()).unwrap());
        let k = boot_at(dir.path(), Seed::Team, &[], None).await;
        let row = |n: u32| json!({"type": "append", "rows": [{"kind": "task", "task_id": "t", "content": {"n": n}}]});
        let mut theirs: Vec<i64> = Vec::new();
        for n in 0..2 {
            let r = as_caller(&k, TASKS, "memory", row(n)).await;
            theirs.push(r["ids"][0].as_i64().unwrap_or_else(|| panic!("{r}")));
        }
        let mine = as_caller(&k, LEAD, "memory", row(9)).await;
        let mine = mine["ids"][0].as_i64().unwrap_or_else(|| panic!("{mine}"));
        // by their ids, then everything below any id
        let by_ids = as_caller(&k, LEAD, "memory", json!({"type": "prune", "ids": theirs})).await;
        assert_eq!(by_ids["pruned"], 0, "{by_ids}");
        let all = as_caller(
            &k,
            LEAD,
            "memory",
            json!({"type": "prune", "before_id": i64::MAX}),
        )
        .await;
        assert!(all["pruned"].as_u64().is_some_and(|n| n >= 1), "{all}");
        let left = as_caller(
            &k,
            TASKS,
            "memory",
            json!({"type": "read", "kinds": ["task"]}),
        )
        .await;
        let ids: Vec<i64> = left["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["id"].as_i64())
            .collect();
        assert_eq!(ids, theirs, "the tasks agent's rows are all there: {left}");
        let own = as_caller(&k, LEAD, "memory", json!({"type": "read", "ids": [mine]})).await;
        assert_eq!(own["rows"], json!([]), "its own row went: {own}");
        // the tasks agent deletes its own by the same verb
        let gone = as_caller(
            &k,
            TASKS,
            "memory",
            json!({"type": "prune", "ids": [theirs[0]]}),
        )
        .await;
        assert_eq!(gone["pruned"], 1, "{gone}");
        // nobody else holds it: the registry cannot hand out what it does not hold
        let live = live_metas(&k);
        let holders: Vec<&String> = live
            .iter()
            .filter(|(_, m)| {
                m["can"]["memory"]["call"]
                    .as_array()
                    .is_some_and(|c| c.iter().any(|v| v == "prune"))
            })
            .map(|(id, _)| id)
            .collect();
        assert_eq!(holders, [LEAD, TASKS], "who holds prune on the store");
        k.stop().await;
    }

    /// The github connector's directive says what its `merge` does since team #412: only
    /// for an agent granted `merge`, and the checks do not stop it (base #952).
    #[test]
    fn the_github_directive_says_the_checks_do_not_stop_a_merge() {
        let doc = declared(Path::new("/team"));
        let d = rec_in(&doc, GITHUB)["directive"].to_string();
        assert!(d.contains("only for an agent granted `merge`"), "{d}");
        assert!(d.contains("its checks do not stop the merge"), "{d}");
    }

    /// The lead's tools sit under it (team #491): the lead reaches them by position, the
    /// connector's key store included (the owner's choice), and holds no written line on that
    /// store, so it hands none out; the connector reads its key by its own line. The page's leg
    /// reaches each tool's renderer and never the key.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_lead_calls_its_tools_by_its_lines_only() {
        let dir = tempfile::TempDir::new().unwrap();
        assert!(seed(dir.path()).unwrap());
        let k = boot_at(dir.path(), Seed::Team, &[], None).await;
        let kernel = k.kernel();
        let may = |who: &str, verb: &str, target: &str| {
            kernel.may_call(&AgentId::from(who), verb, &AgentId::from(target))
        };
        for verb in ["issues", "pr_create", "push", "merge"] {
            assert!(may(LEAD, verb, GITHUB), "the lead's line: {verb}");
        }
        assert!(
            may(LEAD, "get", "github_credentials"),
            "the lead's own tree, by position"
        );
        assert!(
            !may(WS_ID, "get", "github_credentials"),
            "the page's leg reads no key"
        );
        let lead = disk_record(dir.path(), LEAD);
        assert!(lead["can"].get("github_credentials").is_none(), "{lead}");
        assert!(
            may(GITHUB, "get", "github_credentials"),
            "the connector reads its key"
        );
        for tool in [LEAD, TASKS, GITHUB, BUNDLES] {
            assert!(may(WS_ID, "reflect", tool), "the page leg -> {tool}");
        }
        k.stop().await;
    }

    /// The page leg is the stock `canvas_ws`: its stock lines stay and the team adds its lines on the
    /// lead (whose tree holds every chat it creates and the agents a lead makes under itself) and on
    /// the lead's tools beside it: each `reflect`, `watch` and the verbs its view calls (#1125).
    /// On the leads' terminals (#540) and schedulers (#447) alone it holds their own verbs, by a
    /// create line that names no field.
    /// Nothing else and never `*` from the team. The seed checks that the stock `web` above it holds the cap.
    #[test]
    fn the_seeded_page_leg_holds_exactly_its_stock_and_team_lines() {
        let dir = tempfile::TempDir::new().unwrap();
        seed(dir.path()).unwrap();
        let can = disk_record(dir.path(), WS_ID)["can"].clone();
        let mut want = stock_leg();
        want.insert(LEAD.to_string(), json!({"call": ["reflect", "watch", "history", "rows", "status", "send", "stop", "context_clear", "context_fold", "unembed", "inquiries", "setup", "set"],
            "create": {"who": ["exec_bridge_*", "scheduler_*"], "what": {"exec_bridge.tools": {}, "scheduler.tools": {}}}}));
        want.insert(
            TASKS.to_string(),
            json!({"call": ["reflect", "watch", "list", "get"]}),
        );
        want.insert(
            GITHUB.to_string(),
            json!({"call": ["reflect", "watch", "pr_status"]}),
        );
        want.insert(BUNDLES.to_string(), json!({"call": ["reflect", "watch"]}));
        // a terminal of the worker's exec and of the stock `exec`, beside the stock line there
        let terminal = ["start", "write", "resize", "output", "ack"];
        want.insert(WORKER_EXEC.to_string(), json!({"call": terminal}));
        let exec = want["exec"]["call"].as_array_mut().unwrap();
        exec.extend(terminal.map(Value::from));
        assert_eq!(can, Value::Object(want), "{can}");
        for id in [LEAD, TASKS, GITHUB, BUNDLES] {
            assert!(!can[id].to_string().contains("\"*\""), "never `*`: {can}");
        }
    }

    /// The stock page leg's own lines, as fantastic seeds them with no product.
    fn stock_leg() -> Map<String, Value> {
        let dir = tempfile::TempDir::new().unwrap();
        fantastic_tui::seed_dir(&dir.path().join(".fantastic")).unwrap();
        disk_record(dir.path(), WS_ID)["can"]
            .as_object()
            .cloned()
            .unwrap()
    }

    /// The coding CLI's leg (the stock `mcp`) sets a team up by calls: it fills in the shipped
    /// provider (an update; until then the lead's pass on it is refused), fills the tasks; it
    /// reflects, and calls nothing else on, a stock tool, and makes no other kind of agent.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_cli_leg_sets_a_team_up_and_reaches_no_stock_tool() {
        let dir = tempfile::TempDir::new().unwrap();
        assert!(seed(dir.path()).unwrap());
        let k = boot_at(dir.path(), Seed::Team, &[], None).await;
        let may = |verb: &str, target: &str| {
            k.may_call(&AgentId::from("mcp"), verb, &AgentId::from(target))
        };
        assert!(may("pull", TASKS) && may("add", TASKS));
        assert!(may("reflect", DEFAULT_ROOT_ID));
        assert!(
            !may("create_agent", DEFAULT_ROOT_ID),
            "the root: reflect only"
        );
        for (stock, verb) in [("exec", "run"), ("files", "read"), ("files", "write")] {
            assert!(!may(verb, stock), "{stock} {verb}");
        }
        let pass = json!({"type": "complete", "rid": "r1", "messages": [{"role": "user", "content": "hi"}]});
        let unset = as_caller(&k, LEAD, "provider", pass).await;
        assert!(
            unset.to_string().contains("endpoint"),
            "the shipped provider is unconfigured: {unset}"
        );
        let set = as_caller(
            &k,
            "mcp",
            DEFAULT_ROOT_ID,
            json!({"type": "update_agent", "id": "provider",
            "endpoint": "http://127.0.0.1:9/v1/messages", "model": "m"}),
        )
        .await;
        assert!(set.get("error").is_none(), "{set}");
        let made = as_caller(
            &k,
            "mcp",
            DEFAULT_ROOT_ID,
            json!({"type": "create_agent", "parent_id": "provider",
            "id": "provider_keys", "handler_module": "credential_store.tools", "backend": "env"}),
        )
        .await;
        assert_eq!(made["id"], "provider_keys", "its key store: {made}");
        let other = as_caller(
            &k,
            "mcp",
            DEFAULT_ROOT_ID,
            json!({"type": "create_agent", "parent_id": DEFAULT_ROOT_ID,
            "id": "shell", "handler_module": "exec_bridge.tools"}),
        )
        .await;
        assert!(other.get("error").is_some(), "no exec bridge: {other}");
        // the person sets the registry's rules
        let rules = json!({"create": {"lead": ["worker"]}, "lines": {"worker": {"$parent": {"call": ["send"]}}}});
        let set = as_caller(
            &k,
            "mcp",
            DEFAULT_ROOT_ID,
            json!({"type": "update_agent", "id": "bundles", "rules": rules}),
        )
        .await;
        assert!(set.get("error").is_none(), "{set}");
        k.stop().await;
    }

    /// #450: a key that was refused is set again on a RUNNING team by the CLI's leg with the
    /// existing verbs, whether its store keeps the key or its record names an environment
    /// variable (the `env` backend, read-only: a variable cannot change under a running
    /// process). The env-named ref moves to a store (`update_agent`: `backend` and `refs`), then
    /// `set`; a key kept in a store is `set` again. The provider reads the new key on its next
    /// request (it reads at every request), with no restart.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_cli_leg_sets_a_refused_key_again_on_a_running_team() {
        let dir = tempfile::TempDir::new().unwrap();
        assert!(seed(dir.path()).unwrap());
        let k = boot_at(dir.path(), Seed::Team, &[], None).await;
        let mcp = |target: &'static str, p: Value| as_caller(&k, "mcp", target, p);
        let read = || {
            as_caller(
                &k,
                "provider",
                "provider_keys",
                json!({"type": "get", "ref": "model/h", "host": "h"}),
            )
        };
        // the provider's key named by an environment variable that is not set
        let made = mcp(
            DEFAULT_ROOT_ID,
            json!({"type": "create_agent", "parent_id": "provider", "id": "provider_keys",
            "handler_module": "credential_store.tools", "backend": "env",
            "refs": {"model/h": {"host": "h", "env": {"api_key": "TEAM_450_UNSET_KEY"}}}}),
        )
        .await;
        assert_eq!(made["id"], "provider_keys", "{made}");
        assert!(read().await.get("error").is_some(), "no key yet");
        // an env record takes no `set`
        let refused = mcp(
            "provider_keys",
            json!({"type": "set", "ref": "model/h", "fields": {"api_key": "k1"}}),
        )
        .await;
        assert!(refused.get("error").is_some(), "{refused}");
        // the env-named ref moves to a store, and the key is set there
        let file = dir.path().join("keys").join("provider_keys.yaml");
        let moved = mcp(
            DEFAULT_ROOT_ID,
            json!({"type": "update_agent", "id": "provider_keys", "backend": "file",
            "file": file.display().to_string(), "refs": {"model/h": {"host": "h"}}}),
        )
        .await;
        assert!(moved.get("error").is_none(), "{moved}");
        let set = mcp(
            "provider_keys",
            json!({"type": "set", "ref": "model/h", "fields": {"api_key": "k1"}}),
        )
        .await;
        assert_eq!(set["stored"], true, "{set}");
        assert_eq!(read().await["fields"]["api_key"], "k1");
        // a key kept in a store is set again: the next read has it
        let again = mcp(
            "provider_keys",
            json!({"type": "set", "ref": "model/h", "fields": {"api_key": "k2"}}),
        )
        .await;
        assert_eq!(again["stored"], true, "{again}");
        assert_eq!(read().await["fields"]["api_key"], "k2");
        // the shipped connector's store (env) moves the same way
        let gh = mcp(
            DEFAULT_ROOT_ID,
            json!({"type": "update_agent", "id": "github_credentials", "backend": "file",
            "file": dir.path().join("keys").join("github_credentials.yaml").display().to_string(),
            "refs": {"github": {"host": "api.github.com"}}}),
        )
        .await;
        assert!(gh.get("error").is_none(), "{gh}");
        let gset = mcp(
            "github_credentials",
            json!({"type": "set", "ref": "github", "fields": {"token": "t1"}}),
        )
        .await;
        assert_eq!(gset["stored"], true, "{gset}");
        // the page's leg sets no key
        let page = as_caller(
            &k,
            WS_ID,
            "provider_keys",
            json!({"type": "set", "ref": "model/h", "fields": {"api_key": "k3"}}),
        )
        .await;
        assert!(page.get("error").is_some(), "{page}");
        assert_eq!(read().await["fields"]["api_key"], "k2");
        k.stop().await;
    }

    /// Team #540: the person opens a lead's terminal in the page and types into it. The page's leg
    /// holds every verb the terminal's view calls on the terminal a lead made, wherever the lead
    /// stands, and those that start a shell and type into it on the worker's exec and the stock
    /// `exec`, where it runs no command (`run`). It makes no terminal itself.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_page_leg_drives_a_leads_terminal_and_the_shells_of_both_execs() {
        let dir = tempfile::TempDir::new().unwrap();
        assert!(seed(dir.path()).unwrap());
        let k = boot_at(dir.path(), Seed::Team, &[], None).await;
        let made = |parent: &'static str, id: &'static str, bundle: &'static str| {
            let p = json!({"type": "create_agent", "parent_id": parent, "id": id,
                "handler_module": bundle});
            as_caller(&k, BUNDLES, DEFAULT_ROOT_ID, p)
        };
        for (parent, id, bundle) in [
            (LEAD, "lead_two", "lead"),
            (LEAD, "exec_bridge_aaaaaa", "exec_bridge.tools"),
            ("lead_two", "exec_bridge_bbbbbb", "exec_bridge.tools"),
        ] {
            let r = made(parent, id, bundle).await;
            assert_eq!(r["id"], id, "{r}");
        }
        let may = |verb: &str, target: &str| {
            k.may_call(&AgentId::from(WS_ID), verb, &AgentId::from(target))
        };
        for verb in [
            "reflect",
            "watch",
            "status",
            "start",
            "output",
            "write",
            "ack",
            "resize",
            "paste_image",
        ] {
            for terminal in ["exec_bridge_aaaaaa", "exec_bridge_bbbbbb"] {
                assert!(may(verb, terminal), "{terminal} {verb}");
            }
        }
        for exec in [WORKER_EXEC, "exec"] {
            for verb in [
                "watch", "status", "start", "output", "write", "ack", "resize",
            ] {
                assert!(may(verb, exec), "{exec} {verb}");
            }
            for verb in ["run", "paste_image"] {
                assert!(!may(verb, exec), "{exec} {verb}");
            }
        }
        // the person types into it: the page's leg starts the shell and writes to it
        let fields = json!({"type": "update_agent", "id": "exec_bridge_aaaaaa", "cwd": "work",
            "shell": "login", "env": {"SHELL": "/bin/sh"}});
        let set = fantastic_kernel::test_support::send_settled(
            &k,
            vec![fantastic_kernel::Item::new(DEFAULT_ROOT_ID, fields)],
        )
        .await
        .remove(0)
        .result;
        assert!(set.get("error").is_none(), "{set}");
        let on = json!({"type": "start", "pty": {"cols": 80, "rows": 24}});
        let on = as_caller(&k, WS_ID, "exec_bridge_aaaaaa", on).await;
        let typed = json!({"type": "write", "job_id": on["job_id"], "data": "exit\n"});
        let typed = as_caller(&k, WS_ID, "exec_bridge_aaaaaa", typed).await;
        assert!(typed["written"].is_number(), "{on}: {typed}");
        // a create line on no field is no way to a shell of the page's own
        let r = as_caller(
            &k,
            WS_ID,
            DEFAULT_ROOT_ID,
            json!({"type": "create_agent", "parent_id": LEAD,
            "id": "exec_bridge_cccccc", "handler_module": "exec_bridge.tools",
            "cwd": "/", "inherit_env": ["*"], "shell": "login"}),
        )
        .await;
        assert!(r.get("error").is_some(), "{r}");
        assert!(!k.exists("exec_bridge_cccccc"));
        k.stop().await;
    }

    /// Team #447: the person pauses, resumes and deletes a scheduled job in the page. The page's
    /// leg holds the verbs the scheduler's view calls on a scheduler under a lead whose id is the
    /// registry's (`scheduler_…`), wherever the lead stands, and the scheduler's reflect shows it
    /// those verbs (what the view draws its controls from). A scheduler under another id gets
    /// neither its list nor a control, nor does the cadencer.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_page_leg_pauses_resumes_and_deletes_a_leads_job_and_no_other_scheduler() {
        let dir = tempfile::TempDir::new().unwrap();
        assert!(seed(dir.path()).unwrap());
        let k = boot_at(dir.path(), Seed::Team, &[], None).await;
        for (parent, id, bundle) in [
            (LEAD, "lead_two", "lead"),
            (LEAD, "scheduler_aaaaaa", "scheduler.tools"),
            ("lead_two", "scheduler_bbbbbb", "scheduler.tools"),
            (LEAD, "job_coverage", "scheduler.tools"),
        ] {
            let p = json!({"type": "create_agent", "parent_id": parent, "id": id,
                "handler_module": bundle});
            let r = as_caller(&k, BUNDLES, DEFAULT_ROOT_ID, p).await;
            assert_eq!(r["id"], id, "{r}");
        }
        let may = |verb: &str, target: &str| {
            k.may_call(&AgentId::from(WS_ID), verb, &AgentId::from(target))
        };
        const CONTROLS: [&str; 5] = ["list", "history", "pause", "resume", "unschedule"];
        for verb in CONTROLS {
            for job in ["scheduler_aaaaaa", "scheduler_bbbbbb"] {
                assert!(may(verb, job), "{job} {verb}");
            }
            // it reads every agent, as its view does, and controls those the registry named
            assert_eq!(
                may(verb, "job_coverage"),
                ["list", "history"].contains(&verb),
                "job_coverage {verb}"
            );
        }
        for verb in ["pause", "resume", "unschedule"] {
            assert!(!may(verb, "cadencer"), "cadencer {verb}");
        }
        // what the view draws its controls from: the verbs the scheduler's reflect shows the page
        let shown = |r: &Value| {
            let verbs = r["verbs"].as_object().cloned().unwrap_or_default();
            CONTROLS
                .iter()
                .filter(|v| verbs.contains_key(**v))
                .copied()
                .collect::<Vec<_>>()
        };
        let seen = as_caller(&k, WS_ID, "scheduler_aaaaaa", json!({"type": "reflect"})).await;
        assert_eq!(shown(&seen), CONTROLS, "{seen}");
        let seen = as_caller(&k, WS_ID, "job_coverage", json!({"type": "reflect"})).await;
        assert_eq!(shown(&seen), ["list", "history"], "{seen}");
        // a job, then the person's three buttons as the page's leg sends them
        let job = json!({"type": "schedule", "target": "scheduler_aaaaaa",
            "payload": {"type": "list"}, "interval_seconds": 3600});
        let made = fantastic_kernel::test_support::send_settled(
            &k,
            vec![fantastic_kernel::Item::new("scheduler_aaaaaa", job)],
        )
        .await
        .remove(0)
        .result;
        let sid = made["schedule_id"]
            .as_str()
            .unwrap_or_else(|| panic!("{made}"))
            .to_string();
        let press = |verb: &'static str| {
            as_caller(
                &k,
                WS_ID,
                "scheduler_aaaaaa",
                json!({"type": verb, "schedule_id": sid}),
            )
        };
        let listed = || as_caller(&k, WS_ID, "scheduler_aaaaaa", json!({"type": "list"}));
        let r = press("pause").await;
        assert_eq!(r["paused"], json!(true), "{r}");
        assert_eq!(listed().await["schedules"][0]["paused"], json!(true));
        let r = press("resume").await;
        assert_eq!(r["resumed"], json!(true), "{r}");
        assert_eq!(listed().await["schedules"][0]["paused"], json!(false));
        let r = press("unschedule").await;
        assert_eq!(r["removed"], json!(true), "{r}");
        assert_eq!(listed().await["schedules"], json!([]));
        // on a scheduler under another id the same call is refused
        let no = as_caller(
            &k,
            WS_ID,
            "job_coverage",
            json!({"type": "pause", "schedule_id": sid}),
        )
        .await;
        assert!(no.get("error").is_some(), "{no}");
        k.stop().await;
    }

    /// The worker's tools sit under the lead (team #491): the page's leg holds a line on the
    /// lead's whole tree, and none of its verbs runs a command or writes a file there. The lead
    /// holds its own lines on them.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_page_leg_is_refused_on_the_workers_tools() {
        let dir = tempfile::TempDir::new().unwrap();
        assert!(seed(dir.path()).unwrap());
        let k = boot_at(dir.path(), Seed::Team, &[], None).await;
        for (tool, verb) in [(WORKER_EXEC, "run"), (WORKER_FILES, "write")] {
            assert!(k.exists(tool), "{tool} is made");
            assert!(
                !k.may_call(&AgentId::from(WS_ID), verb, &AgentId::from(tool)),
                "{WS_ID} -> {tool} {verb}"
            );
            // the lead holds its own line on the tool
            let ok = as_caller(&k, LEAD, tool, json!({"type": "reflect"})).await;
            assert!(ok.get("error").is_none(), "{LEAD} -> {tool} reflect: {ok}");
        }
        k.stop().await;
    }
}

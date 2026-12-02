//! THE HARNESS'S OWN UNITS (the old `run.py --selftest`, the parts that are pure): the ssh
//! twins' scripts give the box no backend and leave no placeholder unbound, the bridge's lines,
//! the stream check and its mutations, the remote kernel's start line, fleets laid as layers,
//! and the kernel log's call lines. `cargo test --manifest-path e2e/Cargo.toml` runs them.

use crate::ssh::{self, BACKEND_VERBS, BRIDGE};
use crate::team;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn tests_dir() -> PathBuf {
    crate::e2e_dir().join("tests")
}

/// `(name, script)` of every `cli_ssh` twin.
fn ssh_scripts() -> Vec<(String, Vec<Value>)> {
    let mut out = Vec::new();
    let group = tests_dir().join("cli_ssh");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&group)
        .expect("e2e/tests/cli_ssh")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("script.json").is_file())
        .collect();
    dirs.sort();
    for d in dirs {
        let text = std::fs::read_to_string(d.join("script.json")).expect("a script");
        let turns: Vec<Value> = serde_json::from_str(&text).expect("a JSON list of turns");
        out.push((
            d.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
            turns,
        ));
    }
    out
}

fn calls(turns: &[Value]) -> impl Iterator<Item = &Value> {
    turns
        .iter()
        .flat_map(|t| t["calls"].as_array().into_iter().flatten())
}

#[test]
fn no_script_puts_a_backend_on_the_box() {
    let scripts = ssh_scripts();
    assert!(scripts.len() >= 7, "the cli_ssh twins: {}", scripts.len());
    let mut bad = Vec::new();
    for (name, turns) in &scripts {
        for c in calls(turns) {
            // what reaches the box: a call through the bridge, or an ssh the exec agent runs
            let to_box = c["target"] == BRIDGE
                || (c["target"] == crate::cli::EXEC && c["args"]["command"] == "ssh");
            if !to_box {
                continue;
            }
            let text = c["args"].to_string();
            if text.contains("backend")
                || text.contains("\"endpoint\"")
                || text.contains("endpoint:")
            {
                bad.push(format!("{name}: {}", crate::cut(&text, 200)));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "a script makes an AI agent or names a model endpoint on the box: {bad:?}"
    );
}

#[test]
fn every_ssh_placeholder_is_one_the_box_binds() {
    let bound: BTreeSet<&str> = [
        "ssh_port",
        "ssh_key",
        "tunnel_port",
        "master_guid",
        "remote_git_url",
        "forge_port",
    ]
    .into_iter()
    .chain(crate::folds::ROW_NAMES)
    .collect();
    let r = regex::Regex::new(r"\{\{(\w+)\}\}").expect("a valid pattern");
    let mut left = Vec::new();
    for (name, turns) in ssh_scripts() {
        let text = Value::Array(turns).to_string();
        for c in r.captures_iter(&text) {
            if !bound.contains(&c[1]) {
                left.push(format!("{name}: {}", &c[1]));
            }
        }
    }
    assert!(left.is_empty(), "placeholders no bind fills: {left:?}");
}

#[test]
fn the_bridge_holds_backend_verbs_only_on_the_backends_named() {
    let r = ssh::bridge_record(&["w2"], 4100);
    assert_eq!(r["can"], json!({"w2": {"call": BACKEND_VERBS}}));
    assert_eq!(r["peer_id"], ssh::LEG);
    assert!(ssh::bridge_record(&[], 4100).get("can").is_none());
}

#[test]
fn the_remote_kernel_starts_in_the_tunnel_session() {
    assert_eq!(
        ssh::kernel_start_command(),
        "mkdir -p w && cd w && echo $$ > team.pid && exec fantastic_team --headless >> team.log 2>&1"
    );
}

#[test]
fn streamed_refuses_each_mutation() {
    let row = |ty: Value, phase: Option<&str>, client: &str| {
        let mut r = json!({"type": ty, "client_id": client});
        if let Some(p) = phase {
            r["phase"] = json!(p);
        }
        r
    };
    let good = vec![
        row(json!("status"), Some("thinking"), "w2"),
        row(json!("status"), Some("streaming"), "w2"),
        row(json!("part_start"), None, "w2"),
        row(json!("part_delta"), None, "w2"),
        row(json!("part_end"), None, "w2"),
        row(json!("status"), Some("done"), "w2"),
    ];
    let (ok, why) = ssh::streamed(&good, "w2");
    assert!(
        ok,
        "status and part_* before done is a stream that crossed: {why}"
    );
    let other: Vec<Value> = good
        .iter()
        .map(|r| {
            let mut r = r.clone();
            r["client_id"] = json!("other");
            r
        })
        .collect();
    let mutations: BTreeMap<&str, Vec<Value>> = [
        ("unwatched (nothing arrived)", vec![]),
        (
            "a refused watch (an error event)",
            vec![json!({"type": null, "error": "unauthorized", "reason": "unauthorized"})],
        ),
        (
            "parts only after done",
            vec![
                row(json!("status"), Some("thinking"), "w2"),
                row(json!("status"), Some("done"), "w2"),
                row(json!("part_start"), None, "w2"),
            ],
        ),
        (
            "no part at all",
            vec![
                row(json!("status"), Some("thinking"), "w2"),
                row(json!("status"), Some("done"), "w2"),
            ],
        ),
        (
            "no status before the parts",
            vec![
                row(json!("part_start"), None, "w2"),
                row(json!("status"), Some("done"), "w2"),
            ],
        ),
        ("another client's stream", other),
        ("never done", good[..good.len() - 1].to_vec()),
    ]
    .into_iter()
    .collect();
    let leaked: Vec<&&str> = mutations
        .iter()
        .filter(|(_, rows)| ssh::streamed(rows, "w2").0)
        .map(|(k, _)| k)
        .collect();
    assert!(leaked.is_empty(), "streamed let through: {leaked:?}");
}

fn put(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().expect("a parent")).expect("a folder");
    std::fs::write(p, text).expect("a write");
}

#[test]
fn fleets_lay_in_layers() {
    let tmp = fantastic_e2e::oslayer::mkdtemp("team-e2e-selftest-fleet-").expect("a temp dir");
    put(&tmp, "one/agents/user/agent.yaml", "id: user\nfrom: one\n");
    put(
        &tmp,
        "one/agents/user/agents/lead/agent.yaml",
        "id: lead\nhost: \"{{host}}\"\n",
    );
    put(&tmp, "two/agents/user/agent.yaml", "id: user\nfrom: two\n");
    put(&tmp, "own/agents/user/agents/w1/agent.yaml", "id: w1\n");
    let layers = vec![tmp.join("one"), tmp.join("two")];
    let mut vars = BTreeMap::new();
    vars.insert("host".to_string(), "h:1".to_string());
    let files: BTreeMap<String, String> = team::fleet_files(&layers, &vars, Some(&tmp.join("own")))
        .expect("the layers lay")
        .into_iter()
        .collect();
    assert_eq!(
        files["agents/user/agent.yaml"], "id: user\nfrom: two\n",
        "a later layer replaces a file whole"
    );
    assert_eq!(
        files["agents/user/agents/lead/agent.yaml"], "id: lead\nhost: \"h:1\"\n",
        "a mark is filled"
    );
    assert!(
        files.contains_key("agents/user/agents/w1/agent.yaml"),
        "the own folder lays last"
    );
    assert!(
        team::fleet_files(&layers, &BTreeMap::new(), None).is_err(),
        "an unknown mark is an error"
    );
    assert!(
        team::fleet_files(&[tmp.join("none")], &vars, None).is_err(),
        "a missing layer is an error"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn every_fleet_layer_a_test_names_exists() {
    let fleets = crate::e2e_dir().join("fleets");
    let have: Vec<String> = std::fs::read_dir(&fleets)
        .expect("e2e/fleets")
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    let mut missing = Vec::new();
    for path in fantastic_e2e::oslayer::walk(&tests_dir()) {
        if path.file_name().is_none_or(|n| n != "test.yaml") {
            continue;
        }
        let doc: Value =
            serde_yaml::from_str(&std::fs::read_to_string(&path).expect("a test.yaml"))
                .expect("YAML");
        for (k, v) in doc.as_object().into_iter().flatten() {
            if k != "fleet" && !k.starts_with("fleet_") {
                continue;
            }
            for layer in v.as_str().unwrap_or("").split_whitespace() {
                let ok = match layer.split_once("{{") {
                    Some((head, _)) => have.iter().any(|h| h.starts_with(head)),
                    None => have.iter().any(|h| h == layer),
                };
                if !ok {
                    missing.push(format!("{}: {layer}", path.display()));
                }
            }
        }
    }
    assert!(
        missing.is_empty(),
        "fleet layers with no folder under e2e/fleets: {missing:?}"
    );
}

#[test]
fn the_log_reads_as_calls_in_order() {
    let log = "[7] kernel_state call reflect\n[8] kernel_state settle\n[51] remote_ws call inbound_call\n[52] worker_exec call run\n";
    let seen = team::log_calls(log);
    assert_eq!(
        seen,
        vec![
            ("kernel_state".to_string(), "reflect".to_string()),
            ("remote_ws".to_string(), "inbound_call".to_string()),
            ("worker_exec".to_string(), "run".to_string()),
        ]
    );
    assert!(team::in_order(
        &seen,
        &[("remote_ws", "inbound_call"), ("worker_exec", "run")]
    ));
    assert!(!team::in_order(
        &seen,
        &[("worker_exec", "run"), ("remote_ws", "inbound_call")]
    ));
}

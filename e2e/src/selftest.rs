//! THE HARNESS'S OWN UNITS (the parts that are pure): the ssh
//! twins' scripts put nothing of the team on the box and leave no placeholder unbound, the box's
//! ssh config, the setup steps the tests name, and the kernel log's call lines.
//! `cargo test --manifest-path e2e/Cargo.toml` runs them.

use crate::team;
use serde_json::Value;
use std::collections::BTreeSet;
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
fn no_script_puts_the_team_on_the_box() {
    let scripts = ssh_scripts();
    assert!(scripts.len() >= 7, "the cli_ssh twins: {}", scripts.len());
    let mut bad = Vec::new();
    for (name, turns) in &scripts {
        for c in calls(turns) {
            // what reaches the box: an ssh the exec agent runs
            if !(c["target"] == crate::cli::EXEC && c["args"]["command"] == "ssh") {
                continue;
            }
            let text = c["args"].to_string();
            if text.contains("fantastic")
                || text.contains("backend")
                || text.contains("\"endpoint\"")
                || text.contains("endpoint:")
            {
                bad.push(format!("{name}: {}", crate::cut(&text, 200)));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "a script runs the team or names a model endpoint on the box: {bad:?}"
    );
}

#[test]
fn every_ssh_placeholder_is_one_the_box_binds() {
    // `parent` is filled at play (the agent that handed the lane its task), the others by the bind
    let bound: BTreeSet<&str> = ["ssh_config", "remote_git_url", "run_dir", "parent"]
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
fn the_box_is_reached_by_its_config_only() {
    let cfg = crate::remote::ssh_config(4100, Path::new("/k/id_remote"));
    for line in [
        "Host box",
        "HostName 127.0.0.1",
        "Port 4100",
        "User team",
        "IdentityFile /k/id_remote",
        "IdentitiesOnly yes",
        "BatchMode yes",
    ] {
        assert!(cfg.contains(line), "{line:?} in {cfg}");
    }
    assert_eq!(
        crate::remote::ssh_argv(Path::new("/r/ssh_config"), Some("true")),
        ["ssh", "-F", "/r/ssh_config", "box", "true"]
    );
}

#[test]
fn every_setup_step_a_test_names_is_a_step() {
    let mut unknown = Vec::new();
    for path in fantastic_e2e::oslayer::walk(&tests_dir()) {
        if path.file_name().is_none_or(|n| n != "test.yaml") {
            continue;
        }
        let doc: Value =
            serde_yaml::from_str(&std::fs::read_to_string(&path).expect("a test.yaml"))
                .expect("YAML");
        for (k, v) in doc.as_object().into_iter().flatten() {
            if k != "setup" && !k.starts_with("setup_") {
                continue;
            }
            for step in v.as_str().unwrap_or("").split_whitespace() {
                if !crate::setup::is_step(step) {
                    unknown.push(format!("{}: {step}", path.display()));
                }
            }
        }
    }
    assert!(unknown.is_empty(), "setup steps no code runs: {unknown:?}");
}

#[test]
fn the_log_reads_as_calls_in_order() {
    let log = "[7] kernel_state call reflect\n[8] kernel_state settle\n[51] worker_git call fetch\n[52] worker_exec call run\n";
    let seen = team::log_calls(log);
    assert_eq!(
        seen,
        vec![
            ("kernel_state".to_string(), "reflect".to_string()),
            ("worker_git".to_string(), "fetch".to_string()),
            ("worker_exec".to_string(), "run".to_string()),
        ]
    );
    assert!(team::in_order(
        &seen,
        &[("worker_git", "fetch"), ("worker_exec", "run")]
    ));
    assert!(!team::in_order(
        &seen,
        &[("worker_exec", "run"), ("worker_git", "fetch")]
    ));
}

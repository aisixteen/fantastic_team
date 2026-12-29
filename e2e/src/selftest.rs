//! THE HARNESS'S OWN UNITS (the parts that are pure): the ssh
//! twins' scripts put nothing of the team on the box and leave no placeholder unbound, the box's
//! ssh config, the setup steps the tests name, the kernel log's call lines, and what keeps
//! scenarios that run at once apart (ports, run and scratch folders, temp and home, the box's
//! container and image build).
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
    // `parent` is filled at play (the agent that handed the lane its task), `forge_url` by the
    // world itself, the others by the bind
    let names = [
        "ssh_config",
        "remote_git_url",
        "run_dir",
        "forge_url",
        "parent",
    ];
    let bound: BTreeSet<&str> = names.into_iter().chain(crate::folds::ROW_NAMES).collect();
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

/// The tests on a real model run the shipped team, its cadencer on.
#[test]
fn no_real_model_test_switches_the_cadencer_off() {
    let mut off = Vec::new();
    for path in fantastic_e2e::oslayer::walk(&tests_dir()) {
        if path.file_name().is_none_or(|n| n != "test.yaml") {
            continue;
        }
        let doc: Value =
            serde_yaml::from_str(&std::fs::read_to_string(&path).expect("a test.yaml"))
                .expect("YAML");
        let steps = doc["setup"].as_str().unwrap_or("");
        if doc["costs"] != "free" && steps.split_whitespace().any(|s| s == "cadencer") {
            off.push(path.display().to_string());
        }
    }
    assert!(off.is_empty(), "{} tests: {off:?}", off.len());
}

/// A bundle a test lays under a shipped card's name would run in that card's place.
#[test]
fn no_bundle_of_a_test_takes_the_place_of_a_shipped_card() {
    let shipped: BTreeSet<_> = std::fs::read_dir(crate::cli::repo_bundles())
        .expect("the shipped cards")
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert!(!shipped.is_empty());
    let over: Vec<PathBuf> = fantastic_e2e::oslayer::walk(&tests_dir())
        .into_iter()
        .filter(|p| p.file_name().is_some_and(|n| n == "bundle.yaml"))
        .filter(|p| {
            p.parent()
                .and_then(Path::file_name)
                .is_some_and(|n| shipped.contains(n))
        })
        .collect();
    assert!(over.is_empty(), "{over:?}");
}

/// A world in `root` whose team binary is `script`, run by `sh` (its channel file is `$EP`).
#[cfg(unix)]
pub(crate) async fn world(
    root: &Path,
    plug: crate::ctx::Plug,
    script: &str,
) -> crate::ctx::TeamCtx {
    use std::process::Command;
    let run_dir = root.join("run");
    std::fs::create_dir_all(&run_dir).expect("the run folder");
    let binary = root.join("team");
    let text = format!(
        "#!/bin/sh\nEP='{}'\n{script}\n",
        team::channel(&run_dir).display()
    );
    // written by a process of its own: a file this one still holds open is not executable
    let made = Command::new("sh")
        .args([
            "-c",
            "printf '%s' \"$1\" > \"$2\" && chmod +x \"$2\"",
            "sh",
            &text,
        ])
        .arg(&binary)
        .status()
        .expect("sh");
    assert!(made.success());
    crate::ctx::TeamCtx {
        name: "unit".into(),
        dir: root.to_path_buf(),
        doc: serde_json::Map::new(),
        work: run_dir.clone(),
        repo: run_dir.join("repo"),
        binary,
        plug,
        forge: crate::forge::Forge::start(&run_dir.join("forge"))
            .await
            .expect("a forge"),
        vars: std::collections::BTreeMap::new(),
        team: None,
        secrets: crate::ctx::Keys::default(),
        lead: "lead".into(),
        elapsed: 0.0,
        run_dir,
    }
}

/// A team that does not end its stop with exit 0 fails its test, whatever the probe did with
/// the code; one the test killed on purpose does not.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_bad_stop_fails_the_test() {
    const WAIT: &str = "touch \"$EP\"\nwhile :; do sleep 0.05; done";
    for (trap, kill, by_probe, good) in [
        ("trap 'exit 0' TERM", false, true, true),
        ("trap 'exit 3' TERM", false, true, false),
        ("trap 'exit 3' TERM", false, false, false),
        ("", false, true, false),
        ("trap 'exit 3' TERM", true, true, true),
    ] {
        let root = unit_dir("stop");
        let script = tests_dir().join("cli/single_lead/script.json");
        let plug = crate::scripted::Scripted::load(&script, serde_json::Map::new())
            .await
            .expect("a plug");
        let mut t = world(
            &root,
            crate::ctx::Plug::Scripted(plug),
            &format!("{trap}\n{WAIT}"),
        )
        .await;
        let mut one = team::Team::new(&t.binary, &t.work, &[]);
        one.start_headless().await.expect("a start");
        t.team = Some(one);
        if kill {
            t.team_mut().kill().await;
        } else if by_probe {
            t.team_mut().stop().await;
        }
        let mut v = crate::check::V::new("unit");
        t.close(&mut v).await;
        assert_eq!(
            v.ok(),
            good,
            "{trap:?}, killed {kill}, stopped by the probe {by_probe}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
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

/// A fresh folder for one unit, removed by the unit.
fn unit_dir(name: &str) -> PathBuf {
    fantastic_e2e::oslayer::mkdtemp(&format!("team-e2e-unit-{name}-")).expect("a temp folder")
}

#[test]
fn a_headless_start_serves_the_web_ui_on_the_port_given_only() {
    let given = |a: &[&str]| a.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
    assert_eq!(crate::cli::start_args(None, None), given(&["--headless"]));
    assert_eq!(
        crate::cli::start_args(None, Some(41_234)),
        given(&["webui", "--port", "41234"])
    );
    assert_eq!(
        crate::cli::start_args(Some(&given(&["--headless"])), Some(41_235)),
        crate::cli::webui_args(41_235)
    );
    // a test's own words are kept, the web UI's port included
    let own = given(&["webui", "--port", "40001"]);
    assert_eq!(crate::cli::start_args(Some(&own), Some(41_236)), own);
    assert_eq!(crate::cli::start_args(Some(&own), None), own);
}

/// #325: a start on a port taken before the team bound it starts again with a new `--port`
/// in its words, nothing else changed.
#[test]
fn a_restart_gets_a_new_port_in_its_words() {
    let words = |a: &[&str]| a.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
    let w = words(&["webui", "--port", "54131"]);
    assert_eq!(team::port_of(&w), Some(54_131));
    assert_eq!(
        team::with_port(&w, 40_002),
        words(&["webui", "--port", "40002"])
    );
    assert_eq!(team::port_of(&words(&["--headless"])), None);
    assert_eq!(
        team::with_port(&words(&["--headless"]), 40_002),
        words(&["--headless"])
    );
}

#[test]
fn each_team_has_its_own_home_and_temp_and_the_harness_channel_folder() {
    let root = unit_dir("team");
    let (a, b) = (root.join("cli/one"), root.join("cli/two"));
    let ta = team::Team::new(Path::new("/bin/true"), &a, &[]);
    let tb = team::Team::new(Path::new("/bin/true"), &b, &[]);
    let var = |t: &team::Team, k: &str| {
        t.env
            .iter()
            .find(|(x, _)| x == k)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    assert_eq!(var(&ta, "HOME"), a.join("home").display().to_string());
    assert_eq!(
        var(&ta, "TMPDIR"),
        root.join("cli/one.tmp").display().to_string()
    );
    assert_eq!(team::tmp_path(&a), root.join("cli/one.tmp"));
    assert_ne!(var(&ta, "TMPDIR"), var(&tb, "TMPDIR"));
    assert_ne!(var(&ta, "HOME"), var(&tb, "HOME"));
    assert!(a.join("home").is_dir() && team::tmp_path(&a).is_dir());
    // the temp folder is beside the run folder, not in its files root
    assert!(!team::tmp_path(&a).starts_with(&a));
    #[cfg(unix)]
    {
        let folder = fantastic_e2e::mcp::session::channel_folder();
        let base = folder.parent().expect("a base").display().to_string();
        assert_eq!(var(&ta, "XDG_RUNTIME_DIR"), base);
        assert_eq!(var(&tb, "XDG_RUNTIME_DIR"), base);
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn runs_that_ask_at_once_get_folders_of_their_own() {
    let root = unit_dir("fresh");
    let n = 8;
    let gate = std::sync::Arc::new(std::sync::Barrier::new(n));
    let made: Vec<PathBuf> = (0..n)
        .map(|_| {
            let (root, gate) = (root.clone(), gate.clone());
            std::thread::spawn(move || {
                gate.wait();
                crate::ctx::fresh_dir(&root, "cli/single_lead").expect("a folder")
            })
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|h| h.join().expect("a thread"))
        .collect();
    let distinct: BTreeSet<&PathBuf> = made.iter().collect();
    assert_eq!(distinct.len(), n, "{made:?}");
    assert!(made.contains(&root.join("cli/single_lead")));
    assert!(made.contains(&root.join(format!("cli/single_lead.{n}"))));
    assert!(made.iter().all(|d| d.is_dir()));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_scratch_folder_is_the_runs_own_and_outside_its_files_root() {
    let root = unit_dir("scratch");
    let run = root.join("cli_ssh/single_lead");
    std::fs::create_dir_all(&run).expect("the run folder");
    let one = crate::ctx::scratch_dir(&run, "server").expect("a scratch folder");
    let two = crate::ctx::scratch_dir(&run, "server").expect("a scratch folder");
    assert_eq!(one, team::tmp_path(&run).join("server"));
    assert_eq!(two, team::tmp_path(&run).join("server.2"));
    assert!(!one.starts_with(&run) && one.is_dir() && two.is_dir());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_box_image_is_built_once_for_runs_that_start_together() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier};
    let root = unit_dir("image");
    let lock = root.join("box.lock");
    let made = Arc::new(AtomicBool::new(false));
    let builds = Arc::new(AtomicUsize::new(0));
    let n = 6;
    let gate = Arc::new(Barrier::new(n));
    let built: Vec<bool> = (0..n)
        .map(|_| {
            let (lock, made, builds, gate) =
                (lock.clone(), made.clone(), builds.clone(), gate.clone());
            std::thread::spawn(move || {
                gate.wait();
                crate::remote::build_once(
                    &lock,
                    || made.load(Ordering::SeqCst),
                    || {
                        builds.fetch_add(1, Ordering::SeqCst);
                        made.store(true, Ordering::SeqCst);
                        Ok(())
                    },
                )
                .expect("the build")
            })
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|h| h.join().expect("a thread"))
        .collect();
    assert_eq!(builds.load(Ordering::SeqCst), 1);
    assert_eq!(built.iter().filter(|b| **b).count(), 1, "{built:?}");
    // made already: no build, no lock file needed
    let again = crate::remote::build_once(
        &root.join("other.lock"),
        || true,
        || Err("no build when the image is there".into()),
    );
    assert!(!again.expect("no build"));
    // a failed build is the caller's error
    let failed = crate::remote::build_once(
        &root.join("fail.lock"),
        || false,
        || Err("the build failed".into()),
    );
    assert!(failed.is_err());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn each_box_has_its_own_container_and_a_port_podman_picks() {
    let names: BTreeSet<String> = (0..32).map(|_| crate::remote::container_name()).collect();
    assert_eq!(names.len(), 32);
    let pid = format!("e2e-remote-{}-", std::process::id());
    assert!(names.iter().all(|n| n.starts_with(&pid)), "{names:?}");
    let args = crate::remote::run_args(
        "e2e-remote-1-ab",
        vec!["--network".into(), "x".into()],
        "img:t",
    );
    assert_eq!(
        args,
        [
            "run",
            "-d",
            "--name",
            "e2e-remote-1-ab",
            "--network",
            "x",
            "-p",
            "127.0.0.1::22",
            "-e",
            "AUTHORIZED_KEY",
            "img:t"
        ]
    );
}

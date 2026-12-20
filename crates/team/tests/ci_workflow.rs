//! Checks on the manual CI workflow (`.github/workflows/ci.yml`, #46). CI runs by
//! hand only: the trigger is `workflow_dispatch` and nothing else.

use std::path::PathBuf;

use serde_yaml::Value;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn raw() -> String {
    let path = repo_root().join(".github").join("workflows").join("ci.yml");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn doc() -> Value {
    serde_yaml::from_str(&raw()).expect("ci.yml parses as YAML")
}

/// YAML 1.1 reads a bare `on:` key as the boolean true; serde_yaml 0.9 reads it as
/// the string "on". Accept both.
fn key<'a>(map: &'a Value, name: &str) -> Option<&'a Value> {
    let m = map.as_mapping()?;
    m.get(Value::String(name.to_string())).or_else(|| {
        if name == "on" {
            m.get(Value::Bool(true))
        } else {
            None
        }
    })
}

fn triggers(doc: &Value) -> &Value {
    key(doc, "on").expect("ci.yml has an `on:` block")
}

fn job<'a>(doc: &'a Value, name: &str) -> &'a Value {
    key(key(doc, "jobs").expect("ci.yml has `jobs:`"), name)
        .unwrap_or_else(|| panic!("job `{name}` missing"))
}

fn needs(job: &Value) -> Vec<String> {
    match key(job, "needs") {
        None => Vec::new(),
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Sequence(seq)) => seq
            .iter()
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .collect(),
        Some(other) => panic!("unexpected needs shape: {other:?}"),
    }
}

fn if_text(job: &Value) -> String {
    key(job, "if")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn run_text(job: &Value) -> String {
    let steps = key(job, "steps")
        .and_then(Value::as_sequence)
        .expect("job has steps");
    steps
        .iter()
        .filter_map(|s| key(s, "run").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The unit legs run as parallel jobs; together they are what a single `units` job used to be.
const UNIT_LEGS: [&str; 2] = ["lint", "test"];

fn unit_legs_run_text(doc: &Value) -> String {
    UNIT_LEGS
        .iter()
        .map(|name| run_text(job(doc, name)))
        .collect::<Vec<_>>()
        .join("\n")
}

fn unit_legs() -> Vec<String> {
    UNIT_LEGS.iter().map(|s| s.to_string()).collect()
}

#[test]
fn ci_workflow_parses_and_is_dispatch_only() {
    let doc = doc();
    let on = triggers(&doc).as_mapping().expect("`on:` is a mapping");
    let keys: Vec<String> = on
        .keys()
        .map(|k| k.as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        keys,
        vec!["workflow_dispatch".to_string()],
        "triggers: {keys:?}"
    );
    for banned in [
        "push",
        "pull_request",
        "pull_request_target",
        "schedule",
        "release",
        "tags",
        "workflow_call",
    ] {
        assert!(
            !keys.iter().any(|k| k == banned),
            "trigger {banned} must not be set"
        );
    }
}

#[test]
fn ci_workflow_has_e2e_boolean_input_default_false() {
    let doc = doc();
    let e2e = key(
        key(
            key(triggers(&doc), "workflow_dispatch").expect("workflow_dispatch"),
            "inputs",
        )
        .expect("workflow_dispatch has inputs"),
        "e2e",
    )
    .expect("input `e2e` exists");
    assert_eq!(key(e2e, "type").and_then(Value::as_str), Some("boolean"));
    assert_eq!(key(e2e, "default"), Some(&Value::Bool(false)));
}

#[test]
fn ci_units_cover_three_oses_and_three_checks() {
    let doc = doc();
    for leg in ["lint", "test"] {
        unit_leg_covers_three_oses(&doc, leg);
    }
    let run = unit_legs_run_text(&doc);
    for want in [
        "cargo fmt --check",
        "cargo clippy --workspace --all-targets",
        "-D warnings",
        "cargo test --workspace",
    ] {
        assert!(run.contains(want), "unit legs lack `{want}`");
    }
}

fn unit_leg_covers_three_oses(doc: &Value, leg: &str) {
    let units = job(doc, leg);
    let expr = key(
        key(key(units, "strategy").unwrap(), "matrix").unwrap(),
        "os",
    )
    .and_then(Value::as_str)
    .expect("units matrix os is a fromJSON expression");
    assert!(expr.contains("fromJSON"), "units matrix os: {expr}");
    // the JSON array literals in the expression: linux, macos, windows, then the all-OS default
    let mut lists: Vec<Vec<String>> = Vec::new();
    let mut rest = expr;
    while let Some(start) = rest.find("'[") {
        let tail = &rest[start + 2..];
        let end = tail.find("]'").expect("array literal closes");
        lists.push(
            tail[..end]
                .split(',')
                .map(|v| v.trim().trim_matches('"').to_string())
                .collect(),
        );
        rest = &tail[end + 2..];
    }
    assert_eq!(lists.len(), 4, "four array literals in {expr}");
    // the default input (os=all) falls through to the last literal
    let os = &lists[3];
    assert_eq!(lists[0], vec!["ubuntu-latest".to_string()]);
    assert_eq!(lists[1], vec!["macos-latest".to_string()]);
    assert_eq!(lists[2], vec!["windows-latest".to_string()]);
    assert!(
        expr.contains("inputs.os == 'linux'"),
        "matrix keys on inputs.os: {expr}"
    );
    let os_input = key(
        key(
            key(triggers(doc), "workflow_dispatch").expect("workflow_dispatch"),
            "inputs",
        )
        .expect("workflow_dispatch has inputs"),
        "os",
    )
    .expect("input `os` exists");
    assert_eq!(
        key(os_input, "default").and_then(Value::as_str),
        Some("all")
    );
    for want in ["ubuntu-latest", "macos-latest", "windows-latest"] {
        assert!(
            os.iter().any(|o| o == want),
            "{leg} matrix lacks {want}: {os:?}"
        );
    }
}

#[test]
fn ci_full_jobs_gated_on_e2e_and_units() {
    let doc = doc();
    let build = job(&doc, "build");
    assert!(
        if_text(build).contains("inputs.e2e"),
        "build job must be gated on inputs.e2e"
    );
    assert_eq!(needs(build), unit_legs(), "build needs every unit leg");

    let e2e = job(&doc, "e2e");
    assert!(
        if_text(e2e).contains("inputs.e2e"),
        "e2e job must be gated on inputs.e2e"
    );
    assert_eq!(needs(e2e), vec!["build".to_string()], "e2e needs build");

    for leg in UNIT_LEGS {
        assert!(
            key(job(&doc, leg), "if").is_none(),
            "unit leg `{leg}` must run without an `if`"
        );
    }
}

#[test]
fn ci_has_no_secrets_and_cancels_older_runs() {
    let text = raw();
    for banned in ["secrets.", "GH_TOKEN", "API_KEY"] {
        assert!(!text.contains(banned), "ci.yml mentions {banned}");
    }
    let doc = doc();
    let concurrency = key(&doc, "concurrency").expect("concurrency block");
    assert_eq!(
        key(concurrency, "cancel-in-progress"),
        Some(&Value::Bool(true)),
        "a newer run must cancel the older one"
    );
    let title = key(&doc, "run-name")
        .and_then(Value::as_str)
        .expect("run-name is set");
    assert!(
        title.contains("units") && title.contains("full"),
        "run-name: {title}"
    );
}

#[test]
fn ci_e2e_runs_the_driver_on_built_binaries() {
    let doc = doc();
    let e2e = job(&doc, "e2e");
    assert!(
        run_text(e2e).contains("--manifest-path e2e/Cargo.toml")
            && run_text(e2e).contains("--free"),
        "e2e job must run the Rust e2e runner on the free tests"
    );
}

#[test]
fn ci_builds_and_tests_the_build() {
    let doc = doc();
    let root = repo_root();
    assert!(root.join("scripts").join("build.sh").is_file(), "build.sh");
    let build = run_text(job(&doc, "build"));
    assert!(
        build.contains("scripts/build.sh"),
        "build job lacks the build"
    );
    let text = raw();
    assert!(text.contains("name: fantastic_team-${{ matrix.os }}"));
}

#[test]
fn repro_job_builds_twice_in_different_dirs_and_has_no_signing() {
    let doc = doc();
    let repro = job(&doc, "repro");
    assert!(
        if_text(repro).contains("inputs.e2e"),
        "repro job must be gated on inputs.e2e"
    );
    assert_eq!(needs(repro), unit_legs(), "repro needs every unit leg");
    let text = run_text(repro);
    for want in ["scripts/build.sh", "SHA256SUMS"] {
        assert!(text.contains(want), "repro steps lack `{want}`");
    }
    assert!(
        text.contains("RUNNER_TEMP") && text.contains("CARGO_TARGET_DIR"),
        "repro must build in two directories with two target dirs"
    );
    // Signing stays on the maintainer's laptop: nothing in the job reaches for secrets or a signer.
    let whole = serde_yaml::to_string(repro).expect("repro job serializes");
    for banned in ["secrets.", "gpg", "codesign", "notarytool"] {
        assert!(
            !whole.to_lowercase().contains(banned),
            "repro job mentions {banned}"
        );
    }
    assert!(
        !raw().contains("@stable"),
        "ci.yml must take the toolchain from rust-toolchain.toml, not @stable"
    );
    assert!(
        unit_legs_run_text(&doc).contains("tests/repro_scripts.sh"),
        "units shell tests must run tests/repro_scripts.sh"
    );
    let inputs = key(
        key(triggers(&doc), "workflow_dispatch").expect("workflow_dispatch"),
        "inputs",
    )
    .expect("inputs");
    let strict = key(inputs, "strict").expect("input `strict` exists");
    assert_eq!(key(strict, "type").and_then(Value::as_str), Some("boolean"));
    assert_eq!(key(strict, "default"), Some(&Value::Bool(true)));

    let pin = std::fs::read_to_string(repo_root().join("rust-toolchain.toml"))
        .expect("rust-toolchain.toml exists");
    assert!(pin.contains("channel = \"1."), "toolchain pin: {pin}");
    // Every job that builds or tests guards that rustc is the pin, not whatever the runner has.
    for name in ["lint", "test", "build", "repro", "tauri"] {
        assert!(
            run_text(job(&doc, name)).contains("rustc -V"),
            "job `{name}` lacks the rustc -V guard against the pin"
        );
    }
}

#[test]
fn ci_has_a_tauri_feature_build_job() {
    let doc = doc();
    let tauri = job(&doc, "tauri");
    assert!(
        needs(tauri).is_empty(),
        "tauri runs in parallel with the unit legs"
    );
    let text = run_text(tauri);
    assert!(text.contains("--features tauri"), "tauri job: {text}");
    assert!(text.contains("fantastic-team-app"), "tauri job: {text}");
    assert!(text.contains("rustc -V"), "tauri job lacks the pin guard");
    let os = |name: &str| {
        key(
            key(key(job(&doc, name), "strategy").unwrap(), "matrix").unwrap(),
            "os",
        )
        .and_then(Value::as_str)
        .map(str::to_string)
        .expect("matrix os expression")
    };
    assert_eq!(os("tauri"), os("test"), "same os matrix as the test leg");
    let whole = serde_yaml::to_string(tauri).expect("serializes");
    assert!(!whole.contains("secrets."), "tauri job must use no secrets");
}

#[test]
fn ci_coverage_job_gates_every_crate_on_its_floor() {
    let doc = doc();
    let cov = job(&doc, "coverage");
    let text = run_text(cov);
    assert!(
        text.contains("sh scripts/coverage.sh | sh scripts/coverage-check.sh"),
        "the coverage job pipes the per-crate table into the gate: {text}"
    );
    assert!(text.contains("rustc -V"), "the coverage job guards the pin");
    assert!(
        needs(cov).is_empty() && !if_text(cov).contains("inputs.e2e"),
        "the coverage gate runs with the units, not only on a full run"
    );
    for f in ["scripts/coverage-check.sh", "scripts/coverage-floor.txt"] {
        assert!(repo_root().join(f).is_file(), "{f} exists");
    }
    assert!(
        unit_legs_run_text(&doc).contains("tests/coverage_check.sh"),
        "units shell tests must run tests/coverage_check.sh"
    );
}

#[test]
fn repro_job_runs_verify_on_the_build_and_on_one_changed_byte() {
    let doc = doc();
    let text = run_text(job(&doc, "repro"));
    assert!(
        text.contains("sh scripts/verify.sh \"$BIN\"")
            && text.contains("sh scripts/verify.sh \"$T\""),
        "repro runs verify.sh on the build and on the tampered copy: {text}"
    );
    assert!(
        text.contains("conv=notrunc") && text.contains("\"$rc\" -ne 1"),
        "the tampered copy has one byte changed and verify.sh must exit 1"
    );
}

//! Checks on the hand-run installers workflow (`.github/workflows/installers.yml`, #37): it runs
//! only by hand, builds through `scripts/app.sh` and `scripts/bundle.sh` on each desktop OS, and
//! holds no secret and no signing step.

use std::path::PathBuf;

use serde_yaml::Value;

fn raw() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join(".github")
        .join("workflows")
        .join("installers.yml");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn doc() -> Value {
    serde_yaml::from_str(&raw()).expect("installers.yml parses as YAML")
}

/// YAML 1.1 reads a bare `on:` key as the boolean true; serde_yaml 0.9 reads it as the string
/// "on". Accept both.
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

fn bundle_job(doc: &Value) -> &Value {
    key(key(doc, "jobs").expect("jobs:"), "bundle").expect("job `bundle`")
}

fn run_text(job: &Value) -> String {
    key(job, "steps")
        .and_then(Value::as_sequence)
        .expect("job has steps")
        .iter()
        .filter_map(|s| key(s, "run").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn installers_run_by_hand_only() {
    let doc = doc();
    let on = key(&doc, "on").and_then(Value::as_mapping).expect("on:");
    let keys: Vec<&str> = on.keys().filter_map(Value::as_str).collect();
    assert_eq!(keys, ["workflow_dispatch"]);
    let perms = key(&doc, "permissions").expect("permissions:");
    assert_eq!(
        key(perms, "contents").and_then(Value::as_str),
        Some("read")
    );
    assert_eq!(perms.as_mapping().unwrap().len(), 1, "{perms:?}");
}

/// With `os` all (the default), the matrix builds on macOS, Windows and Linux; each single
/// choice builds that OS alone.
#[test]
fn the_matrix_covers_three_desktop_oses() {
    let text = raw();
    let include = text
        .lines()
        .find(|l| l.trim_start().starts_with("include: ${{ fromJSON("))
        .expect("an include matrix from the `os` input");
    let all = include
        .rsplit("|| '")
        .next()
        .and_then(|s| s.split("') }}").next())
        .expect("the all-OS list");
    let rows: Vec<serde_json::Value> = serde_json::from_str(all).expect("the list is JSON");
    let pairs: Vec<(String, String)> = rows
        .iter()
        .map(|r| {
            (
                r["kind"].as_str().unwrap().to_string(),
                r["target"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        pairs,
        [
            ("macos".into(), "aarch64-apple-darwin".into()),
            ("windows".into(), "x86_64-pc-windows-msvc".into()),
            ("linux".into(), "x86_64-unknown-linux-gnu".into()),
        ]
    );
    for kind in ["macos", "windows", "linux"] {
        assert!(
            include.contains(&format!("inputs.os == '{kind}'")),
            "no single choice for {kind}"
        );
    }
    let doc = doc();
    let input = key(
        key(key(&doc, "on").unwrap(), "workflow_dispatch").unwrap(),
        "inputs",
    )
    .and_then(|i| key(i, "os"))
    .expect("input `os`");
    assert_eq!(key(input, "default").and_then(Value::as_str), Some("all"));
}

#[test]
fn installers_build_through_the_scripts_unsigned() {
    let doc = doc();
    let run = run_text(bundle_job(&doc));
    assert!(run.contains("cargo install tauri-cli --version 2.12.1 --locked"));
    assert!(run.contains("sh scripts/app.sh --target \"$TARGET\""));
    assert!(run.contains("sh scripts/bundle.sh --target \"$TARGET\""));
    let text = raw();
    assert!(!text.contains("secrets."), "a secret is used");
    for word in [
        "codesign",
        "signtool",
        "notarytool",
        "APPLE_",
        "TAURI_SIGNING",
    ] {
        assert!(!text.contains(word), "{word} in installers.yml");
    }
    assert!(!text.contains("gh release"), "the workflow publishes nothing");
}

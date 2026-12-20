//! Repo-level guards for four closed issues that docs/coverage.md listed as `missing`
//! (#147): the shift-to-team rename (#56), the deleted how-it-works video (#152), the
//! CI cleanup steps that are off by default (#164) and the Rust 1.100 move (#332).
//! Each test reads files tracked in git, the same set `git grep` reads.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde_yaml::Value;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// This file names the old words and paths it looks for, so the scans skip it.
const SELF: &str = "crates/team/tests/closed_issues.rs";

/// docs/coverage.md copies every closed issue's title, old names included.
const COVERAGE_DOC: &str = "docs/coverage.md";

/// The paths tracked in git, relative to the repo root.
fn tracked() -> Vec<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root())
        .args(["ls-files", "-z"])
        .output()
        .expect("run git ls-files (the tests read a git checkout)");
    assert!(
        out.status.success(),
        "git ls-files failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .expect("tracked paths are UTF-8")
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

/// Every tracked file that reads as UTF-8 text, with its path, minus `skip`.
fn tracked_text(skip: &[&str]) -> Vec<(String, String)> {
    tracked()
        .into_iter()
        .filter(|p| !skip.contains(&p.as_str()))
        .filter_map(|p| {
            let text = fs::read_to_string(root().join(&p)).ok()?;
            Some((p, text))
        })
        .collect()
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The byte offsets where `word` stands in `line` as a whole word, ignoring case
/// (what `git grep -i -w` matches).
fn word_hits(line: &str, word: &str) -> Vec<usize> {
    let lower = line.to_ascii_lowercase();
    let word = word.to_ascii_lowercase();
    let mut hits = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find(&word) {
        let start = from + at;
        let end = start + word.len();
        let before = lower[..start].chars().next_back();
        let after = lower[end..].chars().next();
        if !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char) {
            hits.push(start);
        }
        from = start + 1;
    }
    hits
}

/// A lowercase `shift` at `at` in a shell script is the builtin when it ends the
/// command: end of line, `;`, or a space then a count or `;`.
fn is_shell_builtin_shift(path: &str, line: &str, at: usize) -> bool {
    if !path.ends_with(".sh") || &line[at..at + 5] != "shift" {
        return false;
    }
    let rest = &line[at + 5..];
    rest.is_empty()
        || rest.starts_with(';')
        || rest
            .strip_prefix(' ')
            .and_then(|r| r.chars().next())
            .is_some_and(|c| c.is_ascii_digit() || c == ';')
}

/// History notes that keep the old name on purpose: (file, text on the line).
const HISTORY_NOTES: [(&str, &str); 1] = [(
    "docs/install.md",
    "There is no separate `fantastic_shift` binary",
)];

#[test]
fn the_old_shift_name_is_gone_from_the_tracked_files() {
    let mut found = Vec::new();
    for (path, text) in tracked_text(&[SELF, COVERAGE_DOC]) {
        for (n, line) in text.lines().enumerate() {
            if HISTORY_NOTES
                .iter()
                .any(|(file, note)| *file == path && line.contains(note))
            {
                continue;
            }
            let lower = line.to_ascii_lowercase();
            let words = ["shift", "shifts", "shifter", "shifters"]
                .iter()
                .flat_map(|w| word_hits(line, w))
                .any(|at| !is_shell_builtin_shift(&path, line, at));
            let names = lower.contains("fantastic_shift")
                || lower.contains("fantastic-shift")
                // the old `SHIFT_*` environment variables
                || line
                    .match_indices("SHIFT_")
                    .any(|(at, _)| !line[..at].chars().next_back().is_some_and(is_word_char));
            if words || names {
                found.push(format!("{path}:{}: {}", n + 1, line.trim()));
            }
        }
    }
    assert!(
        found.is_empty(),
        "the old shift name is back (#56); rename it to team, or add a history note:\n{}",
        found.join("\n")
    );
}

#[test]
fn no_tracked_path_carries_the_shift_name() {
    let bad: Vec<String> = tracked()
        .into_iter()
        .filter(|p| p.to_ascii_lowercase().contains("shift"))
        .collect();
    assert!(
        bad.is_empty(),
        "paths with the old shift name (#56): {bad:?}"
    );
}

#[test]
fn the_how_it_works_video_and_its_tooling_are_gone() {
    let bad: Vec<String> = tracked()
        .into_iter()
        .filter(|p| {
            p.starts_with("media/")
                || p.contains("how_it_works")
                || p.ends_with("render-preview.sh")
                || p == "tests/readme_media.sh"
        })
        .collect();
    assert!(
        bad.is_empty(),
        "#152 deleted the how-it-works video, its poster, GIF and tooling: {bad:?}"
    );
}

#[test]
fn the_readme_shows_no_video_or_gif_and_nothing_links_media() {
    let readme = fs::read_to_string(root().join("README.md")).expect("README.md exists");
    let lower = readme.to_ascii_lowercase();
    for gone in ["how a team works", "how_it_works", ".mp4", ".gif", "<video"] {
        assert!(
            !lower.contains(gone),
            "README.md holds `{gone}`; #152 took the video and GIF out"
        );
    }
    let ci = fs::read_to_string(root().join(".github/workflows/ci.yml")).expect("ci.yml exists");
    assert!(
        !ci.contains("readme_media"),
        "ci.yml still runs the deleted tests/readme_media.sh (#152)"
    );
    let mut links = Vec::new();
    for (path, text) in tracked_text(&[SELF, COVERAGE_DOC]) {
        for (n, line) in text.lines().enumerate() {
            let linked = line
                .match_indices("media/")
                .any(|(at, _)| !line[..at].chars().next_back().is_some_and(is_word_char));
            if linked {
                links.push(format!("{path}:{}: {}", n + 1, line.trim()));
            }
        }
    }
    assert!(
        links.is_empty(),
        "files still link the deleted media/ folder (#152):\n{}",
        links.join("\n")
    );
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

/// Every step of every job in a workflow file.
fn steps(doc: &Value) -> Vec<&Value> {
    key(doc, "jobs")
        .and_then(Value::as_mapping)
        .map(|jobs| {
            jobs.values()
                .filter_map(|job| key(job, "steps").and_then(Value::as_sequence))
                .flatten()
                .collect()
        })
        .unwrap_or_default()
}

/// True when a step's `if` runs it only with the `cleanup` input on.
fn gated_on_cleanup(step: &Value) -> bool {
    let cond = key(step, "if").and_then(Value::as_str).unwrap_or_default();
    cond.split("&&")
        .map(str::trim)
        .any(|c| c == "inputs.cleanup" || c == "inputs.cleanup == true")
}

#[test]
fn ci_cleanup_input_is_a_boolean_off_by_default() {
    let text = fs::read_to_string(root().join(".github/workflows/ci.yml")).expect("ci.yml");
    let doc: Value = serde_yaml::from_str(&text).expect("ci.yml parses");
    let cleanup = key(
        key(
            key(key(&doc, "on").expect("on"), "workflow_dispatch").expect("workflow_dispatch"),
            "inputs",
        )
        .expect("workflow_dispatch has inputs"),
        "cleanup",
    )
    .expect("input `cleanup` exists (#164)");
    assert_eq!(
        key(cleanup, "type").and_then(Value::as_str),
        Some("boolean")
    );
    assert_eq!(
        key(cleanup, "default"),
        Some(&Value::Bool(false)),
        "cleanup is off by default (#164)"
    );
    let saves = steps(&doc)
        .into_iter()
        .filter(|s| {
            key(s, "uses")
                .and_then(Value::as_str)
                .is_some_and(|u| u.starts_with("actions/cache/save@"))
        })
        .count();
    assert!(
        saves > 0,
        "ci.yml has no cache save step for `-f cleanup=true`"
    );
}

#[test]
fn every_workflow_saves_caches_only_when_cleanup_is_on() {
    let mut seen = 0;
    for path in tracked()
        .into_iter()
        .filter(|p| p.starts_with(".github/workflows/"))
        .filter(|p| p.ends_with(".yml") || p.ends_with(".yaml"))
    {
        seen += 1;
        let text = fs::read_to_string(root().join(&path)).expect("read the workflow");
        let doc: Value = serde_yaml::from_str(&text).expect("the workflow parses");
        for step in steps(&doc) {
            let Some(uses) = key(step, "uses").and_then(Value::as_str) else {
                continue;
            };
            // actions/cache@ saves in its post step on every run.
            assert!(
                !uses.starts_with("actions/cache@"),
                "{path}: `{uses}` saves the cache on every run; use actions/cache/restore and a \
                 save gated on inputs.cleanup (#164)"
            );
            if uses.starts_with("actions/cache/save@") {
                assert!(
                    gated_on_cleanup(step),
                    "{path}: `{uses}` runs without `if: inputs.cleanup` (#164)"
                );
            }
        }
    }
    assert!(seen > 0, "no workflow files found");
}

/// The value of `name = "..."` under `[section]` in a TOML file, read line by line.
fn toml_value(path: &str, section: &str, name: &str) -> Option<String> {
    let text = fs::read_to_string(root().join(path)).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let mut current = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            current = line.trim_matches(|c| c == '[' || c == ']').to_string();
            continue;
        }
        if current != section {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        if k.trim() == name {
            return Some(v.trim().trim_matches('"').to_string());
        }
    }
    None
}

#[test]
fn the_toolchain_pin_is_an_exact_rust_1_100_or_later() {
    let channel = toml_value("rust-toolchain.toml", "toolchain", "channel")
        .expect("rust-toolchain.toml has [toolchain] channel");
    let parts: Vec<u32> = channel
        .split('.')
        .map(|p| {
            p.parse()
                .unwrap_or_else(|_| panic!("channel `{channel}` is not x.y.z"))
        })
        .collect();
    assert_eq!(
        parts.len(),
        3,
        "channel `{channel}` pins an exact x.y.z release"
    );
    assert!(
        (parts[0], parts[1]) >= (1, 100),
        "channel `{channel}` is older than Rust 1.100.0 (#332)"
    );
}

#[test]
fn cargo_skips_dependency_versions_younger_than_14_days() {
    assert_eq!(
        toml_value(".cargo/config.toml", "registry", "global-min-publish-age").as_deref(),
        Some("14 days"),
        ".cargo/config.toml must set [registry] global-min-publish-age = \"14 days\" (#332)"
    );
}

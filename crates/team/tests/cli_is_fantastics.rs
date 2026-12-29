//! #219: the team binary takes fantastic's command line unchanged. It adds its bundles
//! and its text for `readme`, and nothing else.

use std::process::{Command, Output, Stdio};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_fantastic_team")
}

/// Run the binary in a fresh directory with `args`, stdin closed, and return its output.
fn run(args: &[&str]) -> Output {
    let dir = tempfile::tempdir().unwrap();
    Command::new(bin())
        .args(args)
        .current_dir(dir.path())
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn fantastic_s_one_shot_words_run_here() {
    let o = run(&[]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    assert!(text(&o.stdout).contains("fantastic"), "{}", text(&o.stdout));
    // `send` with no kernel in the directory fails loud and starts nothing
    let o = run(&[
        "send",
        r#"{"target":"kernel_state","payload":{"type":"reflect"}}"#,
    ]);
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o.stderr).contains("no kernel runs on this state folder"));
    // `run` is fantastic's too: it wants the command to run
    let o = run(&["run"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(
        text(&o.stderr).contains("needs the command"),
        "{}",
        text(&o.stderr)
    );
}

/// A word or a flag no program takes is refused as fantastic refuses it (exit 2, the word named),
/// beside words that would start the team too, and nothing is seeded (#16).
#[test]
fn an_unknown_word_is_refused_before_anything_is_written() {
    for args in [
        &["no-such-word"][..],
        &["--headless", "--no-such-flag", "text"],
        &["webui", "--no-such-flag", "text"],
    ] {
        let dir = tempfile::tempdir().unwrap();
        let o = Command::new(bin())
            .args(args)
            .current_dir(dir.path())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let said = text(&o.stderr);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {said}");
        let word = args.iter().find(|a| a.contains("no-such")).unwrap();
        assert!(
            said.contains(&format!("unknown `{word}`")),
            "{args:?}: {said}"
        );
        let left = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(left, 0, "{args:?} wrote something");
    }
}

/// The folder cannot take the team's own folders (`work` is a file there): said with the path,
/// before a kernel starts or a state folder is written.
#[test]
fn a_folder_the_team_cannot_be_seeded_in_is_refused_before_the_boot() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("work"), "a file").unwrap();
    let o = Command::new(bin())
        .arg("--headless")
        .current_dir(dir.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let said = text(&o.stderr);
    assert_eq!(o.status.code(), Some(1), "{said}");
    assert!(said.contains("fantastic_team: init failed: "), "{said}");
    assert!(said.contains("work"), "{said}");
    assert!(!dir.path().join(".fantastic").exists());
}

/// Only a word that starts a kernel seeds the folder: the readme and a one-shot word leave the
/// folder they are typed in as it was.
#[test]
fn a_word_that_starts_no_kernel_writes_nothing() {
    for args in [
        &[
            "send",
            r#"{"target":"kernel_state","payload":{"type":"reflect"}}"#,
        ][..],
        &[],
    ] {
        let dir = tempfile::tempdir().unwrap();
        let o = Command::new(bin())
            .args(args)
            .current_dir(dir.path())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let left: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert!(left.is_empty(), "{args:?}: {left:?}: {}", text(&o.stderr));
    }
}

/// The launcher passes the team's text to `main_with` as a `readme` section; fantastic
/// owns how sections print.
#[test]
fn the_team_s_text_is_a_section_of_fantastic_s_readme() {
    let o = run(&[]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let first = fantastic_team::AI_README
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap();
    assert!(text(&o.stdout).contains(first), "{}", text(&o.stdout));
}

/// The first word of every command the text gives: each `fantastic_team WORD …`, and the words
/// its line on fantastic's command line lists.
fn words_given(text: &str) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    let mut take = |s: &str| {
        let w = s.split_whitespace().next().unwrap_or("");
        if !w.is_empty() && w.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
            out.insert(w.to_string());
        }
    };
    for line in text.lines() {
        for after in line.split("fantastic_team ").skip(1) {
            take(after);
        }
        if let Some((listed, _)) = line.split_once("are fantastic's words") {
            listed.split('`').skip(1).step_by(2).for_each(&mut take);
        }
    }
    out
}

/// A word the guides give is one the binary takes: it never answers "unknown" to it.
#[test]
fn every_word_the_guides_give_is_taken() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut refused = Vec::new();
    for doc in ["README.md", "docs/install.md", "docs/ai-readme.md"] {
        let words = words_given(&std::fs::read_to_string(root.join(doc)).unwrap());
        assert!(words.contains("--headless"), "{doc}: {words:?}");
        for w in words {
            // the word before one no program takes: the first unknown one is named, nothing starts
            // (`run` takes every word after it: alone it asks for its command)
            let args = [w.as_str(), "no-such-word"];
            let o = run(if w == "run" { &args[..1] } else { &args[..] });
            if text(&o.stderr).contains(&format!("unknown `{w}`")) {
                refused.push(format!("{doc}: {w}"));
            }
        }
    }
    assert!(refused.is_empty(), "the binary refuses {refused:?}");
}

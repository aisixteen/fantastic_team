//! The README is a guide a third party follows. These tests keep it honest:
//! its sections are in order, the scripts it names exist, the record fields in
//! its examples are read by the code, and its examples hold no secret values.

mod common;

use std::fs;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn readme() -> String {
    fs::read_to_string(root().join("README.md")).expect("README.md must exist")
}

#[test]
fn readme_has_the_guide_sections_in_order() {
    let text = readme();
    let lines: Vec<&str> = text.lines().map(|l| l.trim()).collect();
    let wanted = [
        "## Install",
        "## Configure",
        "## Lanes",
        "## Run",
        "## Observe",
        "## Security model",
    ];
    let mut at = 0usize;
    for h in wanted {
        let pos = lines
            .iter()
            .position(|l| *l == h)
            .unwrap_or_else(|| panic!("README is missing the header `{h}`"));
        assert!(pos >= at, "README header `{h}` is out of order");
        at = pos;
    }
}

#[test]
fn every_script_the_readme_names_exists() {
    let text = readme();
    let mut found = 0;
    let mut rest = text.as_str();
    while let Some(i) = rest.find("scripts/") {
        rest = &rest[i + "scripts/".len()..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == '.')
            .collect();
        if name.ends_with(".sh") {
            found += 1;
            let path = root().join("scripts").join(&name);
            assert!(
                path.exists(),
                "README names scripts/{name}, which does not exist"
            );
        }
    }
    assert!(found > 0, "README should name at least one script");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_bundles_registry_reads_each_stock_card() {
    // the bundles registry: made in a team whose kernel holds the stock bundles (embedded),
    // its view reads the own card of each of them through base's reflect (`bundle_names`)
    let dir = tempfile::TempDir::new().unwrap();
    let mut record = serde_json::Map::new();
    record.insert("type".into(), "create_agent".into());
    record.insert("id".into(), "bundles".into());
    record.insert("parent_id".into(), "kernel".into());
    record.insert("handler_module".into(), "agentic_resources.tools".into());
    {
        use fantastic_kernel::Item;
        let kernel = common::boot::boot_at(dir.path(), common::boot::Seed::Stock, &[], None).await;
        let made = fantastic_kernel::test_support::send_settled(
            &kernel,
            vec![Item::new("kernel", serde_json::Value::Object(record))],
        )
        .await;
        assert!(made[0].result.get("error").is_none(), "{}", made[0].result);
        for card in ["worker", "lead", "project_lead", "issue_keeper"] {
            let got = fantastic_kernel::test_support::send_settled(
                &kernel,
                vec![Item::new(
                    "bundles",
                    serde_json::json!({"type": "reflect", "bundles": "all", "bundle_names": [card]}),
                )],
            )
            .await;
            let listed = &got[0].result["bundles"][0];
            assert_eq!(
                listed["name"], card,
                "{card} is not listed: {}",
                got[0].result
            );
            assert!(
                listed["record"]["post_system_prompt"].is_string(),
                "{card} has no card: {}",
                got[0].result
            );
        }
        kernel.stop().await;
    }
}

/// The README's sample card is the worker's own: its base and its fields, its text cut short.
#[test]
fn the_readmes_sample_card_is_shaped_as_the_worker_card() {
    let text = readme();
    let sample = text
        .split("```yaml\n")
        .find(|b| b.starts_with("# .fantastic/bundles/worker/bundle.yaml"))
        .and_then(|b| b.split("```").next())
        .expect("README shows a sample card");
    let sample: serde_json::Value = serde_yaml::from_str(sample).expect("the sample parses");
    let worker: serde_json::Value =
        serde_yaml::from_str(fantastic_team::bundles::WORKER).expect("the worker card parses");
    assert_eq!(sample["base"], worker["base"]);
    assert_eq!(sample["sentence"], worker["sentence"]);
    let fields = |v: &serde_json::Value| -> Vec<String> {
        v["record"].as_object().unwrap().keys().cloned().collect()
    };
    assert_eq!(fields(&sample), fields(&worker));
}

#[test]
fn readme_examples_hold_no_secret_values() {
    let text = readme();
    for bad in ["ghp_", "-----BEGIN", "sk-"] {
        assert!(!text.contains(bad), "README must not contain `{bad}`");
    }
}

/// Every `.rs` file under `dir` outside a `tests` folder, concatenated.
fn rust_sources(dir: &std::path::Path) -> String {
    let mut out = String::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in fs::read_dir(&d).expect("source dir must be readable") {
            let p = entry.unwrap().path();
            if p.is_dir() {
                // the tests name the phrases they check; only the code counts
                if p.file_name().is_none_or(|n| n != "tests") {
                    stack.push(p);
                }
            } else if p.extension().is_some_and(|e| e == "rs") {
                out.push_str(&fs::read_to_string(&p).unwrap());
                out.push('\n');
            }
        }
    }
    out
}

#[test]
fn readme_names_every_cli_subcommand_and_flag() {
    let text = readme();
    // the command line is fantastic's, which the README says it is
    assert!(
        text.contains("The command line is fantastic's, unchanged"),
        "README must say the CLI is fantastic's"
    );
    for word in ["--headless", "canvas", "run ", "mcp", "send"] {
        assert!(text.contains(word), "README must name fantastic's `{word}`");
    }
}

#[test]
fn readme_documents_the_e2e_tiers_and_manual_ci() {
    let text = readme();
    for want in [
        "e2e/Cargo.toml",
        "--free --no-model",
        "BACKEND=anthropic",
        "manual",
    ] {
        assert!(text.contains(want), "README must name `{want}`");
    }
}

#[test]
fn readme_record_fields_are_the_ones_the_code_reads() {
    let text = readme();
    // each field the README sends a former config key to is read by the code
    let sources = rust_sources(&root().join("crates/team/src"));
    assert!(
        text.contains("`task_registry_id`"),
        "README must document the `task_registry_id` field"
    );
    assert!(
        sources.contains("\"task_registry_id\""),
        "`task_registry_id` is not read by the code"
    );
    assert!(
        text.contains("crates/team/src/new_team.rs") && text.contains("templates/"),
        "README must point to new_team.rs and templates/"
    );
    assert!(root().join("crates/team/src/new_team.rs").is_file());
}

#[test]
fn readme_does_not_name_unimplemented_features() {
    let text = readme();
    let code = format!(
        "{}{}",
        rust_sources(&root().join("crates")),
        rust_sources(&root().join("app"))
    );
    for phrase in ["app-merge", "fewest tasks"] {
        if text.contains(phrase) {
            assert!(
                code.contains(phrase),
                "README claims `{phrase}`, which no code under crates/ or app/ implements"
            );
        }
    }
}

#[test]
fn readme_mentions_the_app() {
    let text = readme();
    assert!(
        text.contains("app/README.md"),
        "README must link app/README.md"
    );
    assert!(root().join("app/README.md").exists());
    assert!(root().join("app/tauri.conf.json").exists());
}

#[test]
fn install_guide_names_the_gh_token_env_ref() {
    let install = fs::read_to_string(root().join("docs/install.md")).unwrap();
    assert!(
        install.contains("GH_TOKEN"),
        "docs/install.md must name GH_TOKEN"
    );
    assert!(
        install.contains("local only"),
        "docs/install.md must say what no credential means"
    );
}

/// The lead the team ships holds the connector's `merge`, which reads no review: each guide that
/// speaks of merging says so, and names what does hold a merge back.
#[test]
fn the_guides_say_the_main_lead_can_merge() {
    let blueprint = fs::read_to_string(root().join("crates/team/blueprint.yaml")).unwrap();
    assert!(blueprint
        .lines()
        .any(|l| l.trim_start().starts_with("github: {call: [") && l.contains("merge]")));
    for doc in [
        "README.md",
        "SECURITY.md",
        "CONTRIBUTING.md",
        "docs/install.md",
        "docs/ai-readme.md",
        "docs/security-review.md",
    ] {
        let text = fs::read_to_string(root().join(doc)).unwrap();
        // a paragraph, however its lines are wrapped
        assert!(
            text.split("\n\n").flat_map(|p| p.split("\n- ")).any(|p| {
                let p = p.split_whitespace().collect::<Vec<_>>().join(" ");
                p.contains("main lead") && p.contains("`merge`") && p.contains("branch protection")
            }),
            "{doc} does not say that the main lead can merge and that branch protection is what requires an approval"
        );
    }
}

/// The shell test scripts CI's units job runs: the `sh tests/*.sh` lines of ci.yml.
fn ci_shell_tests() -> Vec<String> {
    let ci = fs::read_to_string(root().join(".github/workflows/ci.yml")).expect("ci.yml");
    ci.lines()
        .map(|l| l.trim())
        .filter(|l| l.starts_with("sh tests/") && l.ends_with(".sh"))
        .map(|l| l["sh ".len()..].to_string())
        .collect()
}

#[test]
fn readme_lists_every_shell_test_ci_runs() {
    let text = readme();
    let tests = ci_shell_tests();
    assert!(
        tests.len() >= 2,
        "ci.yml should run at least 2 shell tests, found {}: {tests:?}",
        tests.len()
    );
    for path in &tests {
        assert!(
            text.contains(path.as_str()),
            "README does not list `{path}`, which ci.yml runs"
        );
    }
}

#[test]
fn install_doc_says_the_cli_is_fantastics() {
    let install = fs::read_to_string(root().join("docs/install.md")).unwrap();
    assert!(
        install.contains("The command line is fantastic's, unchanged"),
        "docs/install.md must say the CLI is fantastic's"
    );
}

#[test]
fn readme_says_how_to_read_usage_per_model_and_agent() {
    let text = readme();
    for word in [
        "\"type\": \"usage\"",
        "`by_model`",
        "`by_agent`",
        "`unpriced: true`",
    ] {
        assert!(text.contains(word), "README's Observe lacks {word}");
    }
}

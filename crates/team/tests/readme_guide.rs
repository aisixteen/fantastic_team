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

/// The README's yaml blocks that are record fields (not a whole blueprint), by their first key.
fn record_block(text: &str, first_key: &str) -> serde_json::Value {
    let block = readme_yaml_blocks(text)
        .into_iter()
        .find(|b| b.lines().next().is_some_and(|l| l.starts_with(first_key)))
        .unwrap_or_else(|| panic!("README must show a yaml block starting with `{first_key}`"));
    serde_yaml::from_str(&block).unwrap_or_else(|e| panic!("`{first_key}` block is YAML: {e}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn every_record_field_the_readme_names_is_read_by_the_code() {
    let text = readme();
    // the dispatcher's `groups`, `repos` and `github`
    let code = rust_sources(&root().join("crates/team/src"));
    let groups = record_block(&text, "groups:");
    for key in groups.as_object().unwrap().keys() {
        assert!(
            code.contains(&format!("\"{key}\"")),
            "README example uses the record field `{key}`, which the code does not read"
        );
    }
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
                    serde_json::json!({"type": "web_call", "payload": {"type": "reflect", "bundles": "all", "bundle_names": [card]}}),
                )],
            )
            .await;
            let listed = &got[0].result["bundles"][0];
            assert_eq!(listed["name"], card, "{card} is not listed: {}", got[0].result);
            assert!(listed["record"]["post_system_prompt"].is_string(), "{card} has no card: {}", got[0].result);
        }
        kernel.stop().await;
    }
}

#[test]
fn readme_examples_hold_no_secret_values() {
    let text = readme();
    for bad in ["ghp_", "-----BEGIN", "sk-"] {
        assert!(!text.contains(bad), "README must not contain `{bad}`");
    }
}

/// The fenced ```yaml blocks of the README, without their fences.
fn readme_yaml_blocks(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        match current.as_mut() {
            None => {
                if line.trim_end() == "```yaml" {
                    current = Some(String::new());
                }
            }
            Some(body) => {
                if line.trim_end() == "```" {
                    blocks.push(current.take().unwrap());
                } else {
                    body.push_str(line);
                    body.push('\n');
                }
            }
        }
    }
    blocks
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
    for word in [
        "--headless",
        "ai ",
        "run ",
        "system",
        "mcp",
        "send",
        "import",
        "readme",
    ] {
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
    for (field, needle) in [
        ("tiers", "\"tiers\""),
        ("group_settings", "\"group_settings\""),
        ("groups", "\"groups\""),
    ] {
        assert!(
            text.contains(&format!("`{field}`")),
            "README must document the `{field}` field"
        );
        assert!(
            sources.contains(needle),
            "`{field}` is not read by the code (`{needle}`)"
        );
    }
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

/// The docs name no part of the old team page (team #377): the worker view agent, the page's
/// `team_ws` leg and its shim, the declared-views list and the dispatcher's `open` are gone from
/// the code, so a guide that names them sends a reader to something that is not there.
#[test]
fn the_docs_name_no_part_of_the_old_team_page() {
    for doc in ["README.md", "app/README.md", "docs/ai-readme.md"] {
        let text = fs::read_to_string(root().join(doc)).unwrap();
        for gone in [
            "team_worker_view",
            "team_ws",
            "page_shim",
            "declared_views",
            "dispatcher's `open`",
            "opening a node (`open`)",
            "`open` grants",
            "the page controls",
            "loading the dispatcher instead of the",
        ] {
            assert!(!text.contains(gone), "{doc} still names `{gone}`, which the code no longer has");
        }
    }
}

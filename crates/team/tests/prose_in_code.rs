//! What a verb tells a model is in its crate's `res/schema.txt` alone: a text beside the
//! declaration is dropped from the schema, so it is a second copy that can only drift
//! (aisixteen/fantastic#760; base's own search for prose in code).

use std::path::Path;

#[test]
fn no_verb_declaration_holds_a_text_of_its_own() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = Vec::new();
    for dir in [
        "agentic_resources/src",
        "git_connector/src",
        "github_connector/src",
        "task_registry/src",
        "team/src/cadencer",
    ] {
        assert!(crates.join(dir).join("verbs.rs").is_file(), "{dir}");
        found.extend(
            fantastic_kernel::refusal::check::prose_literals(&crates.join(dir), &[])
                .into_iter()
                .filter(|f| f.starts_with("verbs.rs: "))
                .map(|f| format!("{dir}/{f}")),
        );
    }
    assert!(found.is_empty(), "{found:#?}");
}

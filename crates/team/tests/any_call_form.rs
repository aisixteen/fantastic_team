//! THE TEAM'S AGENTS AND TEXTS IN ANY CALL FORM (fantastic#1313): a form may hold every value
//! as text, so each agent reads its declared arguments from text, and no text a model reads
//! shows a piece of a call, which only the JSON form would write so.

use fantastic_kernel::test_support::arguments::{of_each, unread, unrefused};
use fantastic_kernel::BundleRegistry;

fn agents() -> BundleRegistry {
    let mut reg = BundleRegistry::new();
    fantastic_team::register_team(&mut reg);
    reg
}

#[test]
fn every_declared_argument_reads_from_text() {
    let wrong = of_each(&agents(), unread);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_declared_argument_refuses_by_its_path() {
    let wrong = of_each(&agents(), unrefused);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A text shows a whole call, which the chat's form writes, or says it in words.
#[test]
fn no_directive_holds_a_piece_of_a_call() {
    use fantastic_ai::dialect::{by_id, split, Seg, DEFAULT_ID};
    let piece = regex::Regex::new(
        r#""[a-z_]+"\s*:|\{[a-z_]+(, [a-z_]+)+\}|\{[a-z_]+: |</?[a-z_]+>[^<]*</"#,
    )
    .expect("a piece");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("bundles");
    let (mut found, mut calls) = (Vec::new(), 0);
    for e in std::fs::read_dir(&dir).expect("the bundles").flatten() {
        let file = e.path().join("bundle.yaml");
        let text = std::fs::read_to_string(&file).expect("a bundle");
        for seg in split(by_id(DEFAULT_ID).grammar, &text) {
            match seg {
                Seg::Calls(c, _) => calls += c.len(),
                Seg::Text(t) => found.extend(
                    t.lines()
                        .filter(|l| !l.starts_with('#') && piece.is_match(l))
                        .map(|l| format!("{}: {l}", file.display())),
                ),
            }
        }
    }
    assert!(calls > 5, "the whole calls are read: {calls}");
    assert!(found.is_empty(), "{}", found.join("\n"));
}

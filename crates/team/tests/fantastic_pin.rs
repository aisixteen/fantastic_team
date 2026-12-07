//! Guards the one-fantastic-version rule: Cargo.lock and the e2e lock pin one fantastic commit.

use std::collections::BTreeSet;
use std::path::PathBuf;

/// A fantastic git source of any branch (main; a base branch while a base PR is unmerged).
const SOURCE_PREFIX: &str = "source = \"git+https://github.com/aisixteen/fantastic?branch=";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every distinct commit sha named by a fantastic git source in Cargo.lock.
fn locked_fantastic_shas() -> BTreeSet<String> {
    shas_in("Cargo.lock")
}

/// Every distinct commit sha named by a fantastic git source in the lock file `rel`.
fn shas_in(rel: &str) -> BTreeSet<String> {
    let lock = std::fs::read_to_string(repo_root().join(rel)).expect("read the lock");
    lock.lines()
        .filter_map(|line| line.strip_prefix(SOURCE_PREFIX))
        .filter_map(|rest| rest.strip_suffix('"'))
        .filter_map(|rest| rest.split_once('#'))
        .map(|(_, sha)| sha.to_string())
        .collect()
}

#[test]
fn lock_pins_one_fantastic_commit() {
    let shas = locked_fantastic_shas();
    assert_eq!(
        shas.len(),
        1,
        "Cargo.lock must pin exactly one fantastic commit, found {shas:?}; \
         run scripts/update-fantastic.sh to move every fantastic crate together"
    );
}

#[test]
fn the_e2e_lock_pins_the_same_fantastic_commit() {
    // the e2e crate is its own workspace (it runs on fantastic's harness, `fantastic-e2e`): its
    // lock moves with the team's (scripts/update-fantastic.sh), one fantastic commit for both
    assert_eq!(
        shas_in("e2e/Cargo.lock"),
        locked_fantastic_shas(),
        "e2e/Cargo.lock must pin the fantastic commit Cargo.lock pins"
    );
}

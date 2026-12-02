//! THE PROBE REGISTRY: every `e2e/tests/<group>/<id>/probe.rs` becomes one module of the
//! runner binary, by base's own generator (`fantastic_e2e::probe_registry::write`).

// the build script reads cargo's own variables
#![allow(clippy::disallowed_methods)]

use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let repo = manifest
        .parent()
        .expect("e2e/ sits in the repo")
        .to_path_buf();
    fantastic_e2e::probe_registry::write(&repo, &fantastic_team_roots());
}

/// The team's one test root (repo-relative), as `src/lib.rs` names it.
fn fantastic_team_roots() -> [&'static str; 1] {
    ["e2e/tests"]
}

//! fantastic_team as a library: this repo's bundles ([`register_team`]) for
//! fantastic's terminal-shell library (`fantastic_tui::main_with`). The command
//! line is fantastic's.
#![deny(missing_docs)]

/// The `Handler` boilerplate of a test stand-in whose verbs `stand_in_verbs!` declared:
/// its `Call`, man text, verbs and an open record. Its `name` is the stand-in's own.
#[cfg(test)]
macro_rules! stand_in_body {
    ($verbs:ident) => {
        type Call = $verbs::Call;
        fn man(&self) -> &'static str {
            "A test stand-in."
        }
        fn verbs(&self) -> &'static [fantastic_kernel::Verb] {
            $verbs::VERBS
        }
        fn record(&self) -> &'static fantastic_kernel::RecordDecl {
            fantastic_kernel::fixture_record!()
        }
    };
}

pub mod cadence_feed;
pub mod cadencer;
pub mod hydrate;
pub mod new_team;
pub mod peers;
pub mod plan;
pub mod team_notice;
pub mod tree;
pub mod webui;

use fantastic_kernel::BundleRegistry;

pub mod worker_exec;

/// This repo's bundles, added to the registry of fantastic's shell AFTER its
/// stock set (an `fantastic_tui::Extra`): the git and github connectors. The
/// worker exec restriction ([`worker_exec`]) is a record, not a bundle; the bundles
/// ([`bundles`]) are META bundles (yaml over an AI backend, no code) that the bundles
/// registry (`agentic_resources.tools`, crates/agentic_resources) creates from; the task
/// registry (`task_registry.tools`, crates/task_registry) is the team's one tasks agent
/// (`tasks`: the tasks, their holders and the `pull` from the tracker its record names),
/// inert in a team whose registry record has no `task_store_id`.
pub fn register_team(reg: &mut BundleRegistry) {
    // the stock bundles, meta bundles over `ai_chat.tools`, which fantastic's stock set registers before this extra (a team's folder may override them)
    if let Err(e) = bundles::register(reg) {
        eprintln!("team: a stock bundle did not register: {e}");
    }
    reg.register(
        team_git_connector::HANDLER_MODULE,
        team_git_connector::GitConnectorBundle,
    );
    reg.register(
        team_github_connector::HANDLER_MODULE,
        team_github_connector::GithubConnectorBundle,
    );
    reg.register(
        team_agentic_resources::HANDLER_MODULE,
        team_agentic_resources::AgenticResourcesBundle::default(),
    );
    reg.register(
        team_task_registry::HANDLER_MODULE,
        team_task_registry::TaskRegistryBundle::default(),
    );
    reg.register(
        cadencer::HANDLER_MODULE,
        cadencer::CadencerBundle::default(),
    );
}

/// The README for AIs (`docs/ai-readme.md`), built into the binary and passed to
/// `main_with` as its readme section.
pub const AI_README: &str = include_str!("../../../docs/ai-readme.md");

pub mod bundles;

/// The refusals of this crate, by key (aisixteen/fantastic#760).
static REFUSAL_TEXTS: fantastic_kernel::texts::Texts =
    fantastic_kernel::texts::Texts::new(include_str!("res/refusals.txt"));

/// This crate's refusal text `key` with its parameters filled (the binary's too).
pub fn text(key: &str, params: &[(&str, &str)]) -> String {
    REFUSAL_TEXTS.render(key, params)
}

#[cfg(test)]
extern crate self as fantastic_team;

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod test_common;
#[cfg(test)]
use test_common::boot as test_boot;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_team_registers_the_task_registry() {
        let mut reg = BundleRegistry::new();
        register_team(&mut reg);
        assert!(reg.get("task_registry.tools").is_some());
    }

    #[test]
    fn register_team_adds_the_team_bundles_to_any_registry() {
        let mut reg = BundleRegistry::new();
        register_team(&mut reg);
        let names: Vec<&str> = reg.catalog().map(|(n, _)| n).collect();
        assert!(names.contains(&"team_git.tools"));
        assert!(names.contains(&"team_github.tools"));
        // An `fantastic_tui::Extra` is a plain fn over the registry.
        let _extra: fantastic_tui::Extra = register_team;
    }

    /// The crate's refusal texts load, every call names a key the file holds with exactly its
    /// parameters, and the file holds no key that no call names (aisixteen/fantastic#760).
    #[test]
    fn the_refusal_texts_match_their_calls() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let problems =
            fantastic_kernel::refusal::check::check_sources(&crate::REFUSAL_TEXTS, &root);
        assert!(problems.is_empty(), "{problems:#?}");
    }

    /// No refusal prose stays inline in the crate's error calls (aisixteen/fantastic#760).
    #[test]
    fn no_refusal_prose_stays_in_the_code() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let problems = fantastic_kernel::refusal::check::inline_prose(&root);
        assert!(problems.is_empty(), "{problems:#?}");
    }
}

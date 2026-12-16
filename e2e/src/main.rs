//! THE TEAM'S E2E RUNNER — base's launcher (`fantastic_e2e::runner`) over this repo's tests:
//! `init` with the team's harness (its repo, `e2e/tests`, the team binary as the kernel),
//! then `entry`, which also serves `probe <test dir>` and `meter …` for the lanes it creates.
//!
//! `fantastic-team-e2e --free --no-model --lanes 999` every free test (no model, no key)
//! `fantastic-team-e2e --group cli --free --no-model` one group
//! `BACKEND=vllm fantastic-team-e2e --group gpu_cli` the real-model twins (by hand, never in CI)

mod registry {
    include!(concat!(env!("OUT_DIR"), "/probes.rs"));
}

fn main() {
    fantastic_e2e::init(fantastic_team_e2e::harness()).expect("the harness, set first");
    let argv: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(fantastic_e2e::runner::entry(&argv, registry::PROBES));
}

#[cfg(test)]
mod tests {
    use super::registry::PROBES;

    /// The tree as checked in: every `runner: probe.rs` test has its probe, each probe plays
    /// its own `test.yaml` id, every mute has its form.
    #[test]
    fn the_checked_in_registry_matches_the_suite() {
        let h = fantastic_team_e2e::harness();
        let all = fantastic_e2e::suite::load(&h.repo, &h.test_roots).unwrap();
        assert!(!all.is_empty(), "no tests found");
        assert_eq!(
            fantastic_e2e::runner::check_registry(&all, PROBES),
            Vec::<String>::new()
        );
        assert!(fantastic_e2e::suite::check_muted(&all).is_empty());
    }
}

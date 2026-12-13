# bundles/app_team_spawn_trees

The team the app makes (`fantastic_team_app --dir`: the agents seeded by the first run from `crates/team/blueprint.yaml`), not test cards, runs two
trees with a scripted model (#227):

- the main lead spawns a sub-lead (the `lead` card), which spawns a worker;
- the main lead spawns a `project_lead`, which spawns a worker.

Each parent deletes what it spawned (a worker by its parent, the sub-leads by the main lead).
The probe drives as the CLI channel `mcp`, with the lines the shipped team blueprint gives it. The CLI's key store `cli_credentials` keeps its shipped mode and the probe does not touch it: the `mcp` leg holds only `set` on it, and a ref is declared only by `update_agent` from the store's parent or the operator (base #917), so the channel declares none there. The model's key is on the provider's own env-ref store, which the probe creates with its ref in the create (the probe's `create` line on `user`). The probe then only points the model at the plug: it fills in the shipped provider (an update), its key on its own env-ref store under it, and sets the lead's `model`; the lead names the provider and holds the line on it it hands to its spawns, as the team's yaml says. No
card or grant is touched. Everything is async (grant model v9): a `send`'s ack gives the sender no pass, so each child reports to its parent with a plain `send` (`{{parent}}`) and the report wakes the parent: `w1` reports to `s1`, which deletes it and reports to the lead; the lead then spawns `p1`, which does the same with `w2`; the lead deletes both sub-leads.

Needs `fantastic_team_app` next to `--bin` (a Skip otherwise).

Checks: the bundles registry serves the repo's bundles (`crates/team/bundles/`); all four lanes asked the model (so four
spawns succeeded); no agent with `spawned_by` is left; every agent's parent exists; the
records are the ones the app made; the registry counts nothing running.

Mutation: give the `lead` bundle a line it does not hold itself (for example `kernel_state: {call: ['*']}`) in its `can` (`crates/team/bundles/lead/bundle.yaml`) and the sub-lead's spawn is refused
(`not_allowed`); lane `s1` and `w1` never run and the check on lanes fails.

Waiting on aisixteen/fantastic#467 (#233): under fantastic's reach (god mode) every agent is granted `*` on the credential store, so no key procedure exists in the team. But reach writes a new agent's grants after a spawn, once the lead's first `send` has begun its first turn. With the tiers' `credentials` ref kept, that first turn fails and the spawned agents never answer (checked: 3 of 13 turns served). So this test removes the tiers' `credentials` ref (the spawned agents ask the plug without a key), and the check "a worker started with a send reads its key under reach" is NOT made here until #467 is fixed. No sleep, no grant in the probe.

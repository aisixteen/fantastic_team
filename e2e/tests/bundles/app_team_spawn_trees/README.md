# bundles/app_team_spawn_trees

The team the app makes (`fantastic_team_app --dir`: the agents seeded by the first run from `crates/team/blueprint.yaml`), not test cards, runs two
trees with a scripted model (#227):

- the main lead spawns a sub-lead (the `lead` card), which spawns a worker;
- the main lead spawns a `project_lead`, which spawns a worker.

Each parent deletes what it spawned (a worker by its parent, the sub-leads by the main lead).
The probe acts as the test's operator, as on every fleet: after the first run seeds the folder and stops, the CLI channel `mcp` and its cap `web` get the stock fleet's operator lines (`e2e/fleets/stock`) in their records (grant model v9: the channel is an agent gated by its lines, and the product seeds it with base's lines only). The key mode is the person's choice: the probe chooses `plain` as the set-up page does (`set_key_mode` on a `setup.tools` agent that holds an `update` line on `credentials` (`backend`, `file`, `refs`: what the plain mode writes), in a second run that stops before the app starts), so fantastic makes the `credentials` store; the app and the team choose none (#261). The probe keeps the model's key in it with the store's `set` (the ref declared first), as the set-up page does. The probe then only points the model at the plug: it adds a provider under `user`, beside the lead (its key the one in the credential store; the lead holds no line on the stock `credentials` tree, so a provider under the lead could not read it) and the lead names it (`provider_id`, `model`), as the team's yaml says the person does. No
card or grant is touched. Everything is async (grant model v9): a `send`'s ack gives the sender no pass, so each child reports to its parent with a plain `send` (`{{parent}}`) and the report wakes the parent: `w1` reports to `s1`, which deletes it and reports to the lead; the lead then spawns `p1`, which does the same with `w2`; the lead deletes both sub-leads.

Needs `fantastic_team_app` next to `--bin` (a Skip otherwise).

Checks: the bundles registry serves the repo's bundles (`crates/team/bundles/`); all four lanes asked the model (so four
spawns succeeded); no agent with `spawned_by` is left; every agent's parent exists; the
records are the ones the app made; the registry counts nothing running.

Mutation: give the `lead` bundle a line it does not hold itself (for example `kernel_state: {call: ['*']}`) in its `can` (`crates/team/bundles/lead/bundle.yaml`) and the sub-lead's spawn is refused
(`not_allowed`); lane `s1` and `w1` never run and the check on lanes fails.

Waiting on aisixteen/fantastic#467 (#233): under fantastic's reach (god mode) every agent is granted `*` on the credential store, so no key procedure exists in the team. But reach writes a new agent's grants after a spawn, once the lead's first `send` has begun its first turn. With the tiers' `credentials` ref kept, that first turn fails and the spawned agents never answer (checked: 3 of 13 turns served). So this test removes the tiers' `credentials` ref (the spawned agents ask the plug without a key), and the check "a worker started with a send reads its key under reach" is NOT made here until #467 is fixed. No sleep, no grant in the probe.

# cadencer/digest_reaches_driver (free)

Bundles mode (the test's own fleet/agents/bundles/agent.yaml; the bundles registry, the task registry, the cadencer reading the created tree from the root's reflect and the task registry). The probe creates a `project_lead` through the registry as the operator and hands it one message; its scripted turns create two workers through `bundles`. The probe then sets the cadencer's cadence to 2s; it never sends a `tick`.

Asserts: a model request reaches the lead holding the digest (both created workers, named as the root's reflect lists them, as `<id>: idle`, then the `load:` line); the cadencer's `status` shows `ticks` and `digests_sent` of at least 1, `delivery_errors` 0 and a metered `digest_bytes_per_hour`; the team log has no `cadencer call tick`.

The digest tree is the one under the registry's `project_lead` (`crates/team/src/plan.rs` `tree_rows`), so the scripted lead is the created `project_lead`, not the stock `lead`.

Mutation: return early in `restart_timer` (`crates/team/src/cadencer.rs`) before the timer is created and the test fails.

Then the state of each agent comes from the tasks it holds (#193): the probe adds a `paused` task held by one worker and a `done` one held by the other. Asserts: the lead's digest shows each worker in that state; the load line counts neither as busy or idle and one task as done; the task registry lists both with their source, holder and status.

Mutation: let `rows_of` (`crates/team/src/plan.rs`) answer `idle` for an agent whose task is paused and the paused check fails.

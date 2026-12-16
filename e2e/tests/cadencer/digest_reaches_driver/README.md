# cadencer/digest_reaches_driver (free)

Bundles mode (the test's own fleet/agents/bundles/agent.yaml; the bundles registry, the task registry, the cadencer reading the created tree from the root's reflect and the task registry). The probe creates a `project_lead` through the registry as the operator and hands it one message; its scripted turns create two workers through `bundles`. The probe then sets the cadencer's cadence to 2s; it never sends a `tick`.

Asserts: a model request reaches the lead holding the digest (both created workers, named as the root's reflect lists them, as `<id>: idle`, then the `load:` line); the cadencer's `status` shows `ticks` and `digests_sent` of at least 1, `delivery_errors` 0 and a metered `digest_bytes_per_hour`; the team log has no `cadencer call tick`.

The digest tree is the one under the registry's `project_lead` (`crates/team/src/plan.rs` `tree_rows`), so the scripted lead is the created `project_lead`, not the stock `lead`.

Mutation: return early in `restart_timer` (`crates/team/src/cadencer.rs`) before the timer is created and the test fails.

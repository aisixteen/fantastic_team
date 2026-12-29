# bundles/one_store_survives_restart (free)

Every AI agent's memory and the task registry point at ONE store agent (#185): a `sqlite_store` named `memory`, one file `.fantastic/memory.db` in the team directory. The home's own `memory` agent is that store; this test runs the default.

The lead, on the scripted model, creates one worker through the bundles registry, adds one task to `tasks`, changes it 12 times (`status`, `assign`, `report`, four rounds), then `done`.

Asserts: the agent list holds exactly one `sqlite_store.tools` agent, `memory`, and no `*_memory` agent besides the kernel's own `kernel_memory`; the lead's `memory_store_id`, the lead's `provider_id` (the fleet's provider, which keeps its own state in `provider_store`) and `tasks`' `task_store_id` name it; the created worker names it too and the store admits the worker; `.fantastic/memory.db` exists in the run dir; after the team is stopped and started again on the same directory, the task says its whole history and its last report, the store holds one row of it (team #524: the tasks agent deletes a task's older copies by its `prune` line), and the `tasks` row (`list`) is back, unchanged, still one stored row (that an agent's history rows survive a restart is base's, `E136_sqlite_history_restart`).

The scripted model serves the lead only: the create carries no task, so the worker calls the model never.

What the registry writes on an agent (#329): with the team stopped the probe reads the created worker's record on disk. Asserts: it is a `worker` under the lead with its card's directive; every other field is the kernel's (`id`, `handler_module`, `parent_id`, `can`), its card's (`crates/team/bundles/worker/bundle.yaml`) or the lead's own with the same value; it holds no `role`, `created_by`, `spawned_by`, `lead` or `limits`. A fork (`create` with `from`) is not made here: the shipped lines refuse to copy a chat (#521).

Mutation: in `make` of `crates/agentic_resources/src/lib.rs` insert a field of the registry's own into `fields`.

A free test: `cargo run --manifest-path e2e/Cargo.toml -- --free --no-model --group bundles --id one_store_survives_restart`; CI runs it with the other free tests.

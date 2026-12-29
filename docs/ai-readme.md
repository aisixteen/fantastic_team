# fantastic_team: README for AIs

You are reading the text of the `fantastic_team` binary, the team's start-up. Use only what is written here. Every command below exists in this repo.

## 1. Build and check

- Build: `cargo build --workspace`. The binary is `fantastic_team`.
- Check: `fantastic_team | cat` (no words, its output not a terminal) starts nothing and prints fantastic's readme followed by this file (the command line is fantastic's).
- Tests: `cargo test --workspace`.
- e2e: `cargo run --manifest-path e2e/Cargo.toml -- --free --no-model` runs the binary on a scripted model and a fake forge (no network, no key). See `e2e/README.md`.

## 2. Start the team

Run it from the directory the team lives in (`cd` there first).

- The command line is fantastic's, unchanged: `--headless`, `canvas`, `run …`, `mcp` and `send` are fantastic's words, and `webui` is the team's own. `--headless` (no screen; the page's `web` host listens on its recorded or a free 127.0.0.1 port), `webui [--port N] [--host ADDR]` (serves the team page; refused with `canvas`). It runs in the directory it is started in: there is no `--dir`. In a folder whose team already runs, a word that would start one prints `this folder's team already runs (pid N): <page address>` and exits 0. `--tui`, a bare `--port`, `--instructions` and `--resend-instructions` are gone; fantastic refuses them.

Nothing is read from a config file: the team is the agent records in `.fantastic/agents/`. Make them with `send` (`create_agent` payloads, under ids you choose; see section 3). The first run in a folder writes the team's own from its blueprint (`crates/team/blueprint.yaml`); later runs read the records alone.

The web UI is fantastic's own canvas page, open on the main canvas (the canvas and the canvas page found by bundle, never by id): `kernels | agents | canvas`, with the `fit | col | spatial` switch. A click on an agent shows it on the right. The task registry, the cadencer, the github connector and the bundles registry each draw there through their own renderer, which calls only its own agent's verbs. The team keeps no page of its own.

## 3. Records

The agents are record files under `.fantastic/agents/` that the kernel loads at start. Every setting is a field of an agent record, set with `create_agent` / `update_agent` through `fantastic_team send`, with a `create_agent` payload sent to the root (`kernel_state`) under an id you choose. A grant is ONE line in the caller's own record, its `can` (grant model v9): `{target: {call: [verbs]}}`, `{update: [fields]}` or `{create: {who, what}}`; a line on an agent reaches its whole tree, an agent calls its own tree with no line, and an ancestor whose tree does not hold the target must hold the line too (`update_agent` replaces the whole `can`, so restate the lines it has; you hand out only the lines you hold). The app makes its own team the same way (`crates/team/src/new_team.rs`): `lead` at the top, and under it `github`, `bundles`, `tasks` (the task registry: its tables in `memory`, its tracker `github`), `cadencer` (its digests and the check of an idle lead), `worker_exec`, `worker_files` and the connector's key store `github_credentials` (team #491). The root's `position_creates: false` (the blueprint's `root:`) makes every create go by a create line; the registry holds the team's, and its `rules` give each child its lines on tools: some by id (keep those ids), and the worker's exec and file bridge and the task registry by kind (`bundle:<handler_module>`), copied from the child's asker and narrowed to the verbs the rules write.

- An AI agent's settings are its record's own fields: `handler_module`, `model`, `endpoint`, `credentials` (a store and a ref), prices, `can`.
- The first agent is an ordinary AI record. Its directive is its `system_prompt_file` (read through its `file_bridge_id`), or a message sent with `send`. The caller defines the agents: nothing is created behind the records.
- Connectors, the task registry, the memory store and the credential store are agent records with their own fields (`team_git.tools` with `repo_dir`, `workspace_root`, `remote`, `default_branch`, the commit author `author_name` and `author_email`, and a `directive`; `team_github.tools`; `task_registry.tools` with `task_store_id` and `task_tracker_id`; `sqlite_store.tools`; `credential_store.tools`).
- The cadencer's `cadence`, `quiet` and `enabled`, for its scope (its parent's subtree), and its `task_registry_id`.
- The bundles: meta bundles (`base: ai_chat.tools`, `sentence`, `record: {post_system_prompt}`; no provider, no model and no lines: the registry's `rules` give those), built into the binary and listed by `reflect` with `bundles: all`. A `.fantastic/bundles/<name>/bundle.yaml` you write adds one, or replaces the built-in one of that name. The bundles registry creates each child for its asker (the asker must hold the bundle's lines) and holds no limit; `create {bundle, model?}` runs the child on its asker's backend with the model the asker names; it sends the child nothing (the asker then `send`s it its work).

Keys are never written in a record. Name the credential ref, set the environment variables the credential store reads in your shell, and tell the user which names to set.

## 4. Give it work

Work comes from GitHub issues. Every open issue of the tracker is work; the issue's text is the task's instructions. The task registry's `pull` (`crates/task_registry`, the agent `tasks`) reads the open issues of the repos the `github` connector's record lists and adds each one that is not a task yet as a waiting task (`owner/name#N`, source `gh:owner/name#N`); the lead hands them out (`assign`, `status`) and reads each issue through the connector. `list` on `tasks` shows what was taken and by whom.

## 5. Rules

- Never put a key, token or password in a file, an argument, a commit or a log. Keys come from the credential store.
- Never push to the default branch (`main`), and never force-push. Workers push work branches through the git connector only.
- The shipped main lead holds the connector's `merge`: it merges an open pull request into the default branch, names the state of its checks and reads no review. Only GitHub's branch protection requires an approval.

## 6. Troubleshooting

- `fantastic: the UI needs a terminal`: where there is none, run `fantastic_team webui` or `fantastic_team --headless`.
- `fantastic: unknown \`--tui\``: the team's own surface flags are gone; use fantastic's words (`webui --port N`, `--headless`).

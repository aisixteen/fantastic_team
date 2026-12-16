# fantastic_team: README for AIs

You are reading the text of the `fantastic_team` binary, the team's start-up. Use only what is written here. Every command below exists in this repo.

## 1. Build and check

- Build: `cargo build --workspace`. The binary is `fantastic_team`.
- Check: `fantastic_team readme` prints fantastic's readme followed by this file (the command line is fantastic's).
- Tests: `cargo test --workspace`.
- e2e: `cargo run --manifest-path e2e/Cargo.toml -- --free --no-model` runs the binary on a scripted model and a fake forge (no network, no key). See `e2e/README.md`.

## 2. Start the team

Run it from the directory the team lives in (`cd` there first).

- The command line is fantastic's, unchanged (`fantastic readme` documents it): `--headless` (no screen; the page's `web` host listens on its recorded or a free 127.0.0.1 port), `webui [--port N] [--host ADDR]` (serves the team page; the team's own word, refused with `canvas`), `ai <backend> …`, `run …`, `system`, `mcp`, `send`, `import`, `migrate-home`, `readme`. It runs in the directory it is started in: there is no `--dir`. `--tui`, a bare `--port`, `--instructions` and `--resend-instructions` are gone; fantastic refuses them.

Nothing is read from a config file: the team is the agent records in `.fantastic/agents/`. Make them with a recipe and `send` (`create_agent` payloads, under ids you choose; see section 3). The team uses no blueprints.

The web UI is fantastic's own canvas page (`/canvas_page/file/index.html`): `kernels | agents | canvas`, with the `fit | col | spatial` switch. A click on an agent shows it on the right. The task registry, the cadencer, the github connector and the bundles registry each draw there through their own renderer, which calls only its own agent (`web_call`). The team keeps no page of its own. The dispatcher, when a lead made one, takes `control {node, action, confirm?}`: `start`, `pause`, `stop`, `hand_task`, `add_worker` or `remove_worker`; `stop` and `remove_worker` without `confirm: true` answer with a question, and the answer is `{sent, error?}`.

## 3. Records

The agents are record files under `.fantastic/agents/` that the kernel loads at start. Every setting is a field of an agent record, set with `create_agent` / `update_agent` through `fantastic_team send`, with a `create_agent` payload sent to the root (`kernel_state`) under an id you choose. A grant is ONE line in the caller's own record, its `can` (grant model v9): `{target: {call: [verbs]}}`, `{update: [fields]}` or `{create: {who, what}}`; a line on an agent reaches its whole tree, an agent calls its own tree with no line, and an ancestor whose tree does not hold the target must hold the line too (`update_agent` replaces the whole `can`, so restate the lines it has; you hand out only the lines you hold). The app makes its own team the same way (`crates/team/src/new_team.rs`): `lead`, and under it `github`, `bundles`, `tasks` (the task registry: its tables in `memory`, its tracker `github`), `worker_exec` and `worker_files`. The `dispatcher` and the `cadencer` are not there at the start: the lead starts them through the registry (`bundles create`) under those ids when it judges them useful (#292). The root's `position_creates: false` (the blueprint's `root:`) makes every create go by a create line; the registry holds the team's, and its `rules` give each child its lines on tools by id, so keep the ids.

- Templates are the `tiers` field of the `agentic_resources` (bundles registry) record, plus each AI record's own fields: `handler_module`, `model`, `endpoint`, `credentials` (a store and a ref), prices, `can`.
- The first agent is an ordinary AI record. Its directive is its `system_prompt_file` (read through its `file_bridge_id`), or a message sent with `send`. The caller defines the agents: nothing is created behind the records.
- Connectors, the task registry, the memory store and the credential store are agent records with their own fields (`team_git.tools` with `repo_dir`, `workspace_root`, `remote`, `default_branch` and a `directive`; `team_github.tools`; `task_registry.tools` with `task_store_id` and `task_tracker_id`; `sqlite_store.tools`; `credential_store.tools`).
- `groups` is a field of the dispatcher (name → worker ids); the cadencer's `group_settings` its `cadence`, `stall_after`, `quiet` and `enabled`.
- The bundles: meta bundles, `.fantastic/bundles/<name>/bundle.yaml` (`base`, `sentence`, `record: {post_system_prompt, can}`; no model), written at the first run and listed by `reflect` with `bundles: all`. The bundles registry creates each child for its spawner (the spawner must hold the bundle's lines) and holds no limit; `spawn {bundle, model?}` runs the child on its spawner's backend with the model the spawner names; it sends the child nothing (the spawner then `send`s it its work).

Keys are never written in a record. Name the credential ref, set the environment variables the credential store reads in your shell, and tell the user which names to set.

## 4. Give it work

Work comes from GitHub issues. Every open issue of the tracker is work; the issue's text is the task's instructions. The task registry's `pull` (`crates/task_registry`, the agent `tasks`) reads the open issues of the repos the `github` connector's record lists and adds each one that is not a task yet as a waiting task (`owner/name#N`, source `gh:owner/name#N`); the lead hands them out (`assign`, `status`) and reads each issue through the connector. `list` on `tasks` shows what was taken and by whom.

## 5. Rules

- Never put a key, token or password in a file, an argument, a commit or a log. Keys come from the credential store.
- Never push to the default branch (`main`), and never force-push. Workers push work branches through the git connector only.
- Merging is the maintainer's decision.

## 6. Troubleshooting

- `fantastic: the UI needs a terminal`: where there is none, run `fantastic_team webui` or `fantastic_team --headless`.
- `fantastic: unknown \`--tui\``: the team's own surface flags are gone; use fantastic's words (`webui --port N`, `--headless`).

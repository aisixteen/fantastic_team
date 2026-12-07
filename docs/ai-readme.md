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

The web UI's left column is fantastic's sidebar agent's html view: the agent tree, each chat's
state, what waits for the person and the files. A click opens that agent in the right pane from
its own `reflect`; when the page's leg may not read it, the dispatcher's `open` (agent
`dispatcher`) grants the leg what drawing it takes and the page reflects again. It reads no
secrets and sends no work. `control {node, action, confirm?}` sends start, pause or stop to a worker (any other action is refused); stop needs `confirm: true`, and the answer is `{sent, error?}`.

The right pane fills the height beside the tree: the chat's transcript scrolls inside it and the chat has no fixed height. An `embed {id}` row in the chat's history is drawn as a card where the row sits (a sandboxed iframe of the host agent's `get_html`; `unembed` removes it, the X hides it in the page only); the page's leg may call that host's panel verbs plus `get_html` and `watch`, granted at `open` and again after a turn, never `*`. When a canvas named after the node exists (`canvas_<id>`, what `new_canvas {name: <id>}` makes), the `open` reply carries `canvas {id, url}` and the pane shows a Canvas button that swaps the chat for `url` (`/canvas_page/file/index.html?canvas=<id>`) in an iframe. The `agents` rows carry `has_children`, so a subtree and the whole tree column fold (remembered in the browser). Up to 600 px wide the list and the pane are two snap panels side by side: opening a node scrolls the pane into view and Back scrolls the list back. 

## 3. Records

The agents are record files under `.fantastic/agents/` that the kernel loads at start. Every setting is a field of an agent record, set with `create_agent` / `update_agent` through `fantastic_team send`, with a `create_agent` payload sent to the root (`kernel_state`) under an id you choose. A grant is ONE line in the caller's own record, its `can` (grant model v9): `{target: {call: [verbs]}}`, `{update: [fields]}` or `{create: {who, what}}`; a line on an agent reaches its whole tree, an agent calls its own tree with no line, and an ancestor whose tree does not hold the target must hold the line too (`update_agent` replaces the whole `can`, so restate the lines it has; you hand out only the lines you hold). The app makes its own team the same way (`crates/team/src/new_team.rs`): `lead`, and under it `github`, `bundles`, `tasks` (the task registry: its tables in `memory`, its tracker `github`), `worker_exec` and `worker_files`. The `dispatcher` and the `cadencer` are not there at the start: the lead makes them under those ids when it judges them useful (#292). The bundle cards hold lines on tools by id, so keep the ids.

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

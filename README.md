# AISixteen Fantastic Team: a software factory

Program: `fantastic_team`. The long install guide is docs/install.md.

**A software factory on [fantastic](https://github.com/aisixteen/fantastic).** Work comes in as a queue of tasks (an issue, a bug, a feature request). A lead plans and splits each task, workers do the parts in parallel on isolated branches and worktrees, checks and tests run, and the result goes to git or GitHub as a pull request. A person reviews it, and a person or the main lead merges it. Any model, self-hosted. You come back to done work, not to a chat.

```
issue / task in -> lead plans and splits -> workers code in parallel (own branches)
  -> tests and checks -> pull request -> review and merge
```

It is not only for code. A task is any piece of work that can be described exactly and checked: code, documentation, research, triage, data, review, translation or ports. Delivery to git/GitHub is optional and pluggable.

## Install

You need `git`, a Rust toolchain with `cargo`, and Linux or macOS. `gh` is optional. CI unit-tests on Linux, macOS and Windows; the run was verified on Linux only (docs/install.md).

```
git clone https://github.com/aisixteen/fantastic_team
cd fantastic_team
sh scripts/build.sh
./target/release/fantastic_team | cat
```

The last command prints the guide and starts nothing: that is what the program does with no words when its output is not a terminal. The script ends with two lines: `sha256: <hash>  <name>` and `built: <path>`. The `built:` path is a versioned copy, `target/release/fantastic_team-<version>-<target>`, with the same bytes as the plain binary.

The binary is `target/release/fantastic_team`. There are no releases yet, so build from source. On macOS the build needs `MACOSX_DEPLOYMENT_TARGET=14.0`; `.cargo/config.toml.example` sets it under `[env]`.

For the step-by-step version, with the GitHub App registration and troubleshooting, see docs/install.md. The build is reproducible in intent: `rust-toolchain.toml` pins the toolchain, `scripts/checksums.sh` writes `SHA256SUMS`, and `scripts/verify.sh` checks a binary against it (docs/install.md, Reproducible builds).

## Configure

There is no config file. A team is agent records, and config is fantastic's: a record's own fields, a recipe's arguments and `send`. The `fantastic_team` binary is fantastic's command line with this repo's bundles added (see Run), so the records are made the way fantastic makes any agent: with `create_agent` under an id you choose. The first run in a folder seeds the team's fixed agents from `crates/team/blueprint.yaml` (ids as written: the registry's rules name agents by id); every later run rehydrates them from disk. The team's bundles are in the binary: nothing of them is written to the folder.

- **`send`**: every agent is a `create_agent` payload, an AI agent too (a chat, its provider and a key store are plain records: fantastic's `ai` recipe and its wizards are gone, base#1165): `fantastic_team send '{"target": "kernel_state", "payload": {"type": "create_agent", ...}}'`.
- **A directory that already holds `.fantastic/agents/`** (records you wrote or copied).

The agents are record files under `.fantastic/agents/` that the kernel loads at start; change one with `update_agent`.

The first run of `fantastic_team` in a folder, from the CLI or the desktop app alike (`crates/team/src/hydrate.rs`), writes the blueprint's agents (the person is outside the kernel: there is no `user` agent): `lead` (the `lead` bundle) at the top, under the root, and everything else of the team under it (team #491): `github`, `bundles` (the registry), `tasks` (the task registry, its tracker `github`), `cadencer` (its digests and the check of an idle lead), `worker_exec`, `worker_files` and the connector's key store `github_credentials`, with the other end of each edge on the stock `memory`, `files` and the root. The lead reaches each by position, with every verb; a chat it makes sits beside them and reaches each only by the lines the registry hands it. The ids are fixed, so the registry's lines by id (`github`, `bundles`) are true as written; the worker's exec and file bridge and the task registry it names by kind (`bundle:exec_bridge.tools`, `bundle:file_bridge.tools`, `bundle:task_registry.tools`), and a child copies its asker's lines on them. Edit the records afterwards with `update_agent`, as with any agent (replace `owner/name` in `github`). Git itself has no agent (team #500): what needs no key is plain `git`, run by the lead and its workers through `worker_exec`, and the two steps that need the GitHub key, `push` and `fetch`, are verbs of `github`. They take the `path` of a clone or a worktree inside the team's folder whose remote `origin` is the https address of a repo on the record's `repos`; the key goes only to that repo's GitHub, through the environment of that one git process, which runs in a private repository of its own in the system's temporary folder (so that folder must not be inside the team's) and reads no config, hook or alternates file of the clone. A push goes never to the default branch, `main` or `master`, and never with a force. A shallow clone works; a partial one (`--filter`) is refused. Name the commit author (name and email) in the lead's instructions. The model: the lead names no provider, so on the first start fantastic's setup backend (the stock agent `setup`, a script) speaks first in the lead's own chat, in the page or the terminal, and puts the lead on the provider, key store and model you pick; the `setup` button or `/setup` opens it again, in the lead's chat and in every chat the lead makes, which take the lead's provider. To set a team up by its records instead, there is a template at the top, under the root: the provider `provider`, unconfigured, with its settings store `provider_store`, and the lead holds the line on it that it hands to the chats it creates. Before the first start edit its record, its bundle (`handler_module`, `anthropic_backend.tools` by default; no update changes it later), `endpoint`, `credentials` (a key store and ref, e.g. a store you make under it) and `model` (these three also later with `update_agent`), and name it in the lead's `provider_id`.

Every bundle's directive starts with a short section, "How the system works": which agents exist and their ids, what each tool agent is for, that an agent is started with `create` and deleted by the agent that created it (its own decision, as in fantastic), and that API keys reach every agent on their own (the team runs on fantastic's god mode, `reach`), so there is nothing to grant.

The `fantastic_team` binary creates no coding agent of its own: no lead or worker is a default, and nothing is added behind the records. `scripts/new-task.sh` renders a task file for whatever agents you made.

### A hosted model on the OpenAI wire

The lead's own chat sets this up by questions (see above). To do it by records, for a team that starts with no person at the page and a hosted model that speaks the OpenAI chat-completions wire, lay these records. The provider's bundle is a record field that no update changes, so it is laid in the record file before the start that first runs the team on it: let the first run write the records (`fantastic_team --headless` in the empty folder, then Ctrl-C before any message), edit the files below with the team stopped, and start it again.

1. **The provider** (`.fantastic/agents/provider/agent.yaml`): set its bundle, its endpoint, its default model and the line to its key:

   ```yaml
   handler_module: openai_backend.tools
   endpoint: https://api.example.com/v1
   model: MODEL
   temperature: TEMPERATURE
   top_p: TOP_P
   credentials:
     store: provider_keys
     ref: model
   ```

   `endpoint` is the server's base URL up to `/v1` (the provider appends `/chat/completions`); `model` is the model id the server takes. `temperature` and `top_p` are the values the model's own card recommends: without them nothing is sent and the server's defaults apply. Keep the record's other fields (`id`, `memory_store_id`, `parent_id`).

2. **Its key store**, a new record under it (`.fantastic/agents/provider/agents/provider_keys/agent.yaml`), on the `env` backend: the key is read from an environment variable of the team's process at each call, and nothing is kept at rest. The provider reads it by position (it sits under the provider), so it needs no line:

   ```yaml
   id: provider_keys
   handler_module: credential_store.tools
   backend: env
   parent_id: provider
   refs:
     model:
       host: api.example.com
       env:
         api_key: MODEL_API_KEY
   ```

   `host` is the endpoint's host (with its port when the URL names one): the key is sent to that host only. The provider's `credentials` line names the store and the ref. Export the variable (`MODEL_API_KEY` here, any name) in the shell that starts the team. The environment carries the key only: which provider and model run is the records', never a variable (owner decision of 2026-12-20). A keyless server (one on your own machine) takes no key store and no `credentials` line.

3. **The lead's provider, model and call form** (`.fantastic/agents/lead/agent.yaml`), beside its other fields:

   ```yaml
   provider_id: provider
   model: MODEL
   call_form: CALL_FORM
   ```

   `call_form` is the form the model writes its calls in, `json` or `xml`, whichever its card shows; without it the form is `json`. A model whose own form fantastic knows keeps that one.

   A chat with no model is refused before anything is sent; the chats the lead creates take its model unless their `create` names one.

`endpoint`, `model` and `credentials` can also change later with `update_agent` on a running team (`lead` takes `model` the same way); the bundle cannot. The free e2e `cli/hosted_openai_wire_home` lays exactly these records over a fresh home and has the lead answer its first message through a scripted OpenAI-wire server.

### Bundles

A bundle is a META BUNDLE, fantastic's `bundles/<name>/bundle.yaml` with a `base` and no program: its directive (`record.post_system_prompt`) over the AI chat (`ai_chat.tools`), with no provider and no model (both are the chat's own fields). The coder bundles are compiled into the binary (`crates/team/bundles/`: `worker`, `lead`, `issue_keeper`, `issue_writer`, `spec_reviewer`, `project_lead`); the kernel holds them before the tree, `reflect` (`bundles: all`) lists them, and a folder you put under `.fantastic/bundles/` adds a bundle, or replaces the team's of that name. The main `lead` is an instance of the `lead` bundle (`handler_module: lead` in the blueprint). The bundles registry is `agentic_resources` (this repo's `crates/agentic_resources`, moved from fantastic in #245); it reads the bundles from the kernel's bundles and writes no field of its own on the agents it creates. A bundle:

```yaml
# .fantastic/bundles/worker/bundle.yaml
base: ai_chat.tools
sentence: Carries out the task its lead hands it and hands it back with one message.
record:
  ui:
    robot: worker
  repeat_check:
    all_models:
      repeats: 6
  post_system_prompt: |
    # The worker directive
    ...
```

`ui.robot` is the colour of the robot its chats show: `lead` (`lead`, `project_lead`), `worker`, `scribe` (`issue_writer`), `guard` (`spec_reviewer`) or `scout` (`issue_keeper`).

`repeat_check` is the loop guard of its chats, whatever their model: an answer that says the same thing 6 times is cut and asked again.

The lead starts every worker and sub-lead with `create {bundle, model}` on the registry (it creates the agent and sends nothing; the lead then gives it its work with a plain `send`), after it reads the bundles it may start (`reflect` on the root with `bundles: all`); it does not use `create_agent` for them. The child runs on its asker's backend (its handler and provider fields) with the `model` the create names (the asker's own when it names none): the asker picks the model from its own job prompt. `backend: {handler_module, …}` in `create` puts the child on another backend. The rules name some agents by id (the `project_lead` bundle holds a line on `github`), so make those agents under exactly those ids, as the blueprint does; the team's resources they name by kind, `bundle:<handler_module>` (#491 U4): the child copies each line its asker holds on an agent of that bundle, narrowed to the verbs the rules write, and only a line the registry holds, so a second team's lead holding a line on its own exec makes workers on that exec. THE REGISTRY IS THE ONE WAY TO START AN AGENT. The team's blueprint sets the root's `position_creates: false`, so no agent creates by position, even under itself: a create needs a create line naming the bundle, and the registry holds the team's one for its bundles (the lead's one create line names only the github connector, a tool). The registry makes each child AS ITSELF, under its asker (or `parent_id`, an agent in the asker's tree), by its `rules`: `rules.create` names the bundles an agent of each bundle may start, and `rules.lines` the lines a child of each bundle gets (`$parent`, `$provider`, `$store` filled from the child, `@root` the root, `bundle:<handler_module>` its asker's lines on agents of that bundle). A card holds no lines. A chat of the asker's kind gets the asker's repeat check and request settings, and the asker's call form when it runs the asker's model; on another model it writes its calls in that model's own form (#519). The registry's `reflect` shows its `rules` and its ledger: how many agents each parent runs, per bundle. The bundles registry's own view shows who runs on each bundle: base's `reflect {tree: "ids", handler_modules: [..]}` on the root, which the registry sends on as itself (its one line, the root's `reflect`); a lead reads who runs below it with the same `reflect` on its own id.

The task registry is the agent `tasks` (`task_registry`, this repo's `crates/task_registry`, moved from fantastic in #245; first aisixteen/fantastic#429), the team's one tasks agent: a record with `task_store_id` (its tables) and `task_tracker_id` (the agent that is the tracker: the `github` connector). It is seeded with the team (#351). `pull` reads the tracker's open issues (every one, on the repos the connector's record lists) and adds each one that is not a task yet as a waiting task (`owner/name#N`, source `gh:owner/name#N`); the lead and the `project_lead` use its verbs (`pull`, `add`, `assign`, `status`, `report`, `list`, `get`; `assign` sets or replaces the holder) and write a result back to the issue through the connector. Its own html view (the Board page of the design mock) is what the team page mounts for it. The `project_lead` also records, with each task, the `versions` it was done against (`{repo, branch, commit}` per repo), the issue's `source_version` and the mark it was forked from (`fork_from`), and passes a child's `usage` up with `report`. The GitHub connector's `staleness` verb gives the facts for reusing a mark (the commits and files since the recorded commit, whether the issue changed) and the lead decides (#194). The `project_lead` records each issue it hands out (source `gh:owner/repo#N`), its holder (an agent or a subtree root) and every change of holder (each `assign` goes to the task's history), and pushes updates to the source itself through the GitHub connector; nothing syncs automatically.

The memory of every AI agent (the lead and the agents it creates) and the rows of `tasks` live in ONE store agent: the stock `memory`, a `sqlite_store` with one file, `.fantastic/memory.db`, so the history and the task rows survive a restart. The records name it (`memory_store_id`, `task_store_id`); the kernel's own bookkeeping (`kernel_memory`: the record of calls, the calls that failed and the names that keep a named call from running twice) is a second file, `.fantastic/kernel_memory.db`, and survives a restart too.

A child tells its parent with a message when it is done; the parent ends its pass and the message starts the next one. The lead holds no create line for the team's bundles: it asks the registry, whose rules give each child its lines.

On the team page the agents list shows the lead with its tree under it, and a click on an agent opens that agent's own view on the canvas: a chat for the lead and for every AI agent it makes, the task list for `tasks`. The plan is that task list. Approval is the user's chat reply to the lead: its bundle says when it asks (a large plan, GitHub writes) and honours "show me the plan first". Not done yet (#185, #198, later): the e2e. A created agent that reads a key needs a line on the credential store.

The team serves fantastic's own canvas page, open on the main canvas (the URL `webui --port` prints and the app opens: the canvas and the canvas page found by bundle, never by id): the sidebar's kernels and agents lists beside the canvas (One, Columns or Free), each team agent drawn by its own renderer. The page's leg is the stock `canvas_ws`; the team's blueprint adds its lines on the lead and the lead's tools to that stock record on the first run (`crates/team/blueprint.yaml`, its `bundle:` entries, which select the stock web host and its two legs by bundle, never by id). Nothing is granted at run time.

One field is optional: the cadencer's `task_registry_id`, the task registry its digests read.

`templates/` holds example directive files to start from.

**GitHub auth.** With `GH_TOKEN` set, the blueprint's `github_credentials` store under the lead (`env: {token: GH_TOKEN}`) gives the connector a personal token, with no setup. For your own GitHub App, set the connector's credential record to `env: {app_id: VAR, private_key: VAR}` (PEM text or a .pem path). Without a credential the team works local only (worktrees, branches, commits) and every GitHub verb says so. Nothing pastes or stores a token.

**A refused key, set again while the team runs (#450).** An agent reads its key at every request from the key store its `credentials` name (STORE below is that `store`, REF that `ref`), so a key set again there reaches the running team with no restart, and the cadencer wakes the agents that stopped on it: a lead with no member under it (the team's tools beside it do not count) once every third beat while it holds a task, a stalled member through its lead's digest. The team itself stores no key: it reads the one you keep. When STORE keeps the key in your own OS keychain or in your own file (the `keychain` or `file` backend), you `set` the new one there:

```sh
fantastic_team send '{"target": "STORE", "payload": {"type": "set", "ref": "REF", "fields": {"api_key": "NEW_KEY"}}}'
```

`send` prints only that the call was accepted (`{pid, status: accepted}`), and a call STORE refuses prints the same. The answer or the refusal comes later, to a client that keeps an MCP session open (`fantastic_team mcp`, what a coding CLI connects to): make the call there with its `send` tool, and the outcome arrives as the notification `notifications/settle` whose `re` is the call's pid. That client sees the key you put in the call.

When REF names an environment variable (the `env` backend), STORE takes no `set`, and a running team never sees a variable changed after its start: the new value takes effect when you start the team again. Or, with no restart, you move the ref into your own keychain (or, with `"backend": "file"`, into a file only your user can read), with its host, and `set` the key there as above:

```sh
fantastic_team send '{"target": "kernel_state", "payload": {"type": "update_agent", "id": "STORE", "backend": "keychain", "refs": {"REF": {"host": "HOST"}}}}'
```

This one too prints only that it was accepted; its answer is read the same way, in an MCP session.

## Lanes

A lane is one worker template a team may start. Lanes differ in model, price, and the tools granted to them. Run several lanes at once, mix models, and compare them on the same tasks.

Tasks are exact: each says what to read, what to produce, and how to check it. The lead gives each worker its task. A task comes from an issue of the tracker or from a message to the lead: either way it is an entry of the task list. On every beat the cadencer asks a lead that runs no pass whether all that was pending is completed, by it and by its workers.

## Run

The command line is fantastic's, unchanged. `fantastic_team` is `fantastic` with this repo's bundles added to its registry. It takes fantastic's words and one of its own (`webui`), and it runs in the directory it is started in (`cd` there first; fantastic has no `--dir`):

```
fantastic_team                                  # the terminal UI, on a terminal
fantastic_team --headless                       # no screen; the page's web host listens on its recorded or a free 127.0.0.1 port
fantastic_team webui --port 8123                # serves the team page on 127.0.0.1:8123
fantastic_team run htop                         # a terminal cell running that command
fantastic_team send '<item json>'               # one call into the team running here
fantastic_team | cat                            # the guide (no words, no terminal), nothing starts
```

`run …`, `canvas`, `--headless`, `mcp` and `send` are fantastic's words. No command moves an old home: move its folder by hand. The team page and the task registry are agents like any other: the bundles are registered, and an agent comes from a record. `webui [--port N] [--host ADDR]` is the team's own recipe word: it serves the team page (fantastic's canvas page: the kernels and agents lists beside the canvas) and its socket from the binary, headless like `canvas` (the browser is the View), with the same `--port` and `--host`. Without `--port` it keeps the port recorded here, else picks a free one, and it prints `the team page: <url>` when `--port` is given. A recorded `web` boots in every mode, so a plain `--headless` listens on a free 127.0.0.1 port. `webui` and `canvas` together are refused: both mount a socket leg on the web host's one `/{host_id}/ws` route and the second would win, so run one. In a folder whose team already runs, a word that would start one prints `this folder's team already runs (pid N): <page address>` and exits 0; the bare `fantastic_team` and `mcp` join the running team. The team no longer has its own `--dir`, `--port`, `--tui`, `--instructions` or `--resend-instructions`; they are refused as unknown. Ctrl-C to stop.

The `prompt.md` in the team's folder is fantastic's: the lead and the agents it makes name no `system_prompt_file`, so an edit of it changes nothing for them. A directive for the lead is its record's `system_prompt_file`, or a message sent to it: `fantastic_team send '{"target": "lead", "payload": {"type": "send", "client_id": "cli", "text": "..."}}'`.

`fantastic_team | cat` prints fantastic's readme followed by [docs/ai-readme.md](docs/ai-readme.md), the same guide for AI agents.

## Observe

- **Each task.** `list` and `get` on `tasks` show its holder and every change of holder, its state, and its last report with its time and the token counts (`usage`) the report gave.
- **Usage per model and per agent, on demand.** The provider counts it, and its `usage` verb gives the report: the item `{"target": "provider", "payload": {"type": "usage"}}` (the provider's id; no new verb). Send it with the `send` tool of an MCP session (`fantastic_team mcp`): the report arrives there as the notification `notifications/settle`. `fantastic_team send` with the same item prints only that the call was accepted, never the report. In the report `by_model` has each model's requests and tokens (input, cache write, cache read, output) with `cost_usd` from the record's `prices` map or `unpriced: true`; `by_agent` the same per calling chat id (kept after the chat is deleted); the top level is the team total. The e2e `cli/usage_report` checks it against a scripted run.
- **The web UI** with `webui --port`, or fantastic's terminal UI.

## The app

`app/` holds the desktop app: the crate that builds `fantastic_team_app`, a launcher that runs the team's kernel in its own process and serves the team page on port 8765, or a free one when that is taken (the team always lives in a canvas: the first team is a canvas with one team in it), and beside it `app/tauri.conf.json`, the packaging for a desktop window (macOS, Windows, Linux); the window loads the web UI on `127.0.0.1` only. `scripts/app.sh` and `scripts/bundle.sh` build the app and its unsigned installers on each OS; every installer ships both the app and the headless `fantastic_team` CLI. With `--port`, a port another program holds ends the app with the reason. The window and the packed app have been run on macOS; Linux and Windows are left. Build steps, controls and the signing notes are in [app/README.md](app/README.md).

## Security model

- Secrets live only in fantastic's credential store (your OS keychain, or an env / file backend in a container). An agent reads a secret when it uses it and never returns, logs or stores it. The `github` agent has tests that check no secret appears in any reply, error, event, store row, record or log file (`tests_secrets.rs` and `tests_git.rs` in its crate).
- Workers run commands through an exec agent the team configures (`crates/team/src/worker_exec.rs`): HOME is a sandbox folder in the team (no forge login, no git credential helper, no SSH keys), the environment is a fixed list of names (no token, no key, no SSH agent). It is not an OS sandbox: a worker runs as your user, so run the team as a separate user or in a container to keep it away from files your user can read (`~/.ssh`, the login keychain).
- A lead or a project lead may also make a terminal, an exec agent under itself (`create` on `bundles` with `bundle: exec_bridge.tools`), for a program that needs your own environment: its login shell starts in the work folder and inherits every variable the team was started with, keys included. It is listed under the lead in the team page: open it to see what the lead does there, and type into the same shell. Workers cannot make one. To keep the leads from it, take `exec_bridge.tools` out of `rules.create` on the `bundles` record (`update_agent`).
- Workers hold no credentials. Delivering (pushing a branch, opening a pull request, posting a comment) goes through a connector that owns the credentials and the rules.
- Delivery agents enforce the rules themselves: no pushes to the default branch, no force-pushes, pull requests as drafts, an allowlist of repositories.
- You review. The shipped main lead holds the connector's `merge`: it merges an open pull request into the default branch, names the state of its checks and reads no review. No agent it creates holds `merge`. To let nothing in without your approval, require it in GitHub's branch protection, or take `merge` out of the lead's `github` line.

## The lead

A team is run by **the lead**: an AI agent, an ordinary record, that works from a directive. It creates worker agents when there is work, gives each a task, checks on them, and deletes workers when no task waits. Its model and directive come from records; no provider or model is named in the code.

The lead takes the tools the work needs, with or without a repository or an issue:

- **Files in the work folder, no repository.** Name the folder and what you want of it. The workers read and write the files through `worker_files` and run commands through `worker_exec`; no github connector, no branch and no pull request is part of it. The result is verified in the files.
- **A repository.** Its clone gets a github connector, made by the lead, and the work goes through worktrees, branches and draft pull requests. A repo with no clone in the work folder gets one from the lead by a command of the worker's exec when its remote needs no key (`git clone`); a new project gets `git init` and a first commit by the author you name; the worktrees sit beside the clones. A remote that needs a key is yours to clone, and a repository that is not on GitHub yet is yours to make there: the lead asks for it.
- **Issues of the tracker.** `pull` takes them into the task list.

Work that came with no issue the lead adds to the task list itself (`add` on `tasks`: its `source` is one line in your words, the lead holds it, its parts go under it). So it shows in the Tasks view, comes back after a restart, and is what the cadencer's check and the wakes after a restart are about; it is done when its entry is `done` with its `report`. The cadencer asks only while it is on: the lead reads its `status` when it takes new work and switches it on when it is off.

## Load and progress

**Quiet mode and the heartbeat.** In quiet mode a lead gets only what changed. So that a driver with idle members and queued work does not sleep, a
quiet lead that got no digest for three beats in a row, while a direct member is
idle (no task in hand) and tasks are queued, gets one line:
`heartbeat: N idle, M queued`. A regular digest restarts the count. A cadencer's scope is
its position: its parent's subtree, every lead in it, and its own `cadence`,
`quiet` and `enabled` (changed live by `set`) apply to that whole scope. A cadencer you make
under a sub-lead gives it other settings: the outer one then skips that subtree (the
nearest cadencer wins) and still shows the sub-lead as one rollup line.

**The check.** On every beat the cadencer asks each lead that runs no pass: is everything that was
pending completed, by you and by your workers.

The first run seeds the cadencer under the lead, on by default, with `delete_lock` on its record: a delete is refused until `update_agent` clears the lock, and its settings change as before. It works with or without a bundles registry. A cadencer record with `enabled: false` is switched off. The
team page has a "Digests (cadencer)" switch in its header that calls `set
{enabled}`; the state is kept in the cadencer's record and shown again after a restart.
With a `bundles:` section the digest tree is the created tree of its scope (read from the
root's `reflect` and the task registry its `task_registry_id` names): each lead gets a digest of its own children, with the
heartbeat. Without `bundles:` it beats on the tree a `tick` gives it. For the digests the
cadencer's record holds `send` and `status` on the lead's tree; the `inquiry_from` of a lead's `status` tells it an inquiry is open on that lead.

The cadencer's `status` carries the team's load as plain counts: workers busy
and idle (per group and in all), tasks held, in review, done, blocked
and queued. The code gives only these numbers. It has no mode, no total and no bar.
The group's driver AI reads them in its digest, one plain `load:` line, and
decides what to show: progress against a fixed list, or load alone when work
keeps arriving. With no AI in a group, the raw numbers are all that is shown.
Tasks waiting on CI are not counted (that needs a GitHub poll). Lanes in use are
not reported: the pinned fantastic does not expose them.

## Scheduled jobs

A job runs by the clock when a condition holds: "every night at 03:00, when unit coverage is below 95%, a coder writes the missing tests". The condition is a command. No model runs unless the command prints a line.

A job is three things that exist already: a scheduler under the lead (the clock and the record of its fires), a task in `tasks` (its state now and the report of its last run) and the message the lead gets. Set it up on a running team with four calls; the ids are yours, but name the scheduler `scheduler_…` so that the page shows its buttons. Each `fantastic_team send` below prints only that the call was accepted: to see its answer or its refusal, make the call with the `send` tool of an MCP session (`fantastic_team mcp`), where it arrives as the notification `notifications/settle`.

1. The check is a program of yours in the work folder, here `checks/coverage_below.sh`. It prints one line when the job should run and nothing otherwise. Any printed line counts as a yes, an error line too, so it keeps its own errors quiet. It is also the place for "only when something changed" and "not while the work is open": print only when the default branch moved since the commit it last reported, and the job's branch is not on the remote.
2. The job's scheduler, under the lead, with its two lines (the message to the lead, the command on the worker's exec):
   ```sh
   fantastic_team send '{"target": "kernel_state", "payload": {"type": "create_agent", "id": "scheduler_coverage", "parent_id": "lead", "handler_module": "scheduler.tools", "can": {"lead": {"call": ["send"]}, "worker_exec": {"call": ["run"]}}}}'
   ```
3. The job's task, idle state `done`:
   ```sh
   fantastic_team send '{"target": "tasks", "payload": {"type": "add", "id": "scheduler_coverage", "source": "schedule:scheduler_coverage", "holder": "lead", "status": "done"}}'
   ```
4. The schedule. The message carries the steps of a run, because the lead's card knows nothing of jobs:
   ```sh
   fantastic_team send '{"target": "scheduler_coverage", "payload": {"type": "schedule", "target": "lead", "at": "03:00", "tz": "UTC", "payload": {"type": "send", "client_id": "scheduler_coverage", "text": "[job coverage] Unit coverage is below 95%. First call `pause` on `scheduler_coverage`. Set the task `scheduler_coverage` running. One worker writes the missing unit tests on branch `team/job-coverage`; open a draft pull request. Then `report` the result on the task, set it `done` (or `failed`), and call `resume` on `scheduler_coverage` as your very last call."}, "only_if": {"target": "worker_exec", "payload": {"type": "run", "command": "checks/coverage_below.sh", "args": ["95"]}}}}'
   ```

What happens:

- 03:00, the check prints nothing: no message, no model call.
- 03:00, the check prints a line: the lead gets the message and runs it as a task. A run ends at the draft pull request; you review and merge it.
- The team was down over 03:00: one check when it starts.
- A job that is due while its last run still works is skipped. While the check or the message of a slot has not settled, the next slot sends nothing. The same while the lead has not read the job's last message (a long step, a pause): it finds one message, not one per slot. For the run itself the lead holds the lock: `pause` on the job's scheduler is its first call and `resume` its last, and a paused scheduler checks nothing. A run that dies before its `resume` leaves the job paused (`paused: true` in the scheduler's `reflect`) until you or the lead resume it: `fantastic_team send '{"target": "scheduler_coverage", "payload": {"type": "resume"}}'`.
- A check that is refused or fails (the scheduler has no `run` line, the program is missing) fires nothing and is written to the scheduler's history; its view shows `last: ERROR …`.

See and stop a job:

- **In the page**: open the job's scheduler. Its view lists each schedule with its next run, its run count and its last result, and has `Pause` or `Resume` and `Delete` on it. `Delete` asks before it removes the schedule. The page reaches the schedulers under a lead whose id starts with `scheduler_` (the ids the registry gives; the lead's own check-in scheduler is one of them, and the buttons work on it the same way).
- **By calls** (target `scheduler_coverage`, the schedule's id from `list`): `{"type": "list"}`, `{"type": "history"}`, `{"type": "pause", "schedule_id": "sch_…"}`, `{"type": "resume", "schedule_id": "sch_…"}`, `{"type": "tick_now", "schedule_id": "sch_…"}` (fires now, without the check), `{"type": "unschedule", "schedule_id": "sch_…"}`. The whole job goes with `{"target": "kernel_state", "payload": {"type": "delete_agent", "id": "scheduler_coverage"}}`.
- **By telling the lead**, which reaches the schedulers under it.

Your pause is the schedule's (`pause` with its `schedule_id`, the page's button); the lead's lock is the scheduler's (`pause` with no id). The lead's `resume` does not lift yours.

## Any model, any mix

Workers are fantastic AI agents: Anthropic models over the API with your own key, or local models (vLLM, llama.cpp) on your own GPU.

## Delivery: optional, pluggable

Results can stay as files in the team's folder. When work belongs somewhere else, a connector takes it there:

- **git**: a branch in your clone, with its commits; a remote that is not GitHub is yours to push to.
- **GitHub** (optional): as a GitHub App you register yourself. Draft pull requests, issue comments, labels, and the tracker the task registry pulls its tasks from. Register with your own app; the private key stays in your credential store.

## Keep a copy

No verb exports or imports an agent or a team. The team's state is its `.fantastic/` folder: the records, `memory.db` and `kernel_memory.db`. To keep a copy, stop the team and copy the whole folder.

## Tests and CI

Unit tests: `cargo test --workspace`. Also `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, and the shell tests `sh tests/new_task.sh`, `sh tests/repro_scripts.sh`, `sh tests/app_scripts.sh`, `sh tests/coverage_check.sh`. None of them needs a network or a key.

End to end (e2e/README.md): a Rust crate on fantastic's own e2e harness (`fantastic-e2e`, a dependency: its launcher, lanes and probe process), the team binary as the kernel under test. Three tiers:

| costs | what answers | status |
| --- | --- | --- |
| `free` | a scripted model (`e2e/src/scripted.rs`) and a fake forge (`e2e/src/forge.rs`) | built |
| `turns` | a real model through the `anthropic` plug (`BACKEND=anthropic`), by hand | built |
| `gpu` | a real model (`BACKEND=vllm`, `anthropic` or `openai`), by hand | built |

- `cargo run --manifest-path e2e/Cargo.toml -- --free --no-model`: every free test. No network, no key; the launcher builds the binary with cargo.
- `BACKEND=anthropic cargo run --manifest-path e2e/Cargo.toml -- --group turns`: the turns tests, with a real model, by hand. Never in CI.
- `BACKEND=vllm cargo run --manifest-path e2e/Cargo.toml -- --group gpu_cli`: the five cli scenarios on a real model, by hand (the `gpu_cli_ssh` twins too). Never in CI. See `e2e/README.md`.

CI is manual: `.github/workflows/ci.yml` runs only on `workflow_dispatch`. `gh workflow run ci.yml` runs the unit tests on Linux, macOS and Windows; `gh workflow run ci.yml -f os=linux` runs them on Linux only (`os` picks the OS set of every job, full runs included). `gh workflow run ci.yml -f e2e=true` is the full run (release builds, the reproducible-build check and the model-free e2e), for a finished milestone or a release. `-f cleanup=true` also saves the build caches at the end of each job (off by default; run it on main to refresh the caches).

## What is in this repo

| Part | What it is |
|---|---|
| `fantastic_team` | The program: fantastic's command line (its terminal-shell library) plus the agents below. Its flags are fantastic's. |
| the lead | An AI agent, an ordinary record. |
| `tasks` (`task_registry.tools`) | The team's one tasks agent: every task, its holder and its source, pulled from the tracker (`pull`) and moved by the leads (`add`, `assign`, `status`, `report`, `list`, `get`). Its own html view is the Board page. |
| connectors | `github` (optional, `team_github.tools`: the tracker, and the push and fetch of its repos). A record, with its directive. |
| cadencer | Sends each group's AI driver a digest of its workers, and reports the load counts in `status`. |
| views | The task registry, the cadencer, the github connector and the bundles registry each draw their own view: the agent's renderer, which the page mounts and which calls only its own agent's verbs. No view shows a secret. |
| `app/` (`fantastic-team-app`) | The launcher `fantastic_team_app` for the desktop app. See The app. |
| `crates/team/src/new_team.rs` | The team's fixed ids (the lead, the bundles registry, the GitHub connector, the task registry, the worker's tools; the blueprint `crates/team/blueprint.yaml` declares them). The bundles are `crates/team/bundles/`, embedded by `crates/team/src/bundles.rs`. |

## Updating fantastic

fantastic is a pinned git dependency. `scripts/update-fantastic.sh` moves all fantastic crates to the newest commit of `main` and runs the build and tests. Then commit the lock file. `.cargo/config.toml` sets `registry.global-min-publish-age` to 14 days (fantastic#661): a version is resolved only once it has been published that long. To test an unreleased local fantastic checkout, add the lines of `.cargo/config.toml.example` to `.cargo/config.toml`; never commit them.

## Status

Being built by fantastic's own workers, from exact tasks. Progress: the [project board](https://github.com/orgs/aisixteen/projects/2) and the [issues](https://github.com/aisixteen/fantastic_team/issues).

License: AGPL-3.0-or-later, like fantastic.

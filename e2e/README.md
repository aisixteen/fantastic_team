# e2e for the team binary

A Rust crate on fantastic's own e2e harness, `fantastic-e2e` (a git dependency on the same
fantastic commit as the team's crates, `scripts/update-fantastic.sh` moves both): its launcher
(lanes, hard stops, `runs/<stamp>/`, `SUMMARY.txt`), its probe process and verdict line, its MCP
session on a running kernel's channel and its loopback HTTP transport. Nothing of it is copied.

```
cargo run --manifest-path e2e/Cargo.toml -- --free --no-model --lanes 999    every free test; no network, no key
cargo run --manifest-path e2e/Cargo.toml -- --free --no-model --group cli    one group
cargo run --manifest-path e2e/Cargo.toml -- --free --no-model --id single_lead --group cli_ssh
cargo run --manifest-path e2e/Cargo.toml -- --list
cargo run --manifest-path e2e/Cargo.toml -- probe e2e/tests/cli/single_lead   one probe, in this process
```

The launcher builds the team binary (and the app shell beside it) once per run
(`Kernel::Product`), then runs each picked test's `probe.rs` as a child process. A test is a folder
`e2e/tests/<group>/<id>/`: `test.yaml` (base's keys `id`, `group`, `title`, `runner: probe.rs`,
`runtimes: [rust]`, `costs`, `hard_stop_minutes`, `muted`, `exclusive`; the team's `timeout`,
`plug`, `setup`), a plug's input (`script.json` for the scripted plug) and `probe.rs`.
`build.rs` registers every `probe.rs` (base's `probe_registry::write`).

## Running at once

Base's launcher starts every free test at once (`--lanes` bounds the model tests only), so each
test keeps to its own:

- ports: every kernel, plug, forge and web UI port is a free one chosen at run time (`127.0.0.1:0`
  or base's `host::free_port`); `E2E_WEBUI=1` serves each team's web UI on a port of its own and
  prints its URL (`WEBUI <test> http://127.0.0.1:<port>/`).
- folders: the run folder `runs/<stamp>/<group>/<id>` (a second one of the same name gets `.2`),
  the team's `HOME` in it, its `TMPDIR` and the probe's scratch folders beside it
  (`<id>.tmp/`). The team's `XDG_RUNTIME_DIR` names the channel folder this harness reads.
- the box of the ssh twins: one image build for the runs that start together (a lock in the
  temp folder, named by the image's tag), then a container of its own per run
  (`e2e-remote-<pid>-<random>`) whose sshd podman publishes on a free 127.0.0.1 port.

A test that needs something only one can hold (the one display, the one shared model server)
sets `exclusive: true` in its `test.yaml`: it runs after the others, alone.

## In a container

`e2e/in-container.sh` starts the built program in a rootless podman container
(aisixteen/fantastic#1286), so a test, and a model that drives one, sees neither this machine's
home folder, nor its other files, nor the sources of the tests. It needs Linux, an ordinary user
and podman 4 or later. It builds and downloads nothing, so build first. The free tests:

```
cargo build --manifest-path e2e/Cargo.toml --locked
cargo build --locked -p fantastic-team --bin fantastic_team -p fantastic-team-app --bin fantastic_team_app
E2E_ARTIFACTS=target/debug e2e/in-container.sh --free --no-model --lanes 999
```

`E2E_ARTIFACTS` is the folder that holds `fantastic_team` and `fantastic_team_app`; only these two
of its files are mounted. The arguments are the launcher's own and go on as they are, `probe <dir>`
too; a run with a model names its plug in the environment, as under "Tiers". The exit code is the
program's (2: the script refused, and says why). Ctrl-C stops the tests, then the container. The
logs and `SUMMARY.txt` are in `runs/container-<stamp>/<stamp>/`, the only place of this machine
that can be written.

The root is the one of fantastic's own script (its `e2e/README.md`, "In a container", describes
it): this machine's `/usr` and `/opt` read-only, a small `/etc`, `HOME` and `/tmp` in memory. At the
repo's path lies a read-only copy of what the program reads at run time: each test's `test.yaml`,
`script.json` and `bundles/`, `e2e/sampling.json` when there is one, the repo's `README.md` (one test lays
the records it documents), the worker's card and the names of the shipped bundles. It has no `probe.rs`, no test's
README and no `.git`. A probe that starts to read another file needs it added to the script.

With `BACKEND` set a real model plays, and a `script.json` would show it the solution, so the copy
holds none: start the free tests, which read theirs, in a run of their own without `BACKEND`. Name
`BACKEND=anthropic` for the `turns` tests too: without it they still play on anthropic, but the
scripts are in the copy.

Only the variables listed in the script are passed, by name, so a key is on no command line. A
model server has to be reachable from the container, whose `127.0.0.1` is its own: one that listens
only on this machine's loopback is not reached. `CHROME` has to name a file below `/usr` or `/opt`.

Left out:

- `cli_ssh` and `gpu_cli_ssh` start containers themselves: they SKIP ("no podman on this machine").
- `app/window_per_platform` SKIPs: neither the window build nor a display is in the container.
- `E2E_WEBUI` is not passed: its pages would be on the container's own `127.0.0.1`.

Run these outside of it. `--rerun-changed` needs `.git`, so it runs outside too.

## What is the team's own (`src/`)

- `scripted.rs`: the scripted Messages plug with LANES (a script per agent, `after` holds,
  `{{minted:N}}`, `{{parent}}`, message turns that a wake by the lane's own calls' replies alone
  does not play), on base's loopback transport. A team notice, a
  context rebuild and a finished lane's late wake are answered `done` outside the script; a lead's
  own check-in tick wakes its lane when the lane's next turn is ready (grant model v9, everything
  async: a `send`'s ack gives the sender no pass, a report or a check-in does).
- `forge.rs`: a fake GitHub (its API, merges, check runs) and git over smart HTTP (`git
  http-backend`), the minted installation token only; a second repo (`acme/gadgets`, no issue)
  once a probe makes its bare repo, for a second github connector (team #414).
- `team.rs`: the team binary as fantastic's CLI in a run folder, started on exactly the shipped
  tree (its own first-run seed), every call through the kernel's MCP channel as the `mcp` leg
  (its lines are the shipped team blueprint's `web_mcp.tools` entry). An agent's record
  is its own `reflect` over its file on disk; the list of agents is the root's id index.
- `setup.rs`: a test's case set up by calls after the start, as a person does (`setup:` in
  `test.yaml` names the steps): the provider and its store, key refs, the forge's clone, a cadencer, the lead's provider and lines, a tree a test lays out. No record file is written.
- `cli.rs`, `scenarios.rs`, `folds.rs`: the fixture repo, the five cli scenarios defined once (the
  scripted and the real-model twins share them), the three atomic folds.
- `remote.rs`, `ssh.rs`: the box of the ssh twins, a CLEAN Podman container reached over ssh
  (sshd, git and python3, the fixture's toolchain; no fantastic, no team, no agent, no key; its
  image is built once, its tag a hash of its own files). Every agent and model call runs on the
  host; a worker whose workspace is the box runs each command there with `ssh -F <config> box
  '<command>'` through its host exec agent and brings the result back (the output in the reply,
  its commits pushed to the test's git server from the box). The shared checks: both sides'
  commits on the git server, the fixture solved there, no exec job left on the host, nothing left
  running on the box, no fantastic and no model key on the box. Without podman an ssh twin is a
  SKIP.
- `real.rs`, `gpu.rs`: the real-model plugs (base's `vllm`, `anthropic` and `openai` records; nothing between the team and the model; a request cap) and the real-model twins' waits
  and report.

## Tiers

| costs | what answers | runs |
| --- | --- | --- |
| `free` | the scripted plug and the fake forge | `--free --no-model`, CI |
| `gpu` | a real model: `BACKEND=vllm` (`VLLM_ENDPOINT`, `FANTASTIC_AI_MODEL`, `VLLM_KV_SLOTS`, `VLLM_KV_OVERFLOW`), `BACKEND=anthropic` (`ANTHROPIC_ENDPOINT`, `ANTHROPIC_API_KEY`, `FANTASTIC_AI_MODEL`), `BACKEND=openai` (`OPENAI_ENDPOINT`, `FANTASTIC_AI_MODEL`, `OPENAI_API_KEY`) | by hand only |
| `turns` | a real model: anthropic by default, or the `BACKEND` the run names (a test with `only_backend: anthropic` stays on it) | by hand only |

The key of a `vllm` or `openai` plug is optional: with `VLLM_API_KEY` (vllm) or `OPENAI_API_KEY`
(openai) set, its value reaches the team as `E2E_MODEL_KEY`, the provider gets a key store under it
and `credentials` on a ref to that variable (provider shape `vllm_keyed`, `openai_keyed`); unset or
empty, the server is reached keyless and the provider names no `credentials` (base's `openai` plug
requires its key). Every plug is base's: `MAX_TOKENS`, `CALL_FORM`, and the sampling knobs of
`e2e/sampling.json` (gitignored; vllm its runner knobs, openai `temperature` and `top_p`), as base's
suite reads them.
An openai run:

```
BACKEND=openai OPENAI_ENDPOINT=http://127.0.0.1:8080/v1 OPENAI_API_KEY=… FANTASTIC_AI_MODEL=<served model> \
  cargo run --manifest-path e2e/Cargo.toml -- probe e2e/tests/gpu_cli/single_lead
```

`E2E_MAX_REQUESTS` caps a real model's requests, as the provider's own `usage` counts them (60 on
anthropic, 200 else); past it the team is stopped. `cost.json` (tokens, requests, the model, a USD
estimate with `E2E_PRICE_IN_PER_MTOK` and `E2E_PRICE_OUT_PER_MTOK`) is written in the run folder;
it holds no key. `E2E_WORKER_MODEL` names the workers' model.

A run with a model ends with one table of what each test used, and with `--budget TEST/RUN` (tokens,
as `3M/20M`) it ends itself: past the budget, or when the lead reads too little from the provider's
cache. A request right after a fold does not count, so a test that folds needs no mark. Both are the
base launcher's (its `e2e/README.md`).

## The web wave

The `app` group drives the app shell (`fantastic_team_app`, built beside the team binary; a Skip
without it): `app/shell_serves_the_page` (no window: the kernel in the app's own process, the page
address printed once the page answers) and `app/window_per_platform` (the
packaged window, the kernel in the app's own process; a Skip without `E2E_APP_TAURI_BIN` and, on Linux, a display and xdotool; on macOS it uses the system's `osascript`). The team page in a
real Chrome: `web/team_page_draws_its_views` (the page and its lists), `web/lead_create_shows_in_chat` (a click
test: the lead's create in its chat), `web/lead_rewind_keeps_the_team` ("back to here" on a message of the lead's chat, its worker kept),
`web/files_open_and_follow_disk` (the folder's files opened by a click and following the disk),
`web/lead_answer_opens_files` (the files the lead's answer names opened from its chat, fantastic #1374), and the `ui` group, the four team views used (`tasks_view_counts_and_detail`,
`tool_views_real_data`, `seeded_page_opens_agents`, `worker_view_opens`), the team's four views after a lost connection,
dropped events and a switch to another agent and back (`team_views_resume`), and the terminal a lead made (`lead_terminal_opens`). They share `src/page.rs` (Chrome on the
page, reads of a team view's own markup) over base's UI layer. Base's launcher caps browser tests by its own
`CHROME_GROUPS`; `web` and `ui` are not in it and take ordinary lanes (nine tests, under the Chrome lane ceiling).

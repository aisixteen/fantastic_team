# Fantastic Team app packaging

`app/tauri.conf.json` packages the Fantastic Team UI as a desktop app for
macOS, Windows and Linux. The window loads the local web UI on
`127.0.0.1` only; no frontend is bundled.

## The home screen

The dispatcher is the team's main view: a sidebar with the team's groups, and
in each group the workers on one level with their subagents. It is planned at
start (agent `dispatcher`, under the root) and placed on the canvas by the
first start only.

- Each worker is a row with its state (`busy`, `idle`, `stalled N min`,
  `done`, `paused`, from the tasks it holds in the task registry), the minutes on
  the task (`2m`, from `Row.minutes`) and its current task. Workers and subagents sit in one
  flat list per group: workers in normal weight with ● (busy) or ○, subagents
  smaller and muted with ◇.
- Each worker has a `subagents (N)` expander. It starts collapsed. Expanding
  one shows only that worker's subagents (its kernel agents), with the tool
  or kind and the last status. The expansion is held in the page and
  remembered in this browser per worker; it is not stored on the server.
- A click on a worker or a subagent opens that agent as a full-screen chat.
  The chat targets that agent alone and streams it live: it loads the
  history (the newest rows, oldest first), sends a message (shown at once as
  pending, then as sent; an error is shown on the error line and the message
  is removed), stops the turn, and draws the answer's text parts as they
  stream, until `done` re-enables Send. It also draws reasoning (`thinking`)
  parts as a collapsed "thought for Ns" block, one tool block per call
  (`status` tool_calling: `verb(target)`, pending, then the reply), a stats
  line in the header (tok/s, prompt against the context window, `~` for an
  estimate), and the `user` agent's open `inquiries` for that agent as cards
  (Yes/No, one button per option, checkboxes, or a text box; the answer is
  `answer_inquiry`). A paperclip attaches a text file (up to 200000 bytes) that
  travels as text inside the same `send` (`[attached: NAME]` and the content; no
  new field). On open, `status` rebuilds a turn still running. Back leaves the
  chat and unwatches it. Inline agent views are not in this slice (see Remaining).
- A worker row also shows the minutes since its task last moved (`2m`) and the
  number of its pull request (`PR #12`), when known.
- Back returns to the sidebar, restoring its scroll position and which
  workers were expanded.
- On a phone (430px wide and under) the sidebar stacks above the content.

**Controls.** Each worker row has Start, Pause, Stop, Hand task and Remove
buttons, and each group has an Add worker form (id and template). A button sends
`control {node, action, confirm}` to the dispatcher. The dispatcher accepts only
`start`, `pause`, `stop`, `hand_task`, `add_worker` and `remove_worker`; any other
action is refused and nothing is sent. Stop and Remove ask for confirmation first:
the team's question is shown in a dialog, and a no sends nothing. A refusal by the
node, or no reply from it, is shown as an error on the page, never as sent. The
sidebar reloads after each control. Subagents have no buttons.

- `hand_task {node: worker, task}` sends the worker `task <task>`; an empty task is
  refused.
- `add_worker {node: group, id, template}` makes the worker (its memory in the store the tier names)
  from the tier `template` of the bundles registry's record (`tiers`), under the dispatcher (which steers its own child), and lists the worker in the group, in the dispatcher's `groups`.
- `remove_worker {node: worker}` deletes the worker and its memory store and drops
  it from its group.

The dispatcher's record holds a create line on itself for this (grant model v9: the
lines are records, nothing is granted at a start).

The load numbers (#127) reach the sidebar in its reply. A group with no AI
driver shows its raw counts under its title (`busy N · idle N · stalled N`); a
group with a driver shows nothing here, since its AI writes the summary.
The team load {tasks, done_last_hour} is drawn as a footer row under the tree:
`tasks: held N · in review N · done N · blocked N · queued N · done last hour N`.
It is left out when the cadencer gave no load. When the cadencer answers, the footer
also shows the cost per hour: ` · digests N B/h`. Above the footer a
`waiting for you: N PRs · N stalled` line shows the PRs in review and the stalled
workers; stalled worker rows are marked.

The page talks to the dispatcher through fantastic's html connector
(`fantastic.send('dispatcher', …)`), with its `control` verb. The sidebar's Team section lists the task registry, the github connector and the dispatcher (`services`); opening the registry mounts its own html view, opening another shows a text-only view of it in the right pane, refreshed every five seconds. The github view never shows a token or a key, and the TUI shows these agents in its generic panel.
Served on a port, the page gets the same two calls from a small
shim over the team's `web_ws` leg (`team_ws`). Without
that connection it says so on one line instead of failing.

The chat talks to the agent itself, with the verbs and events fantastic's chat
cell uses: `history`, `send {text, client_id}`, `stop`, and `watch` for the
part events (`part_start`, `part_delta`, `part_end`, `part_abort`) and `done`
of this page's client. Only text parts are drawn. The page's principal is the
`web_ws` leg `team_ws`; it may use those five verbs on each worker of a group and
on their subagents: its own record holds one line on the lead's tree (every chat the
lead spawns is in it), and no `*` is granted.

## Build locally

The launcher (the crate in `app/`, binary `fantastic_team_app`) starts the
headless `fantastic_team` binary for you and waits until its web UI answers:

- `fantastic_team_app` starts `fantastic_team webui --port 8765` (the port the
  packaged window loads) and prints `web UI at http://127.0.0.1:8765/`.
- `--port <n>` picks another port (1-65535; the window still loads 8765).
- `--binary <path>` runs a specific headless binary. Without it the launcher
  runs the `fantastic_team` beside its own executable when there is one (the
  packaged app carries it there), else the one on `PATH`.
- `--dir <path>` passes `--dir` to the headless binary.
- `--attach <url>` attaches to a web UI already running on `127.0.0.1`,
  `localhost` or `[::1]` and starts nothing. A URL with user info, a query or a
  fragment is refused (the error does not repeat it).
- `--tunnel HOST[:REMOTE_PORT]` (remote port 8765 by default) attaches to a team
  on another machine over your own `ssh -N -o ExitOnForwardFailure=yes -L
  127.0.0.1:<free>:127.0.0.1:<remote> HOST`. HOST is `[A-Za-z0-9._@-]+` and
  never starts with `-`. `--ssh <path>` names another ssh program. The keys stay
  in your ssh-agent: the app passes no key and never sees one. Stopping the app
  stops the tunnel.

Ctrl-C stops the child. If the child exits before its web UI answers, the
launcher prints the exit status and exits with code 1.

**The window.** `cargo run -p fantastic-team-app --features tauri -- <flags>`
builds the launcher with the Tauri window (tauri 2.12.1, tauri-build 2.7.1,
built like `aisixteen/fantastic` `src/app`; needs Rust 1.90 or newer and, on
Linux, the webkit2gtk 4.1 and gtk3 dev packages). The flags are the same.
After the web UI answers, one window ("Fantastic Team", 1280x800) opens on the
launcher's `web_url` (the started port, or the `--attach` URL); it never opens
a URL that is not plain http on loopback. Closing the window stops the child;
a child that exits first ends the app with code 1. The build step reads
`app/tauri.conf.json` and writes its capability schemas to
`app/gen/` (ignored by git). The `tauri` feature is off by
default: the plain build and `cargo test --workspace` stay tauri-free, and
the window spec (URL, title, size) is tested there without Tauri.

## Package it (macOS, Windows, Linux)

Built the way `aisixteen/fantastic` builds its app (`scripts/build/app.sh`, then
`cargo tauri bundle --no-sign --no-binary-patching`, as its `installers.yml`
does): a plain cargo build, then the Tauri CLI packs the binaries already built.
The crate's `Cargo.toml` sits beside `tauri.conf.json` in `app/` because the
Tauri CLI reads the crate from the folder that holds the config.

1. `sh scripts/app.sh [--target <triple>]` builds the headless
   `fantastic_team` and stages it as the app's sidecar
   (`app/binaries/fantastic_team-<triple>[.exe]`, ignored by git), then builds
   `fantastic_team_app` with `--features tauri,tauri/custom-protocol`. It writes
   `dist/fantastic_team_app-<triple>.tar` with both binaries. The target is the
   host's unless given.
2. `sh scripts/bundle.sh [--target <triple>]` needs the Tauri CLI
   (`cargo install tauri-cli --version 2.12.1 --locked`) and runs `cargo tauri
   bundle --no-sign` in `app/`, merging `app/tauri.bundle.json` (the sidecar as
   `bundle.externalBin`) and the version. Each OS bundles on itself:

   | Target | Bundles | In `dist/installers/` | In `dist/to-sign/` |
   |---|---|---|---|
   | `aarch64-apple-darwin`, `x86_64-apple-darwin` | app, dmg | `fantastic_team_app-<triple>.dmg` | the `.app`, as a tar |
   | `x86_64-pc-windows-msvc` | msi, nsis | `fantastic_team_app-<triple>.msi`, `fantastic_team_app-<triple>-setup.exe` | the two `.exe` files, as a tar |
   | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` | deb | `fantastic_team_app-<triple>.deb` | none |

   `dist/installers/` also gets `SHA256SUMS`, `MD5SUMS` and `RELEASE-INFO.txt`
   (`scripts/checksums.sh`). No AppImage (#209); the Flatpak is fantastic#82,
   parked.

The version is the workspace version in `Cargo.toml` (`TEAM_VERSION` overrides
it). The installed app carries `fantastic_team` beside `fantastic_team_app`:
in `Fantastic Team.app/Contents/MacOS/`, in the Windows install folder, and in
`/usr/bin/` from the .deb.

CI does the same by hand, unsigned: `gh workflow run installers.yml --ref
<branch> [-f os=macos|windows|linux]` keeps `installer-<triple>` and
`to-sign-<triple>` for 7 days. `tests/app_scripts.sh` checks the two scripts
with a fake cargo; `crates/team/tests/app_packaging.rs` and
`crates/team/tests/installers_workflow.rs` check the config and the workflow.

## Signing and notarization (maintainer only)

Signing runs on the maintainer's laptop only. Nothing in this repository
stores an identity, team id, certificate, thumbprint or password.

- macOS: set the signing identity and notarization credentials in the
  maintainer's shell environment at build time, then build the dmg. The
  identifier is `com.aisixteen.team`.
- Windows: sign the msi/exe with the maintainer's code-signing certificate
  from the local certificate store.
- Linux: packages are unsigned by default; the maintainer adds a detached
  signature when publishing.

The scripts and `installers.yml` leave everything unsigned: `dist/to-sign/` holds what is
signed before an installer is made (macOS: the `.app`; Windows: the two `.exe` files).

Never commit these values. `crates/team/tests/app_packaging.rs` guards against committed signing data.

## Remaining

Not in this slice:

- Sidebar, what is left (#122): inline agent views inside a chat (TBD per the
  issue, out of scope); per-worker expander
  persistence across restarts on the server side (today it is per browser).
- Chat, what is left (#37): an attachment is a text file only (no images or
  binary). A turn replayed from `status` shows the text so far as one bubble and
  the rest of that part's stream is not drawn until the next part. Grants reach
  only the workers in the dispatcher's `groups` and their subagents, as of the start; an
  agent made later is granted at the next start. No real browser check of the
  chat, and no live-canvas test. The page is two empty columns for now (#216); the
  chat handlers went with the old page.
- Row status: the row carries `minutes` from the task registry's `list` (the
  task the worker holds); a pull request number has no source on a task.
- No window run in CI (it needs a display and webkit). CI builds the app with
  `--features tauri` (the `tauri` job); the window has not been run yet
  (unverified). App end-to-end test per platform
  still open (below).
- Dispatcher, what is left (#29, #36): teams on other machines through the
  relay (#47, #49); connections and waiting-for-you panels from real data;
  start, pause and stop for a group or the whole team (the page controls one
  worker at a time); a worker made by add_worker gets the dispatcher's start/pause/stop/hand_task edge only once granted;
  the Tauri window loading the dispatcher instead of the
  canvas; the in-process kernel (#87); a real browser check of the page; a
  test that runs the team start with a live canvas page (the place step is
  covered only with a stand-in canvas).
- Mobile.
- Signing and notarization stay on the maintainer's laptop.
- The installers have not been built on any OS yet: `scripts/app.sh`,
  `scripts/bundle.sh` and `installers.yml` are checked with a fake cargo and by
  reading them, not by a real bundle. Each OS needs one run by hand (macOS, Windows,
  Linux), then an install and a launch.
- App end-to-end test (launch, window, quit) on each desktop platform.

# Fantastic Team app packaging

`app/tauri.conf.json` packages the Fantastic Team UI as a desktop app for
macOS, Windows and Linux. The window loads the local web UI on
`127.0.0.1` only; no frontend is bundled.

## The home screen

The window shows the team's web UI: fantastic's own canvas page, served by
`fantastic_team webui` (`kernels | agents | canvas`, with the `fit | col |
spatial` switch). A click on an agent shows it on the right. The task registry,
the cadencer, the github connector and the bundles registry each draw there
through their own renderer, which calls only its own agent (`web_call`). The
team keeps no page of its own.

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

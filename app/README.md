# Fantastic Team app packaging

`app/tauri.conf.json` packages the Fantastic Team UI as a desktop app for
macOS, Windows and Linux. The window loads the local web UI on
`127.0.0.1` only; no frontend is bundled.

## The home screen

The window shows the team's web UI: fantastic's own canvas page, served by
`fantastic_team webui` (`kernels | agents | canvas`, with the `fit | col |
spatial` switch). A click on an agent shows it on the right. The task registry,
the cadencer, the github connector and the bundles registry each draw there
through their own renderer, which calls only its own agent's verbs. The
team keeps no page of its own.

## Build locally

The launcher (the crate in `app/`, binary `fantastic_team_app`) runs the team's
kernel IN ITS OWN PROCESS (the fantastic crates are linked in; there is no
`fantastic_team` subprocess) and serves its page on loopback:

- `fantastic_team_app` seeds the folder when it is fresh, boots its kernel with
  the team's bundles, serves the page on port 8765, or on a free
  port when another program holds that one, and prints `web UI at http://127.0.0.1:8765/<page>/file/index.html?canvas=<id>`
  (the main canvas on the canvas page its web host holds, both found by bundle).
- `--port <n>` picks another port (1-65535).
- `--dir <path>` is the team folder (the current directory without it). In a
  folder whose team already runs it starts nothing: it prints `this folder's
  team already runs (pid N): <page address>` and exits 0. When that folder names
  no page or port, the start is refused with the lock error.

Ctrl-C stops the kernel in its own order and exits 0.

**The packed app on macOS** takes the same flags:
`open -n "Fantastic Team.app" --args --dir <path>`. Without a folder (a double click) it has no
place to work in and ends. For a folder on an external disk macOS asks once whether the app may
open it.

**The window.** `cargo run -p fantastic-team-app --features tauri -- <flags>`
builds the launcher with the Tauri window (tauri 2.12.1, tauri-build 2.7.1,
built like `aisixteen/fantastic` `src/app`; needs Rust 1.90 or newer and, on
Linux, the webkit2gtk 4.1 and gtk3 dev packages). The flags are the same.
After the web UI answers, one window ("Fantastic Team", 1280x800) opens on the
launcher's page URL (the served port); it never opens
a URL that is not plain http on loopback. Closing the window stops the kernel. The build step reads
`app/tauri.conf.json` and writes its capability schemas to
`app/gen/` (ignored by git). The `tauri` feature is off by
default: the plain build and `cargo test --workspace` stay tauri-free, and
the window spec (URL, title, size) is tested there without Tauri.

## The `fantastic_team` command

Two menu items install the app's programs as commands, `fantastic_team` and
`fantastic_team_app`, or remove them: **Install the fantastic_team command** and
**Remove the fantastic_team command**. They are in the application menu on macOS
and in the menu **Command** on Windows and Linux. Nothing is installed before a
person clicks. The answer is shown in the system's own message window, and printed
on the app's output.

| System | Install | Undo it by hand |
|---|---|---|
| macOS | links in `/usr/local/bin` | `sudo rm /usr/local/bin/fantastic_team /usr/local/bin/fantastic_team_app` |
| Linux | links in `~/.local/bin`; when that folder is not on the PATH, the answer has the line to add (no shell file is edited) | `rm ~/.local/bin/fantastic_team ~/.local/bin/fantastic_team_app` |
| Linux, from the .deb | nothing to do: the programs are in `/usr/bin` | remove the package |
| Windows | the app's folder, once, in your own `Path` (`HKCU\Environment`), never the machine's; sign out and in again before a terminal finds the commands | take the folder out of your own `Path` ("Edit environment variables for your account") |

- **A name that is taken** by any other file, folder or link is left alone: the
  answer says what is there, and neither command is installed.
- **No right to write:** the app asks for no password. The answer has the
  `sudo ln -s ...` lines to run.
- **Removing** deletes only links that lead to this app, or this app's folder in
  the `Path`.
- **A moved app (macOS, Linux):** at its start the app looks whether its links
  lead to a place that is gone. The first item then reads **Install the fantastic_team command
  again (the app was moved)**, and a click replaces the dead links.

After that, `fantastic_team` in a folder runs the team of that folder. When it
already runs, `webui`, `canvas`, `--headless` and `run` print its page address and
exit 0; the bare `fantastic_team` opens the running team in the terminal.

## Package it (macOS, Windows, Linux)

Built the way `aisixteen/fantastic` builds its app (`scripts/build/app.sh`, then
`cargo tauri bundle --no-sign --no-binary-patching`, as its `installers.yml`
does): a plain cargo build, then the Tauri CLI packs the binaries already built.
The crate's `Cargo.toml` sits beside `tauri.conf.json` in `app/` because the
Tauri CLI reads the crate from the folder that holds the config.

1. `sh scripts/app.sh [--target <triple>]` builds the headless
   `fantastic_team` CLI and stages it to ship beside the app
   (`app/binaries/fantastic_team-<triple>[.exe]`, ignored by git), then builds
   `fantastic_team_app` with `--features tauri,tauri/custom-protocol`. It writes
   `dist/fantastic_team_app-<triple>.tar` with both binaries. The target is the
   host's unless given.
2. `sh scripts/bundle.sh [--target <triple>]` needs the Tauri CLI
   (`cargo install tauri-cli --version 2.12.1 --locked`) and runs `cargo tauri
   bundle --no-sign` in `app/`, merging `app/tauri.bundle.json` (the CLI as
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
it). Every installer ships both: the app and the headless `fantastic_team` CLI
(the team without a window: `fantastic_team webui`, `--headless`, `mcp`, `send`).
The app never starts the CLI; it runs the kernel in its own process. The CLI sits
beside `fantastic_team_app`: in `Fantastic Team.app/Contents/MacOS/`, in the
Windows install folder, and in `/usr/bin/` from the .deb.

CI does the same by hand, unsigned: `gh workflow run installers.yml --ref
<branch> [-f os=macos|windows|linux]` keeps `installer-<triple>` and
`to-sign-<triple>` for 7 days. `tests/app_scripts.sh` checks the two scripts
with a fake cargo; `crates/team/tests/app_packaging.rs` and
`crates/team/tests/installers_workflow.rs` check the config and the workflow.

## The Xcode project (macOS)

`app/buildconfig/project.yml` is the recipe of an Xcode project, for XcodeGen:

    (cd app/buildconfig && xcodegen)
    open app/buildconfig/FantasticTeam.xcodeproj

Its one target builds the programs with `scripts/app.sh`, puts them in `Fantastic Team.app` and
signs it for this Mac only; a team is chosen in Xcode, under Signing. The recipe is the only file git
keeps there: the project, its settings and all signing files are ignored. The installers need no
Xcode project.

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
  `--features tauri` (the `tauri` job). The window is run by hand: `cargo test -p
  fantastic-team-app --features tauri --test window` opens it on a fresh folder, reads the
  team page from the window, closes the window and checks the kernel stopped, the lock is
  released and the port is closed (run on macOS; Linux needs a display; Windows not run);
  `e2e/tests/app/window_per_platform` drives the built app on Linux and macOS.
- What is left (#29, #36): teams on other machines through the
  relay (#47, #49); connections and waiting-for-you panels from real data.
- Mobile.
- Signing and notarization stay on the maintainer's laptop.
- The app was built, packed and started by hand on macOS (Apple silicon): `Fantastic Team.app`
  opens on a folder given on the command line, and quits clean. Windows and Linux need one such
  run each, with an install and a launch; `installers.yml` has not been run.
- App end-to-end test (launch, window, quit) on Windows; Linux and macOS have it, run by hand.

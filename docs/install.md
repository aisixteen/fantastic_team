# Install: zero to a first team

This guide installs `fantastic_team` from source. It covers what is in the repo on `main` today and nothing else.

## Status

- There are **no releases yet**. Build from source. Releases are tracked in #15 and #251.
- `fantastic` (the kernel) is a **git dependency** on branch `main` (see `Cargo.toml`). `Cargo.lock` pins the commit. There is no separate `fantastic_shift` binary in this repo.
- GitHub auth is configuration: a personal token from `GH_TOKEN`, or your own app by env refs (step 3).

## 1. Prerequisites

- Linux or macOS. CI unit-tests on Linux, macOS and Windows; the run was verified on Linux only.
- `git` and a Rust toolchain with `cargo`.
- `gh` (optional; a worker may run it).

## 2. Build

    git clone https://github.com/aisixteen/fantastic_team
    cd fantastic_team
    sh scripts/build.sh

The binary is `target/release/fantastic_team`. The github connector is in it.

Check it runs:

    ./target/release/fantastic_team | cat

With no words and no terminal on its output it prints fantastic's readme, then the team's, and starts nothing (the command line is fantastic's, unchanged). The team's own first words are listed in step 5. There is no `--version` flag and no `--help`: fantastic refuses an unknown word and prints its usage line.

There is no `--version` flag.

## 2a. Reproducible builds

The build is reproducible in intent (#137): the same commit gives the same bytes on two machines. Not yet proven end to end.

- **Toolchain.** `rust-toolchain.toml` pins the exact Rust version. rustup installs it on first use; CI reads the same pin.
- **Commands.** `sh scripts/build.sh` builds with `--locked` and the environment from `scripts/repro-env.sh`: `SOURCE_DATE_EPOCH` (the last commit's time), `TZ=UTC`, `LC_ALL=C`, and `--remap-path-prefix` for the source tree, cargo's home and rustup's home. The target directory (`CARGO_TARGET_DIR`, or the default `target/`) is remapped to `/target`, so two builds with different target dirs give the same bytes. It prints `built: <path>` for its versioned copy, `fantastic_team-<version>-<target>`.
- **Checksums.** `sh scripts/checksums.sh <dir>` writes `SHA256SUMS`, `MD5SUMS` and `RELEASE-INFO.txt` (commit, toolchain, rustc and cargo, the fantastic commit from `Cargo.lock`).
- **Verify.** `sh scripts/verify.sh <binary>` checks the binary's SHA-256 against its `SHA256SUMS` line. Exit 0 means it matches; 1 means a mismatch or no entry for the name; 2 means a usage or file error. `sh scripts/verify.sh --rebuild <binary>` also rebuilds from this checkout (check out the tag first) and compares the hash.
- **SHA-256 and MD5.** Use SHA-256; it is the checksum to compare. `MD5SUMS` is only there for corruption checks on a mirror. MD5 is not a security check.
- **Signing is laptop-only.** No signing, notarization or key material runs in CI or sits in GitHub. A signature is made by the maintainer on a laptop, after the checksums.
- **CI.** The `repro` job runs with `-f e2e=true`. It builds the same commit twice, in two folders and two target directories, and compares `SHA256SUMS`. It is strict by default: a difference fails the job; `-f strict=false` turns it into a warning.
- **The canvas page.** There is no canvas zip any more: fantastic compiles each file of the page into the binary as it is written, in sorted order, so the page adds no file times. `tests/repro_scripts.sh` checks the build scripts (the locked build, the checksums, `verify.sh`), not the page.

## 3. GitHub auth

Only needed for the GitHub side (pull requests, issue comments, labels). The mode is configuration, set by env refs; nothing pastes or stores a token.

- Personal: export `GH_TOKEN` (a fine-grained token with Contents, Pull requests and Issues read/write, Metadata read). The team's `github_credentials` store (under the lead, beside the connector) reads it at each call; no command is needed. GitHub offers a fine-grained token no permission to read check runs: on a private repository `pr_status` and `merge` work and answer the checks as null. A classic token with the `repo` scope, or an app with Checks: read, reads them.
- App: create and install your own app on GitHub by hand, with these permissions, then set the connector's credential record to `env: {app_id: VAR, private_key: VAR}` (the key variable holds the PEM text or the path of the .pem file):
  - Contents: read and write
  - Pull requests: read and write
  - Issues: read and write
  - Checks: read
  - Metadata: read
  - Actions: read
- `push` and `fetch` take the `path` of a clone or a worktree inside the folder the team was started on (clones live in its `work` folder). The clone's remote `origin` is the https address of a repo on the `github` record's `repos`, with no user or token in it: an ssh address is refused.
- Commits need an author: name it (name and email) in the lead's instructions. The lead writes it into each worktree it opens, so every commit there carries it; without one, a worker's `git commit` finds no identity of its own.
- Unset means local only: the team works with worktrees, branches and commits, and every GitHub verb says so.

Never write a value in a file, a config, or a doc.

## 4. Models and keys

On the first start the lead's own chat asks which provider, address, key and model to use (fantastic's setup); `/setup` opens it again. By records instead: README, "A hosted model on the OpenAI wire".

Keys go in the credential store, never in a file. This repo does not define provider environment variable names, so none are listed here. The GitHub credential comes from env refs as in step 3.

## 5. Minimal config and start

The command line is fantastic's, unchanged: `fantastic_team` is `fantastic` with this repo's bundles added. It runs in the directory it is started in, so `cd` into the team's folder first. There is no config file: a team is agent records (a recipe, `send` with `create_agent`, or a directory that already holds `.fantastic/agents/`). The app makes a lead with the bundles registry and the GitHub connector the same way (`crates/team/src/new_team.rs`).

    cd ./my-team
    ./target/release/fantastic_team --headless

No screen; the team page is served on the recorded or a free 127.0.0.1 port.

Serve the web UI on a port:

    ./target/release/fantastic_team webui --port 8123

The terminal UI (needs a terminal):

    ./target/release/fantastic_team

`--dir`, `--port` outside `canvas` and `webui`, `--tui`, `--instructions` and `--resend-instructions` are not flags any more; fantastic refuses them.

## 6. Open a first issue, watch, review

1. In the target repo, open an issue. The issue's text is the task; every open issue of the tracker becomes a task on the next pull.
2. The team's task registry (`tasks`, `task_registry.tools`) reads it with `pull` and adds it as a waiting task; `list` shows every task with its holder and state.
3. The lead hands the task to a worker, which reads the issue through the `github` connector.
4. The team opens a **draft** pull request. Review it on GitHub. The shipped main lead holds the connector's `merge`: it merges an open pull request into the default branch, names the state of its checks and reads no review. To let nothing in without your approval, require it in GitHub's branch protection.

## 7. Troubleshooting

| Symptom | Fix |
|---|---|
| Issue is not picked up | `pull` takes every open issue of the repos the `github` connector's record lists; check the repo is listed and the issue is open, then call `pull` again. |
| `gh --version` fails in the worker | Install `gh` and put it on PATH. |

## Tested on

Linux, this box: built with `cargo build -p fantastic-team --bin fantastic_team` (exit 0), and ran the check of step 2. Not run: `canvas --port`, the terminal UI, a live GitHub app, real keys. macOS: not yet verified.

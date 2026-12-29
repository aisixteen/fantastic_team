//! THE TEAM'S E2E HELPERS — what base's harness (`fantastic_e2e`) has no module for.
//!
//! The launcher, the probe process, the verdict, the MCP session on a running kernel's
//! channel, the HTTP transport of a scripted server, process groups and temp dirs are all
//! base's, used as a library. Here is only the team's own:
//!
//! * [`ctx`] — what a team probe gets: the run folder, the plug, the fake forge, the team;
//! * [`check`] — named checks over base's [`fantastic_e2e::verdict::Checks`];
//! * [`scripted`] — the scripted Messages plug with lanes (a script per agent);
//! * [`forge`] — a fake GitHub (its API and git over smart HTTP);
//! * [`team`] — the team binary as fantastic's CLI on its shipped tree, `send`;
//! * [`setup`] — a test's case set up by calls, as a person does;
//! * [`cli`] — the fixture repo and the cli scenarios' shared steps;
//! * [`scenarios`] — the five cli scenarios, defined once (scripted and real-model twins);
//! * [`folds`] — the three atomic folds of the coding scenarios;
//! * [`ledger`] — a chat's context ledger: tokens per context part, fold / recall / refold counts;
//! * [`page`] — the team page in a real Chrome, and reads of what a team view drew;
//! * [`remote`] / [`ssh`] — the clean podman box reached over ssh, and the ssh twins' checks;
//! * [`real`] / [`gpu`] — the real-model plugs and the real-model twins' waits and report.

// The lib is where the environment is read (the run folder, the plugs' variables); the
// probes, in the bin crate, never read it (`clippy.toml`).
#![allow(clippy::disallowed_methods)]

pub mod check;
pub mod cli;
pub mod ctx;
pub mod folds;
pub mod forge;
pub mod gpu;
pub mod ledger;
pub mod page;
pub mod real;
pub mod remote;
pub mod scenarios;
pub mod scripted;
pub mod setup;
pub mod ssh;
pub mod team;

#[cfg(test)]
mod selftest;

pub use fantastic_e2e::{Error, Result};

use fantastic_e2e::artifacts::Kernel;
use fantastic_e2e::Harness;
use std::path::PathBuf;

/// The team's test root, repo-relative (`build.rs` registers the same).
pub const ROOTS: [&str; 1] = ["e2e/tests"];

/// The `e2e/` dir this crate was built from.
#[must_use]
pub fn e2e_dir() -> PathBuf {
    fantastic_e2e::oslayer::absolute(&PathBuf::from(env!("CARGO_MANIFEST_DIR")))
}

/// The team repo.
#[must_use]
pub fn repo() -> PathBuf {
    let e = e2e_dir();
    e.parent()
        .map_or_else(|| e.clone(), std::path::Path::to_path_buf)
}

/// Where cargo puts the team's binaries: `CARGO_TARGET_DIR`, else `<repo>/target`.
#[must_use]
pub fn target_dir() -> PathBuf {
    match env("CARGO_TARGET_DIR") {
        Some(t) => fantastic_e2e::oslayer::absolute(&PathBuf::from(t)),
        None => repo().join("target"),
    }
}

/// THE TEAM'S HARNESS: this repo, `e2e/tests`, and the team binary as the kernel — built
/// once per run by the launcher (with the app shell beside it, which one test drives).
#[must_use]
pub fn harness() -> Harness {
    let build = [
        "cargo",
        "build",
        "--locked",
        "-p",
        "fantastic-team",
        "--bin",
        "fantastic_team",
        "-p",
        "fantastic-team-app",
        "--bin",
        "fantastic_team_app",
    ];
    Harness::product(
        repo(),
        e2e_dir(),
        ROOTS.iter().map(|r| (*r).to_string()).collect(),
        Kernel::Product {
            build: build.iter().map(|s| (*s).to_string()).collect(),
            bin: target_dir().join("debug").join("fantastic_team"),
        },
    )
}

/// A variable of this process, when it is set and not empty (the lib's own plumbing; a probe
/// never reads the environment).
#[must_use]
pub(crate) fn env(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

/// The home of the user running the suite (a probe checks it never reaches a model request).
#[must_use]
pub fn user_home() -> Option<String> {
    env("HOME")
}

/// The app built with its window (`--features tauri`), named absolute by `E2E_APP_TAURI_BIN`; none
/// when it is not set, not absolute or not a file.
#[must_use]
pub fn tauri_app() -> Option<PathBuf> {
    env("E2E_APP_TAURI_BIN")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_file())
}

/// The display a window opens on: `DISPLAY`, `XAUTHORITY`, `XDG_RUNTIME_DIR` and the session bus
/// (without one the toolkit waits for it before it draws) of this process, those that are set.
#[must_use]
pub fn display_env() -> Vec<(String, String)> {
    ["DISPLAY", "XAUTHORITY", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"]
        .iter()
        .filter_map(|k| env(k).map(|v| ((*k).to_string(), v)))
        .collect()
}

/// The PATH of this process (the team's own environment starts from it).
#[must_use]
pub fn path_var() -> String {
    env("PATH").unwrap_or_else(|| "/usr/bin:/bin".into())
}

/// Wait `secs` (a probe's poll step).
pub async fn sleep(secs: f64) {
    tokio::time::sleep(std::time::Duration::from_secs_f64(secs)).await;
}

/// Seconds since the epoch.
#[must_use]
pub fn now() -> f64 {
    fantastic_e2e::value::now_ts()
}

/// The first `n` characters of `s` (a detail line).
#[must_use]
pub fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// The last `n` characters of `s`.
#[must_use]
pub fn tail(s: &str, n: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    c[c.len().saturating_sub(n)..].iter().collect()
}

/// What a probe file uses, in one line.
pub mod prelude {
    pub use crate::check::V;
    pub use crate::cli::{self, Start, EXEC, LEAD, PROVIDER};
    pub use crate::ctx::{files_holding, TeamCtx};
    pub use crate::forge::{self, REPO};
    pub use crate::scenarios::{self, Shape};
    pub use crate::team::{self, log_calls};
    pub use crate::{cut, folds, gpu, ledger, page, remote, ssh, tail, Result};
    pub use serde_json::{json, Map, Value};
}

/// A team probe: `probe!("<test.yaml id>", body)` where `async fn body(t: &mut TeamCtx, v: &mut V)
/// -> Result<()>` plays it; the world is made and closed around it ([`ctx::run`]).
///
/// `endpoints` is empty: no team probe reads a host or a key itself. The real-model twins' plug
/// variables follow `BACKEND`, which base's launcher resolves against its backend registry (each
/// variable named, none guessed) before any probe starts
/// (`openai`, which base's registry does not list, runs through `probe <dir>` and its variables
/// are each required by [`real`]); the lib reads them for the plug.
#[macro_export]
macro_rules! probe {
    ($id:expr, $body:ident) => {
        pub const PROBE: fantastic_e2e::probe::Probe = fantastic_e2e::probe::Probe {
            id: $id,
            endpoints: &[],
            roster: &[],
            run: |ctx| Box::pin($crate::ctx::run(ctx, |t, v| Box::pin($body(t, v)))),
        };
    };
}

//! The only place a `git` process is made. The key travels only in the child's
//! environment, read by a one-shot credential helper. It never appears in argv, a
//! URL, a config file or a reply.
//!
//! THE GIT THAT HOLDS THE KEY READS NOTHING A WORKER CAN WRITE. A clone's config, hooks and
//! alternates can name a program or a proxy, so that git runs in a private repository of its
//! own ([`Private`]) and never in the clone. Branches go between the two with no key, and no
//! git gets this process's whole environment, where a key may stand ([`KEPT`]).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};

use fantastic_kernel::secret::SHOWN;
use serde_json::{json, Value};

use crate::paths::{canon, simplify};
use crate::text;

/// The token one git command gets. It has no `Debug`, `Display` or `Serialize`, so it
/// cannot be printed by accident.
pub(crate) struct Auth {
    /// The token. Never printed; passes through `redact_all` before any reply.
    pub token: String,
    /// The host (with port) the token may be sent to.
    pub host: String,
    /// The scheme the token may be sent over (`https`, or `http` to loopback).
    pub proto: String,
}

/// Resets every configured helper, then supplies ours. Reads the token from
/// the child's environment only.
pub(crate) const HELPER: &str = r#"credential.helper=!f() { test "$1" = get || exit 0; p=; h=; while IFS='=' read -r k v; do case "$k" in protocol) p=$v;; host) h=$v;; esac; done; test "$h" = "$TEAM_GIT_HOST" && test "$p" = "$TEAM_GIT_PROTO" || exit 0; echo "username=x-access-token"; echo "password=$TEAM_GIT_TOKEN"; }; f"#;

/// Replace every occurrence of each non-empty secret with the shown marker.
pub(crate) fn redact_all(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_string();
    for secret in secrets {
        if !secret.is_empty() {
            out = out.replace(secret, SHOWN);
        }
    }
    out
}

/// Redact every string inside a JSON value of each secret.
pub(crate) fn scrub_all(v: &mut Value, secrets: &[&str]) {
    match v {
        Value::String(text) => {
            let clean = redact_all(text, secrets);
            *text = clean;
        }
        Value::Array(items) => {
            for x in items.iter_mut() {
                scrub_all(x, secrets);
            }
        }
        Value::Object(map) => {
            for (_, x) in map.iter_mut() {
                scrub_all(x, secrets);
            }
        }
        _ => {}
    }
}

/// The variables of this process every git gets: where programs, the home and the temporary
/// folder are, the language.
const KEPT: [&str; 21] = [
    "PATH",
    "HOME",
    "XDG_CONFIG_HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TMPDIR",
    "TMP",
    "TEMP",
    "DEVELOPER_DIR",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "PATHEXT",
    "SYSTEMROOT",
    "COMSPEC",
];

/// What a git with no key gets beside them: the config files this process names.
const CONFIG: [&str; 3] = [
    "GIT_CONFIG_GLOBAL",
    "GIT_CONFIG_SYSTEM",
    "GIT_CONFIG_NOSYSTEM",
];

/// What the git that talks to the forge gets beside them: this process's way out and its
/// certificates.
const NETWORK: [&str; 13] = [
    "http_proxy",
    "https_proxy",
    "HTTPS_PROXY",
    "all_proxy",
    "ALL_PROXY",
    "no_proxy",
    "NO_PROXY",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "CURL_CA_BUNDLE",
    "GIT_SSL_CAINFO",
    "GIT_SSL_CAPATH",
    "GIT_SSL_NO_VERIFY",
];

/// A git in `dir` with the variables [`KEPT`] and `more` of this process and no other. It starts
/// no hook and no program for the refs of an alternate.
fn command(dir: &Path, more: &[&str]) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new("git");
    cmd.env_clear()
        .envs(
            KEPT.iter()
                .chain(more)
                .filter_map(|k| Some((k, std::env::var_os(k)?))),
        )
        .env("GIT_TERMINAL_PROMPT", "0")
        .arg("-C")
        .arg(dir)
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(["-c", "core.alternateRefsCommand=true"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    cmd
}

/// Run one git command with no key in `dir` for `verb`: what it printed, or the refusal.
pub(crate) async fn run(dir: &Path, args: &[&str], verb: &str) -> Result<String, Value> {
    let mut cmd = command(dir, &CONFIG);
    cmd.args(args);
    finish(cmd, verb, "").await
}

/// Run `cmd` to its end. What git printed is returned without `token`, on a failure in the
/// refusal.
async fn finish(
    mut cmd: tokio::process::Command,
    verb: &str,
    token: &str,
) -> Result<String, Value> {
    let out = cmd.output().await.map_err(|e| {
        let told = text("git_not_run", &[("verb", verb), ("error", &e.to_string())]);
        json!({"error": redact_all(&told, &[token])})
    })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let code = out.status.code().unwrap_or(-1);
        let told = text(
            "git_failed",
            &[
                ("verb", verb),
                ("code", &code.to_string()),
                ("stderr", &stderr),
            ],
        );
        return Err(json!({"error": redact_all(&told, &[token])}));
    }
    Ok(redact_all(&String::from_utf8_lossy(&out.stdout), &[token]))
}

/// A quiet git query with no key. None on any failure.
pub(crate) async fn plain(dir: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = command(dir, &CONFIG);
    let out = cmd.args(args).output().await.ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The canonical top level of the worktree containing `dir`.
pub(crate) async fn toplevel(dir: &Path) -> Option<PathBuf> {
    let t = plain(dir, &["rev-parse", "--show-toplevel"]).await?;
    tokio::fs::canonicalize(t).await.ok().map(simplify)
}

/// How the name of a private repository's folder begins.
pub(crate) const PRIVATE: &str = "team-github-";

/// A bare repository of one call, in a new temporary folder only this user may open, outside
/// the folder the team works in. The one place the git that holds the key runs. Its folder goes
/// with it: at [`Private::close`], or on its own when the call is cut.
pub(crate) struct Private {
    path: PathBuf,
    /// The folder is there and still to be removed.
    made: bool,
}

impl Private {
    /// A new one for `verb`; `root` is the folder the team works in.
    pub(crate) async fn make(root: &Path, verb: &str) -> Result<Self, Value> {
        let (root, by) = (root.to_path_buf(), verb.to_string());
        let own = fantastic_fs::off(move || Self::folder(&root, &by)).await?;
        match run(&own.path, &["init", "-q", "--bare", "--template="], verb).await {
            Ok(_) => Ok(own),
            Err(e) => {
                own.close().await;
                Err(e)
            }
        }
    }

    /// The new folder of [`Private::make`]; reads and writes the disk.
    fn folder(root: &Path, verb: &str) -> Result<Self, Value> {
        let named = std::env::temp_dir();
        let failed =
            |e: &str| json!({"error": text("no_private", &[("verb", verb), ("error", e)])});
        let temp = std::fs::canonicalize(&named).map_err(|e| failed(&e.to_string()))?;
        let temp = simplify(temp);
        if canon(root).is_none_or(|r| temp.starts_with(r)) {
            let named = named.display().to_string();
            return Err(json!({"error": text("temp_inside", &[("verb", verb), ("temp", &named)])}));
        }
        Ok(Self {
            path: new_folder(&temp).map_err(|e| failed(&e.to_string()))?,
            made: true,
        })
    }

    /// Its folder.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Take `refspecs` from the clone or worktree `from`, with no key. A shallow clone's
    /// boundary comes along.
    pub(crate) async fn take(
        &self,
        from: &Path,
        refspecs: &[&str],
        verb: &str,
    ) -> Result<(), Value> {
        let from = from.to_string_lossy();
        let mut args = vec![
            "-c",
            "protocol.file.allow=always",
            "fetch",
            "-q",
            "--no-tags",
            "--no-auto-gc",
            "--update-shallow",
            from.as_ref(),
        ];
        args.extend(refspecs);
        run(&self.path, &args, verb).await.map(|_| ())
    }

    /// One git command here with the key: no config but the system's, no hook, no helper but ours.
    pub(crate) async fn keyed(&self, args: &[&str], auth: &Auth, verb: &str) -> Result<(), Value> {
        let mut cmd = command(&self.path, &NETWORK);
        cmd.env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("TEAM_GIT_TOKEN", &auth.token)
            .env("TEAM_GIT_HOST", &auth.host)
            .env("TEAM_GIT_PROTO", &auth.proto)
            .args(["-c", "credential.helper=", "-c", HELPER])
            .args(args);
        finish(cmd, verb, &auth.token).await.map(|_| ())
    }

    /// Remove its folder; the reply waits for it.
    pub(crate) async fn close(mut self) {
        self.made = false;
        let path = self.path.clone();
        let _ = tokio::task::spawn_blocking(move || remove(&path)).await;
    }
}

impl Drop for Private {
    fn drop(&mut self) {
        if !self.made {
            return;
        }
        let path = self.path.clone();
        match tokio::runtime::Handle::try_current() {
            Ok(rt) => drop(rt.spawn_blocking(move || remove(&path))),
            Err(_) => remove(&path),
        }
    }
}

/// A new folder in `temp` that only this user may open.
fn new_folder(temp: &Path) -> std::io::Result<PathBuf> {
    static MADE: AtomicU64 = AtomicU64::new(0);
    #[allow(unused_mut)]
    let mut new = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut new, 0o700);
    loop {
        let nth = MADE.fetch_add(1, Ordering::Relaxed);
        let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
        let name = format!("{PRIVATE}{}-{}-{nth}", std::process::id(), now.as_nanos());
        // one that is there already is somebody else's and is never used
        match new.create(temp.join(&name)) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            made => return made.map(|()| temp.join(name)),
        }
    }
}

/// Remove the folder `path`; what a git that was just killed still writes there does not keep it.
fn remove(path: &Path) {
    for _ in 0..50 {
        match std::fs::remove_dir_all(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            _ => break,
        }
    }
}

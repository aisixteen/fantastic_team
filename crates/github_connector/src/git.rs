//! The only place a `git` process is made. The key travels only in the child's
//! environment, read by a one-shot credential helper. It never appears in argv, a
//! URL, a config file or a reply.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use fantastic_kernel::secret::SHOWN;
use serde_json::{json, Value};

use crate::paths::canon;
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

/// True when git could send a request for `url` elsewhere: a `url.<x>.insteadOf` or
/// `url.<x>.pushInsteadOf` rule in `dir` matches it as a prefix, or a remote there bears the
/// address as its name (git reads an address as a remote's name first).
pub(crate) async fn rewrites_url(dir: &Path, url: &str) -> bool {
    let named = ["config", "--get-all", &format!("remote.{url}.url")];
    let pushed = ["config", "--get-all", &format!("remote.{url}.pushurl")];
    if plain(dir, &named).await.is_some() || plain(dir, &pushed).await.is_some() {
        return true;
    }
    let rules = ["config", "--get-regexp", "^url\\..*\\.(push)?insteadof$"];
    let Some(out) = plain(dir, &rules).await else {
        return false;
    };
    out.lines().any(|line| {
        line.split_once(' ')
            .map(|(_, value)| !value.is_empty() && url.starts_with(value))
            .unwrap_or(false)
    })
}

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

/// Run one git command in `dir` for `verb`, with the optional one-shot credential. What git
/// printed is returned redacted, on a failure in the refusal.
pub(crate) async fn run(
    dir: &Path,
    args: &[&str],
    auth: Option<&Auth>,
    verb: &str,
) -> Result<String, Value> {
    let token = auth.map_or("", |a| a.token.as_str());
    let mut cmd = tokio::process::Command::new("git");
    cmd.arg("-C").arg(dir);
    if let Some(a) = auth {
        cmd.args([
            "-c",
            "credential.helper=",
            "-c",
            HELPER,
            "-c",
            "core.hooksPath=/dev/null",
        ]);
        cmd.env("TEAM_GIT_TOKEN", &a.token)
            .env("TEAM_GIT_HOST", &a.host)
            .env("TEAM_GIT_PROTO", &a.proto);
    }
    cmd.args(args).env("GIT_TERMINAL_PROMPT", "0");
    for k in [
        "GIT_ASKPASS",
        "SSH_ASKPASS",
        "GIT_TRACE",
        "GIT_TRACE_CURL",
        "GIT_CURL_VERBOSE",
        "GIT_TRACE_PACKET",
    ] {
        cmd.env_remove(k);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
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

/// A quiet git query with no auth. None on any failure.
async fn plain(dir: &Path, args: &[&str]) -> Option<String> {
    let out = tokio::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The canonical top level of the worktree containing `dir`.
pub(crate) async fn toplevel(dir: &Path) -> Option<PathBuf> {
    let t = plain(dir, &["rev-parse", "--show-toplevel"]).await?;
    canon(Path::new(&t))
}

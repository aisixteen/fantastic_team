//! The only place a `git` process is made. An HTTPS token travels only in
//! the child's environment, read by a one-shot credential helper. It never
//! appears in argv, a URL, a config file or a reply.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use fantastic_ai::credentials::key_reader;
use fantastic_kernel::secret::SHOWN;
use fantastic_kernel::{AgentId, Kernel};
use serde_json::{json, Value};

use crate::paths::{canon, inside_root, is_worktree_of, not_worktree};
use crate::verbs::{Commit, DiffStat, Push, Status, WorktreeAdd, WorktreeRemove};
use crate::{bad, Cfg, NAME, URL_CREDS};

/// A token read from the credential store. It has no `Debug`, `Display` or
/// `Serialize`, so it cannot be printed by accident.
pub struct Auth {
    /// The HTTPS user name sent with the token.
    pub username: String,
    /// The token. Never printed; passes through `redact` before any reply.
    pub token: String,
    /// The host (with port) the token may be sent to.
    pub host: String,
    /// The scheme the token may be sent over (`https`, or `http` to loopback).
    pub proto: String,
}

/// Resets every configured helper, then supplies ours. Reads the token from
/// the child's environment only.
pub(crate) const HELPER: &str = r#"credential.helper=!f() { test "$1" = get || exit 0; p=; h=; while IFS='=' read -r k v; do case "$k" in protocol) p=$v;; host) h=$v;; esac; done; test "$h" = "$TEAM_GIT_HOST" && test "$p" = "$TEAM_GIT_PROTO" || exit 0; echo "username=$TEAM_GIT_USERNAME"; echo "password=$TEAM_GIT_TOKEN"; }; f"#;

const PLAIN_HTTP: &str = "team_git: credentials are sent only over https (or http to 127.0.0.1, ::1 or localhost) — refused";
const FORCE: &str = "team_git push: a force push is never made — push a new branch name instead";
/// Refusal text: a rewrite rule could send the request elsewhere.
pub const REWRITES: &str = "git connector: the repository rewrites its remote URL (insteadOf), refusing to send credentials";

/// True when a `url.<x>.insteadOf` or `url.<x>.pushInsteadOf` rule in `dir`
/// matches `url` as a prefix, so git could send the request elsewhere.
pub async fn rewrites_url(dir: &Path, url: &str) -> bool {
    let Some(out) = plain(
        dir,
        &["config", "--get-regexp", "^url\\..*\\.(push)?insteadof$"],
    )
    .await
    else {
        return false;
    };
    out.lines().any(|line| {
        line.split_once(' ')
            .map(|(_, value)| !value.is_empty() && url.starts_with(value))
            .unwrap_or(false)
    })
}
const TRAILER: &str = "team_git commit: each trailer is one `Key: value` line";

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Replace every occurrence of each non-empty secret with the shown marker.
pub fn redact_all(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_string();
    for secret in secrets {
        if !secret.is_empty() {
            out = out.replace(secret, SHOWN);
        }
    }
    out
}

/// Redact every string inside a JSON value of each secret.
pub fn scrub_all(v: &mut Value, secrets: &[&str]) {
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

/// Replace every occurrence of the token with the shown marker.
pub fn redact(text: &str, auth: Option<&Auth>) -> String {
    match auth {
        Some(a) => redact_all(text, &[a.token.as_str()]),
        None => text.to_string(),
    }
}

/// Redact every string inside a JSON value.
pub fn scrub(v: &mut Value, auth: Option<&Auth>) {
    if let Some(a) = auth {
        scrub_all(v, &[a.token.as_str()]);
    }
}

fn finish(r: Result<Value, Value>, auth: Option<&Auth>) -> Result<Value, Value> {
    match r {
        Ok(mut v) => {
            scrub(&mut v, auth);
            Ok(v)
        }
        Err(mut v) => {
            scrub(&mut v, auth);
            Err(v)
        }
    }
}

fn dash(verb: &str, name: &str, value: &str) -> Result<(), Value> {
    if value.starts_with('-') {
        Err(bad(
            format!("team_git {verb}: `{name}` must not start with `-`"),
            name,
            json!(name),
        ))
    } else {
        Ok(())
    }
}

fn looks_like_url(s: &str) -> bool {
    if s.contains("://") || s.starts_with('/') {
        return true;
    }
    match s.find(':') {
        Some(i) => !s[..i].contains('/'),
        None => false,
    }
}

fn host_of(authority: &str) -> String {
    if authority.starts_with('[') {
        match authority.find(']') {
            Some(i) => authority[..=i].to_ascii_lowercase(),
            None => authority.to_ascii_lowercase(),
        }
    } else {
        authority
            .split(':')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
    }
}

/// Run one git command in `dir` with the optional one-shot credential. Stdout is
/// returned redacted; stderr is redacted on failure.
pub async fn run(
    cfg: &Cfg,
    dir: &Path,
    pre: &[String],
    args: &[&str],
    auth: Option<&Auth>,
    verb: &str,
) -> Result<String, Value> {
    let mut cmd = tokio::process::Command::new("git");
    cmd.arg("-C").arg(dir);
    for entry in pre {
        cmd.arg("-c").arg(entry);
    }
    if let Some(a) = auth {
        cmd.args([
            "-c",
            "credential.helper=",
            "-c",
            HELPER,
            "-c",
            "core.hooksPath=/dev/null",
        ]);
        cmd.env("TEAM_GIT_USERNAME", &a.username)
            .env("TEAM_GIT_TOKEN", &a.token)
            .env("TEAM_GIT_HOST", &a.host)
            .env("TEAM_GIT_PROTO", &a.proto);
    }
    cmd.args(args);
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_SSH_COMMAND", &cfg.ssh_command);
    for k in [
        "GIT_ASKPASS",
        "SSH_ASKPASS",
        "GIT_TRACE",
        "GIT_TRACE_CURL",
        "GIT_CURL_VERBOSE",
        "GIT_TRACE_PACKET",
        "GIT_AUTHOR_NAME",
        "GIT_AUTHOR_EMAIL",
        "GIT_COMMITTER_NAME",
        "GIT_COMMITTER_EMAIL",
    ] {
        cmd.env_remove(k);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let out = match cfg.timeout_s {
        Some(s) => tokio::time::timeout(Duration::from_secs(s), cmd.output())
            .await
            .map_err(|_| json!({"error": format!("team_git {verb}: git timed out after {s}s")}))?,
        None => cmd.output().await,
    }
    .map_err(
        |e| json!({"error": redact(&format!("team_git {verb}: could not run git: {e}"), auth)}),
    )?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let code = out.status.code().unwrap_or(-1);
        return Err(json!({"error": redact(
            &format!("team_git {verb}: git failed (exit {code}): {stderr}"),
            auth,
        )}));
    }
    Ok(redact(&String::from_utf8_lossy(&out.stdout), auth))
}

/// A quiet git query with no auth and no timeout. None on any failure.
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

/// The canonical git common dir of `dir`, if it is inside a repository.
pub(crate) async fn common_dir(dir: &Path) -> Option<PathBuf> {
    let t = plain(
        dir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .await?;
    canon(Path::new(&t))
}

/// The canonical top level of the worktree containing `dir`.
pub(crate) async fn toplevel(dir: &Path) -> Option<PathBuf> {
    let t = plain(dir, &["rev-parse", "--show-toplevel"]).await?;
    canon(Path::new(&t))
}

/// The URL of the record's remote: itself when it is a URL, else the name's URL.
pub async fn remote_url(cfg: &Cfg) -> Result<String, Value> {
    if looks_like_url(&cfg.remote) {
        return Ok(cfg.remote.clone());
    }
    let url = run(
        cfg,
        &cfg.repo_dir,
        &[],
        &["remote", "get-url", cfg.remote.as_str()],
        None,
        "remote",
    )
    .await?;
    Ok(url.trim().to_string())
}

/// The credential for `url`, as a STEP (#795): `next` gets `None` when no credential
/// applies, or the refusal. Refuses plain http to a remote host, and any URL that carries a
/// user or password.
pub(crate) async fn auth_for<F, Fut>(
    cfg: &Cfg,
    url: &str,
    id: &AgentId,
    kernel: &Arc<Kernel>,
    next: F,
) where
    F: FnOnce(Result<Option<Auth>, Value>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let Some(pos) = url.find("://") else {
        return next(Ok(None)).await;
    };
    let scheme = url[..pos].to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return next(Ok(None)).await;
    }
    let rest = &url[pos + 3..];
    let authority = rest.split('/').next().unwrap_or("");
    if authority.contains('@') {
        return next(Err(bad(
            URL_CREDS.to_string(),
            "remote",
            json!("[url withheld]"),
        )))
        .await;
    }
    if !cfg.has_credentials {
        return next(Ok(None)).await;
    }
    let host = host_of(authority);
    let loopback = matches!(host.as_str(), "127.0.0.1" | "[::1]" | "localhost");
    if scheme == "http" && !loopback {
        return next(Err(bad(
            PLAIN_HTTP.to_string(),
            "remote",
            json!("[url withheld]"),
        )))
        .await;
    }
    let username = cfg.username.clone();
    let host = authority.to_ascii_lowercase();
    key_reader(id, kernel, NAME, false)
        .read(url, (), move |(), r| {
            next(match r {
                Ok(Some(token)) => Ok(Some(Auth {
                    username,
                    token,
                    host,
                    proto: scheme,
                })),
                Ok(None) => Ok(None),
                Err(e) => Err(json!({"error": e.0})),
            })
        })
        .await;
}

/// Check the path is inside the root and is a worktree of `repo_dir`.
async fn gate(cfg: &Cfg, verb: &str, raw: &str) -> Result<PathBuf, Value> {
    let path = inside_root(&cfg.workspace_root, raw, verb)?;
    if !is_worktree_of(cfg, &path).await {
        return Err(not_worktree(verb, raw, &cfg.repo_dir));
    }
    Ok(path)
}

async fn check_branch(cfg: &Cfg, verb: &str, branch: &str) -> Result<(), Value> {
    run(
        cfg,
        &cfg.repo_dir,
        &[],
        &["check-ref-format", "--branch", branch],
        None,
        verb,
    )
    .await
    .map(|_| ())
    .map_err(|_| {
        bad(
            format!("team_git {verb}: `{branch}` is not a valid branch name"),
            "branch",
            json!(branch),
        )
    })
}

/// When this process first served a git call: a lock file older than it was left by a
/// process that is gone (#450).
static BOOT: std::sync::LazyLock<std::time::SystemTime> =
    std::sync::LazyLock::new(std::time::SystemTime::now);

/// Note the boot time; called at the first call of the agent.
pub(crate) fn note_boot() {
    std::sync::LazyLock::force(&BOOT);
}

/// Repair what a killed run left in `cfg.repo_dir` before a write (#450): remove an
/// `index.lock` (the repo's and each worktree's) made before this process started, and
/// prune the worktrees whose folder is gone. A lock made by this process is never touched.
pub(crate) async fn repair(cfg: &Cfg) {
    let Some(common) = common_dir(&cfg.repo_dir).await else {
        return;
    };
    let mut locks = vec![common.join("index.lock")];
    if let Ok(entries) = std::fs::read_dir(common.join("worktrees")) {
        locks.extend(entries.flatten().map(|e| e.path().join("index.lock")));
    }
    for lock in locks {
        let old = std::fs::metadata(&lock)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t < *BOOT);
        if old {
            let _ = std::fs::remove_file(&lock);
        }
    }
    let _ = run(
        cfg,
        &cfg.repo_dir,
        &[],
        &["worktree", "prune"],
        None,
        "repair",
    )
    .await;
}

/// The default branch, `main` or `master`: never pushed, and never opened by `worktree_add` when it exists.
fn protected(cfg: &Cfg, branch: &str) -> bool {
    branch == cfg.default_branch.as_str() || branch == "main" || branch == "master"
}

/// One lock per repository (its common dir): [`worktree_add`] takes it.
static ADDS: LazyLock<Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(Mutex::default);

/// Make a worktree `path` on `branch`: a new one from `base`, or the one there is.
pub(crate) async fn worktree_add(cfg: &Cfg, a: &WorktreeAdd) -> Result<Value, Value> {
    const V: &str = "worktree_add";
    let raw = a.path.as_str();
    let branch = a.branch.as_str();
    let base = a.base.as_str();
    dash(V, "branch", branch)?;
    dash(V, "base", base)?;
    if cfg.default_root {
        std::fs::create_dir_all(&cfg.workspace_root).map_err(|e| {
            json!({"error": format!("team_git worktree_add: cannot make workspace_root `{}`: {e}", cfg.workspace_root.display())})
        })?;
    }
    let path = inside_root(&cfg.workspace_root, raw, V)?;
    // one at a time per repository: git writes the branch's upstream and the worktree
    // extension into the one config file, and refuses the second of two writers
    let repo = common_dir(&cfg.repo_dir)
        .await
        .unwrap_or_else(|| cfg.repo_dir.clone());
    let lock = Arc::clone(ADDS.lock().expect("adds poisoned").entry(repo).or_default());
    let _held = lock.lock().await;
    if path.exists() {
        return Err(bad(
            format!("team_git worktree_add: `{raw}` already exists"),
            "path",
            json!(raw),
        ));
    }
    repair(cfg).await;
    check_branch(cfg, V, branch).await?;
    let target = s(&path);
    // A branch that is there already is a task's whose worktree was removed: it is opened as it
    // stands. The default branch never is: git refuses to make it a second time.
    let head = format!("refs/heads/{branch}");
    let exists = !protected(cfg, branch)
        && plain(&cfg.repo_dir, &["show-ref", "--verify", &head])
            .await
            .is_some();
    let args: &[&str] = if exists {
        &["worktree", "add", &target, branch]
    } else {
        &["worktree", "add", "-b", branch, &target, base]
    };
    run(cfg, &cfg.repo_dir, &[], args, None, V).await?;
    // THE WORKTREE'S AUTHOR (#407): every commit made in it, the connector's or a
    // `git commit` in an agent's shell, carries the record's author; the repo's
    // own checkout and every other directory keep theirs
    if let Some((name, email)) = &cfg.author {
        run(
            cfg,
            &cfg.repo_dir,
            &[],
            &["config", "extensions.worktreeConfig", "true"],
            None,
            V,
        )
        .await?;
        for (k, v) in [("user.name", name), ("user.email", email)] {
            run(
                cfg,
                &path,
                &[],
                &["config", "--worktree", k, v.as_str()],
                None,
                V,
            )
            .await?;
        }
    }
    let base = (!exists).then_some(base);
    Ok(json!({"path": target, "branch": branch, "base": base, "created": true}))
}

/// Remove a worktree, never forcing.
pub(crate) async fn worktree_remove(cfg: &Cfg, a: &WorktreeRemove) -> Result<Value, Value> {
    const V: &str = "worktree_remove";
    let raw = a.path.as_str();
    let path = gate(cfg, V, raw).await?;
    repair(cfg).await;
    let target = s(&path);
    run(
        cfg,
        &cfg.repo_dir,
        &[],
        &["worktree", "remove", target.as_str()],
        None,
        V,
    )
    .await?;
    Ok(json!({"path": target, "removed": true}))
}

fn valid_trailer(t: &str) -> bool {
    if t.contains('\n') {
        return false;
    }
    match t.split_once(": ") {
        Some((key, value)) => {
            !key.is_empty()
                && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                && !value.is_empty()
        }
        None => false,
    }
}

/// Stage everything and commit with sign-off, the author, and any trailers.
pub(crate) async fn commit(cfg: &Cfg, a: &Commit) -> Result<Value, Value> {
    const V: &str = "commit";
    let raw = a.path.as_str();
    let message = a.message.as_str();
    let path = gate(cfg, V, raw).await?;
    let mut trailers: Vec<String> = Vec::new();
    for t in a.trailers.iter().flatten() {
        if !valid_trailer(t) {
            return Err(bad(TRAILER.to_string(), "trailers", json!(TRAILER)));
        }
        trailers.push(t.clone());
    }
    let target = s(&path);
    repair(cfg).await;
    run(cfg, &path, &[], &["add", "-A"], None, V).await?;
    let st = run(cfg, &path, &[], &["status", "--porcelain"], None, V).await?;
    if st.trim().is_empty() {
        return Err(bad(
            format!("team_git commit: nothing to commit in `{raw}`"),
            "path",
            json!(raw),
        ));
    }
    let pre: Vec<String> = match &cfg.author {
        Some((name, email)) => vec![format!("user.name={name}"), format!("user.email={email}")],
        None => Vec::new(),
    };
    let mut args: Vec<String> = vec![
        "commit".into(),
        "-s".into(),
        "-m".into(),
        message.to_string(),
    ];
    for t in &trailers {
        args.push("--trailer".into());
        args.push(t.clone());
    }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run(cfg, &path, &pre, &refs, None, V).await?;
    let sha = run(cfg, &path, &[], &["rev-parse", "HEAD"], None, V).await?;
    Ok(json!({"path": target, "commit": sha.trim(), "committed": true}))
}

/// The push checks, in order: force, branch name, protected branch, the path
/// inside the root and a real worktree. Returns the branch and the worktree.
pub async fn check_push(cfg: &Cfg, a: &Push) -> Result<(String, PathBuf), Value> {
    const V: &str = "push";
    if a.force == Some(true) {
        return Err(bad(FORCE.to_string(), "force", json!(true)));
    }
    let branch = a.branch.as_str();
    if branch.starts_with('+') {
        return Err(bad(FORCE.to_string(), "force", json!(true)));
    }
    if branch.starts_with("refs/") {
        return Err(bad(
            format!("branch names are short names (no refs/ prefix): {branch}"),
            "branch",
            json!(branch),
        ));
    }
    if protected(cfg, branch) {
        return Err(bad(
            format!("team_git push: `{branch}` is a protected branch (the default branch, main or master) — push a work branch instead"),
            "branch",
            json!(branch),
        ));
    }
    dash(V, "branch", branch)?;
    check_branch(cfg, V, branch).await?;
    let raw = a.path.as_str();
    let path = gate(cfg, V, raw).await?;
    Ok((branch.to_string(), path))
}

/// Push a work branch to the record's remote, as a STEP: `done` gets the reply. Never
/// forces; refuses the default branch.
pub(crate) async fn push<F, Fut>(cfg: Cfg, a: Push, id: &AgentId, kernel: &Arc<Kernel>, done: F)
where
    F: FnOnce(Value) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let (branch, path) = match check_push(&cfg, &a).await {
        Ok(v) => v,
        Err(e) => return done(e).await,
    };
    let url = match remote_url(&cfg).await {
        Ok(u) => u,
        Err(e) => return done(e).await,
    };
    if rewrites_url(&path, &url).await {
        return done(bad(REWRITES.to_string(), "remote", json!("[url withheld]"))).await;
    }
    let c = cfg.clone();
    auth_for(&cfg, &url, id, kernel, move |auth| async move {
        let auth = match auth {
            Ok(a) => a,
            Err(e) => return done(e).await,
        };
        let refspec = format!("refs/heads/{branch}:refs/heads/{branch}");
        let r = run(
            &c,
            &path,
            &[],
            &["push", c.remote.as_str(), refspec.as_str()],
            auth.as_ref(),
            "push",
        )
        .await
        .map(|_| json!({"path": s(&path), "branch": branch, "remote": c.remote, "pushed": true}));
        match finish(r, auth.as_ref()) {
            Ok(v) | Err(v) => done(v).await,
        }
    })
    .await;
}

/// Fetch the record's remote, as a STEP: `done` gets the reply. The token, if any, is
/// used only inside the child.
pub(crate) async fn fetch<F, Fut>(cfg: Cfg, id: &AgentId, kernel: &Arc<Kernel>, done: F)
where
    F: FnOnce(Value) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let url = match remote_url(&cfg).await {
        Ok(u) => u,
        Err(e) => return done(e).await,
    };
    if rewrites_url(&cfg.repo_dir, &url).await {
        return done(bad(REWRITES.to_string(), "remote", json!("[url withheld]"))).await;
    }
    let c = cfg.clone();
    auth_for(&cfg, &url, id, kernel, move |auth| async move {
        let auth = match auth {
            Ok(a) => a,
            Err(e) => return done(e).await,
        };
        let r = if looks_like_url(&c.remote) {
            run(
                &c,
                &c.repo_dir,
                &[],
                &[
                    "fetch",
                    "--prune",
                    c.remote.as_str(),
                    "refs/heads/*:refs/remotes/team/*",
                ],
                auth.as_ref(),
                "fetch",
            )
            .await
        } else {
            run(
                &c,
                &c.repo_dir,
                &[],
                &["fetch", "--prune", c.remote.as_str()],
                auth.as_ref(),
                "fetch",
            )
            .await
        };
        let r = r.map(|_| json!({"remote": c.remote, "fetched": true}));
        match finish(r, auth.as_ref()) {
            Ok(v) | Err(v) => done(v).await,
        }
    })
    .await;
}

/// Show the diffstat of a worktree against `base`, or against HEAD.
pub(crate) async fn diff_stat(cfg: &Cfg, a: &DiffStat) -> Result<Value, Value> {
    const V: &str = "diff_stat";
    let raw = a.path.as_str();
    let path = gate(cfg, V, raw).await?;
    let (against, args): (String, Vec<String>) = match a.base.as_deref() {
        Some(b) if !b.is_empty() => {
            dash(V, "base", b)?;
            (
                b.to_string(),
                vec!["diff".into(), "--stat".into(), format!("{b}...HEAD")],
            )
        }
        _ => (
            "HEAD".into(),
            vec!["diff".into(), "--stat".into(), "HEAD".into()],
        ),
    };
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let stat = run(cfg, &path, &[], &refs, None, V).await?;
    Ok(json!({"path": s(&path), "against": against, "stat": stat}))
}

/// The worktree's branch, whether it is clean, and its changed entries.
pub(crate) async fn status(cfg: &Cfg, a: &Status) -> Result<Value, Value> {
    const V: &str = "status";
    let raw = a.path.as_str();
    let path = gate(cfg, V, raw).await?;
    let out = run(
        cfg,
        &path,
        &[],
        &["status", "--porcelain=v1", "--branch"],
        None,
        V,
    )
    .await?;
    let mut branch = String::new();
    let mut empty = false;
    let mut entries: Vec<String> = Vec::new();
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            branch = rest.split("...").next().unwrap_or("").to_string();
            if let Some(name) = branch.strip_prefix("No commits yet on ") {
                branch = name.to_string();
                empty = true;
            }
        } else if !line.is_empty() {
            entries.push(line.to_string());
        }
    }
    Ok(json!({
        "path": s(&path),
        "branch": branch,
        "empty": empty,
        "clean": entries.is_empty(),
        "entries": entries,
    }))
}

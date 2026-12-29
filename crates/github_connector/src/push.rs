//! The two git steps that need the key: push a work branch, fetch for a clone. Every check
//! first, then a token for the one repo, handed to git only through the child's environment.
//!
//! THE BOUNDARY. The folder a call names is the top of a git worktree inside the folder the
//! team was started on (the kernel's work folder), its `origin` names a repo on the record's
//! list, on the GitHub the record names, over https, and no rewrite rule sends it elsewhere.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fantastic_kernel::{AgentId, Kernel};
use reqwest::{Method, Url};
use serde_json::{json, Value};

use crate::api::Api;
use crate::app;
use crate::git::{self, Auth};
use crate::paths;
use crate::verbs::{Fetch, Push};
use crate::{bad, text, valid_repo, Cfg};

/// The remote whose address is used: the one `git clone` makes.
const REMOTE: &str = "origin";

/// Where one call's git goes: checked, with no token yet.
struct Target {
    /// The worktree's canonical top folder.
    dir: PathBuf,
    /// The repo as the record's list spells it.
    repo: String,
    /// The remote's address, given to git as it is.
    url: String,
    /// Its host, with the port when it names one.
    host: String,
    /// Its scheme.
    proto: String,
}

/// A refusal about the remote; its address is never told.
fn bad_remote(told: String) -> Value {
    bad(told, "remote", json!(text("url_withheld", &[])))
}

/// The worktree at `raw` and where its `origin` leads, or the refusal of `verb`.
async fn target(kernel: &Kernel, cfg: &Cfg, verb: &str, raw: &str) -> Result<Target, Value> {
    let root = kernel.work_dir().map_err(|e| json!({"error": e}))?;
    let dir = paths::inside_root(&root, raw, verb)?;
    if git::toplevel(&dir).await.as_deref() != Some(dir.as_path()) {
        return Err(paths::not_worktree(verb, raw));
    }
    let url = git::run(&dir, &["remote", "get-url", REMOTE], None, verb).await?;
    let url = url.trim().to_string();
    let (repo, host, proto) = address(&url, cfg, verb)?;
    // a rewrite rule would send git, checked above for this address, to another one
    if git::rewrites_url(&dir, &url).await {
        return Err(bad_remote(text("rewrites", &[("verb", verb)])));
    }
    Ok(Target {
        dir,
        repo,
        url,
        host,
        proto,
    })
}

/// The listed repo `url` names, its host (with port) and its scheme: an https URL (or http to
/// loopback) with no user or password, on the GitHub of the record's `api_url`.
fn address(url: &str, cfg: &Cfg, verb: &str) -> Result<(String, String, String), Value> {
    let not_https = || bad_remote(text("remote_not_https", &[("verb", verb)]));
    let parsed = Url::parse(url).map_err(|_| not_https())?;
    let local = matches!(
        parsed.host_str(),
        Some("127.0.0.1" | "::1" | "[::1]" | "localhost")
    );
    if !(parsed.scheme() == "https" || (parsed.scheme() == "http" && local)) {
        return Err(not_https());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(bad_remote(text("remote_creds", &[("verb", verb)])));
    }
    let api_url = Url::parse(&cfg.api_url).map_err(|_| not_https())?;
    let remote_host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    let api_host = api_url.host_str().unwrap_or("").to_ascii_lowercase();
    let git_host = if api_host == "api.github.com" {
        "github.com".to_string()
    } else {
        api_host
    };
    if remote_host != git_host {
        return Err(bad_remote(text(
            "remote_other_host",
            &[
                ("verb", verb),
                ("remote", &remote_host),
                ("host", &git_host),
            ],
        )));
    }
    let named = parsed
        .path()
        .trim_matches('/')
        .trim_end_matches(".git")
        .to_string();
    if !valid_repo(&named) {
        return Err(bad_remote(text("remote_no_repo", &[("verb", verb)])));
    }
    let Some(repo) = cfg.repos.iter().find(|r| r.eq_ignore_ascii_case(&named)) else {
        return Err(bad(
            text(
                "repo_not_listed",
                &[
                    ("verb", verb),
                    ("repo", &named),
                    ("repos", &cfg.repos.join(", ")),
                ],
            ),
            "repo",
            json!(named),
        ));
    };
    let host = match parsed.port() {
        Some(p) => format!("{remote_host}:{p}"),
        None => remote_host,
    };
    Ok((repo.clone(), host, parsed.scheme().to_string()))
}

/// Refusal: the branch is one no push goes to.
fn protected(branch: &str) -> Value {
    bad(
        text("protected", &[("branch", branch)]),
        "branch",
        json!(branch),
    )
}

/// The checks of a push that need no folder: a force, the branch's name, `main` and `master`.
fn check_name(a: &Push) -> Result<(), Value> {
    let branch = a.branch.as_str();
    if a.force == Some(true) || branch.starts_with('+') {
        return Err(bad(text("force", &[]), "force", json!(true)));
    }
    if branch.starts_with("refs/") {
        let told = text("short_names", &[("branch", branch)]);
        return Err(bad(told, "branch", json!(branch)));
    }
    if branch == "main" || branch == "master" {
        return Err(protected(branch));
    }
    if branch.starts_with('-') {
        return Err(bad(text("dash", &[]), "branch", json!(branch)));
    }
    Ok(())
}

/// Git takes `branch` as a branch's name.
async fn check_ref(dir: &Path, branch: &str) -> Result<(), Value> {
    let args = ["check-ref-format", "--branch", branch];
    match git::run(dir, &args, None, "push").await {
        Ok(_) => Ok(()),
        Err(_) => Err(bad(
            text("bad_branch", &[("branch", branch)]),
            "branch",
            json!(branch),
        )),
    }
}

/// The refusal when `branch` is the repo's default branch, which GitHub names: what a clone
/// says of it is a file any agent can write.
async fn check_default(api: &Api, t: &Target, token: &str, branch: &str) -> Result<(), Value> {
    let info = api
        .call(
            "push",
            Method::GET,
            &format!("/repos/{}", t.repo),
            &[],
            token,
            None,
        )
        .await
        .map_err(|(_, v)| v)?;
    match info["default_branch"].as_str().filter(|d| !d.is_empty()) {
        Some(default) if default == branch => Err(protected(branch)),
        Some(_) => Ok(()),
        None => Err(json!({"error": text(
            "no_default",
            &[("repo", &t.repo), ("branch", branch)],
        )})),
    }
}

/// Push `branch` from the worktree `path` to its clone's `origin`.
pub(crate) async fn push(id: &AgentId, kernel: &Arc<Kernel>, cfg: &Cfg, a: &Push) -> Value {
    const V: &str = "push";
    let branch = a.branch.as_str();
    let found = async {
        check_name(a)?;
        let t = target(kernel, cfg, V, &a.path).await?;
        check_ref(&t.dir, branch).await?;
        Ok(t)
    };
    let t = match found.await {
        Ok(t) => t,
        Err(e) => return e,
    };
    let api = Api::new(cfg);
    let token = match app::token_for(id, kernel, cfg, &api, V, &t.repo).await {
        Ok(token) => token,
        Err(e) => return e,
    };
    let refspec = format!("refs/heads/{branch}:refs/heads/{branch}");
    let args = ["push", "--no-recurse-submodules", &t.url, &refspec];
    let done = async {
        check_default(&api, &t, &token, branch).await?;
        keyed(&t, &args, &token, V).await?;
        Ok(json!({
            "repo": t.repo,
            "branch": branch,
            "path": t.dir.to_string_lossy(),
            "pushed": true,
        }))
    };
    scrubbed(done.await, &token)
}

/// Fetch the branches of `origin` for the clone whose folder or worktree is `path`.
pub(crate) async fn fetch(id: &AgentId, kernel: &Arc<Kernel>, cfg: &Cfg, a: &Fetch) -> Value {
    const V: &str = "fetch";
    let t = match target(kernel, cfg, V, &a.path).await {
        Ok(t) => t,
        Err(e) => return e,
    };
    let token = match app::token_for(id, kernel, cfg, &Api::new(cfg), V, &t.repo).await {
        Ok(token) => token,
        Err(e) => return e,
    };
    let args = [
        "fetch",
        "--prune",
        "--no-recurse-submodules",
        "--no-auto-gc",
        &t.url,
        "+refs/heads/*:refs/remotes/origin/*",
    ];
    let done = keyed(&t, &args, &token, V)
        .await
        .map(|()| json!({"repo": t.repo, "path": t.dir.to_string_lossy(), "fetched": true}));
    scrubbed(done, &token)
}

/// One git command with the token in its environment, for the target's host only.
async fn keyed(t: &Target, args: &[&str], token: &str, verb: &str) -> Result<(), Value> {
    let auth = Auth {
        token: token.to_string(),
        host: t.host.clone(),
        proto: t.proto.clone(),
    };
    git::run(&t.dir, args, Some(&auth), verb).await.map(|_| ())
}

/// The reply with the token taken out of every text in it.
fn scrubbed(done: Result<Value, Value>, token: &str) -> Value {
    let mut reply = done.unwrap_or_else(|e| e);
    git::scrub_all(&mut reply, &[token]);
    reply
}

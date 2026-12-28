//! Behaviour tests on a temp bare remote, a temp clone and a temp workspace.
//! No network: the remote is a path on disk.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Once};

use fantastic_kernel::bootstrap::{self, BootstrapOptions};
use fantastic_kernel::bundle::Bundle as _;
use fantastic_kernel::test_support::register_root_loader;
use fantastic_kernel::{AgentId, BundleRegistry, Item, Kernel};
use serde_json::{json, Value};
use tempfile::TempDir;

use crate::GitConnectorBundle;

static ISOLATE: Once = Once::new();

/// Keep the user's git config (helpers, hooks, signing, insteadOf) out of tests.
pub(crate) fn isolate() {
    ISOLATE.call_once(|| {
        let p = std::env::temp_dir().join("team-git-tests.gitconfig");
        std::fs::write(&p, "").unwrap();
        std::env::set_var("GIT_CONFIG_GLOBAL", &p);
        std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    });
}

/// Run git synchronously in `dir`, assert success, return trimmed stdout.
pub(crate) fn sh_git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=Seed", "-c", "user.email=seed@team.test"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

pub(crate) struct Fx {
    pub k: Arc<Kernel>,
    pub tmp: TempDir,
    pub bare: PathBuf,
    pub repo: PathBuf,
    pub ws: PathBuf,
}

/// A kernel with the git agent `git`, its temp remote, clone and workspace.
pub(crate) async fn fx(extra: Value, token: Option<(&str, &str)>) -> Fx {
    isolate();
    let tmp = TempDir::new().unwrap();
    let bare = tmp.path().join("remote.git");
    let seed = tmp.path().join("seed");
    let repo = tmp.path().join("repo");
    let ws = tmp.path().join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    sh_git(
        tmp.path(),
        &["init", "--bare", "-b", "main", bare.to_str().unwrap()],
    );
    sh_git(tmp.path(), &["init", "-b", "main", seed.to_str().unwrap()]);
    std::fs::write(seed.join("README.md"), "hello\n").unwrap();
    sh_git(&seed, &["add", "-A"]);
    sh_git(&seed, &["commit", "-m", "init"]);
    sh_git(&seed, &["push", bare.to_str().unwrap(), "main"]);
    sh_git(
        tmp.path(),
        &["clone", bare.to_str().unwrap(), repo.to_str().unwrap()],
    );

    let mut reg = BundleRegistry::new();
    register_root_loader(&mut reg);
    reg.register(
        "ram_store.tools",
        fantastic_ram_store::RamStoreBundle::default(),
    );
    reg.register(
        fantastic_credential_store::HANDLER_MODULE,
        fantastic_credential_store::test_support::bundle(),
    );
    reg.register(crate::HANDLER_MODULE, GitConnectorBundle);
    let booted = bootstrap::bootstrap(reg, BootstrapOptions::in_memory()).unwrap();
    let k = booted.kernel.clone();
    let mut guid = serde_json::Map::new();
    guid.insert("guid".to_string(), json!("g1"));
    fantastic_kernel::test_support::update(&k, &AgentId::from(bootstrap::DEFAULT_ROOT_ID), guid);

    let mut meta = json!({
        "repo_dir": repo.to_str().unwrap(),
        "workspace_root": ws.to_str().unwrap(),
        "remote": "origin",
        "default_branch": "main",
        "author_name": "Team Bot",
        "author_email": "bot@team.test",
    });
    if let Value::Object(extra) = extra {
        for (key, value) in extra {
            if value.is_null() {
                meta.as_object_mut().unwrap().remove(&key);
            } else {
                meta[key] = value;
            }
        }
    }
    if let Some((url, value)) = token {
        fantastic_credential_store::test_support::set_key(
            &k,
            tmp.path(),
            "git",
            "git/https",
            url,
            value,
        )
        .await;
        fantastic_credential_store::test_support::add_credentials(
            meta.as_object_mut().unwrap(),
            "git/https",
        );
    }
    // create_agent takes the record's fields at the top level, next to the verb.
    let mut payload = meta.clone();
    payload["type"] = json!("create_agent");
    payload["parent_id"] = json!(bootstrap::DEFAULT_ROOT_ID);
    payload["handler_module"] = json!(crate::HANDLER_MODULE);
    payload["id"] = json!("git");
    let reply =
        fantastic_kernel::test_support::send_settled(&k, vec![Item::new("kernel", payload)])
            .await
            .remove(0)
            .result;
    assert_eq!(reply["id"], "git", "create_agent: {reply}");
    Fx {
        k,
        tmp,
        bare,
        repo,
        ws,
    }
}

impl Fx {
    /// Send one payload to the git agent and return its reply.
    pub(crate) async fn call(&self, payload: Value) -> Value {
        fantastic_kernel::test_support::send_settled(
            &self.k,
            vec![Item::new(AgentId::from("git"), payload)],
        )
        .await
        .remove(0)
        .result
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_add_makes_a_branch_from_base() {
    let f = fx(json!({}), None).await;
    let r = f
        .call(json!({"type": "worktree_add", "path": "w1", "branch": "work/one", "base": "origin/main"}))
        .await;
    assert_eq!(r["created"], true, "{r}");
    let expect = crate::paths::simplify(f.ws.canonicalize().unwrap()).join("w1");
    assert_eq!(r["path"], expect.to_str().unwrap());
    assert_eq!(
        sh_git(&expect, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "work/one"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_add_hands_git_a_plain_path() {
    let f = fx(json!({}), None).await;
    let r = f
        .call(json!({"type": "worktree_add", "path": "w1", "branch": "work/two", "base": "origin/main"}))
        .await;
    assert_eq!(r["created"], true, "{r}");
    let p = r["path"].as_str().unwrap();
    assert!(!p.starts_with(r"\\?\") && !p.starts_with("//?/"), "{p}");
    assert!(f.ws.join("w1").join(".git").exists());
    let list = sh_git(&f.repo, &["worktree", "list"]);
    assert!(list.contains("w1"), "{list}");
}

/// Run git in `dir` with no identity of its own (as an agent's shell does); `None` on failure.
fn bare_git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env_remove("GIT_AUTHOR_NAME")
        .env_remove("GIT_AUTHOR_EMAIL")
        .env_remove("GIT_COMMITTER_NAME")
        .env_remove("GIT_COMMITTER_EMAIL")
        .env("EMAIL", "")
        .output()
        .unwrap();
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_commit_in_a_worktree_carries_the_records_author() {
    let f = fx(json!({}), None).await;
    f.call(
        json!({"type": "worktree_add", "path": "w1", "branch": "work/one", "base": "origin/main"}),
    )
    .await;
    let w1 = f.ws.join("w1");
    std::fs::write(w1.join("shell.txt"), "x\n").unwrap();
    bare_git(&w1, &["add", "-A"]).unwrap();
    bare_git(&w1, &["commit", "-m", "from the shell"]).expect("a shell commit in the worktree");
    assert_eq!(
        bare_git(&w1, &["log", "-1", "--format=%an <%ae>|%cn <%ce>"]).unwrap(),
        "Team Bot <bot@team.test>|Team Bot <bot@team.test>"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_repos_own_checkout_keeps_no_worktree_author() {
    let f = fx(json!({}), None).await;
    f.call(
        json!({"type": "worktree_add", "path": "w1", "branch": "work/one", "base": "origin/main"}),
    )
    .await;
    assert_eq!(
        bare_git(&f.ws.join("w1"), &["config", "user.email"]).as_deref(),
        Some("bot@team.test")
    );
    assert_eq!(bare_git(&f.repo, &["config", "user.email"]), None);
    assert_eq!(bare_git(&f.repo, &["config", "user.name"]), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_record_with_no_author_sets_none_in_the_worktree() {
    let f = fx(json!({"author_name": null, "author_email": null}), None).await;
    let r = f
        .call(json!({"type": "worktree_add", "path": "w1", "branch": "work/one", "base": "origin/main"}))
        .await;
    assert_eq!(r["created"], true, "{r}");
    assert_eq!(bare_git(&f.ws.join("w1"), &["config", "user.email"]), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn status_and_diff_stat_show_a_change() {
    let f = fx(json!({}), None).await;
    f.call(
        json!({"type": "worktree_add", "path": "w1", "branch": "work/one", "base": "origin/main"}),
    )
    .await;
    let w1 = f.ws.join("w1");
    std::fs::write(w1.join("README.md"), "hello\nmore\n").unwrap();
    let st = f.call(json!({"type": "status", "path": "w1"})).await;
    assert_eq!(st["branch"], "work/one", "{st}");
    assert_eq!(st["clean"], false);
    assert!(st["entries"][0].as_str().unwrap().ends_with("README.md"));
    let d = f.call(json!({"type": "diff_stat", "path": "w1"})).await;
    assert_eq!(d["against"], "HEAD");
    assert!(d["stat"].as_str().unwrap().contains("README.md"));
}

#[tokio::test(flavor = "multi_thread")]
async fn commit_signs_off_with_the_identity_and_trailers() {
    let f = fx(json!({}), None).await;
    f.call(
        json!({"type": "worktree_add", "path": "w1", "branch": "work/one", "base": "origin/main"}),
    )
    .await;
    let w1 = f.ws.join("w1");
    std::fs::write(w1.join("new.txt"), "x\n").unwrap();
    let c = f
        .call(json!({"type": "commit", "path": "w1", "message": "add new",
                     "trailers": ["Co-Authored-By: Bot <bot@example.com>"]}))
        .await;
    let sha = c["commit"].as_str().unwrap();
    assert!(
        sha.len() == 40 && sha.chars().all(|ch| ch.is_ascii_hexdigit()),
        "{c}"
    );
    let body = sh_git(&w1, &["log", "-1", "--format=%B"]);
    assert!(
        body.contains("Signed-off-by: Team Bot <bot@team.test>"),
        "{body}"
    );
    assert!(body.contains("Co-Authored-By: Bot <bot@example.com>"));
    assert_eq!(
        sh_git(&w1, &["log", "-1", "--format=%an <%ae>"]),
        "Team Bot <bot@team.test>"
    );
    let again = f
        .call(json!({"type": "commit", "path": "w1", "message": "again"}))
        .await;
    assert_eq!(again["error"], "team_git commit: nothing to commit in `w1`");
}

#[tokio::test(flavor = "multi_thread")]
async fn push_sends_a_work_branch() {
    let f = fx(json!({}), None).await;
    f.call(
        json!({"type": "worktree_add", "path": "w1", "branch": "work/one", "base": "origin/main"}),
    )
    .await;
    let w1 = f.ws.join("w1");
    std::fs::write(w1.join("new.txt"), "x\n").unwrap();
    let c = f
        .call(json!({"type": "commit", "path": "w1", "message": "add"}))
        .await;
    let p = f
        .call(json!({"type": "push", "path": "w1", "branch": "work/one"}))
        .await;
    assert_eq!(p["pushed"], true, "{p}");
    let remote = sh_git(&f.bare, &["rev-parse", "refs/heads/work/one"]);
    assert_eq!(remote, c["commit"].as_str().unwrap());
}

/// A new repository made as the lead's card says (`git init -b`, one first commit) and no
/// remote yet (team #499): the record names `origin`, which has no URL. A worktree opens
/// from the local branch, and `status`, `commit` and `diff_stat` answer there; `fetch` has
/// nothing to fetch from and is refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_repo_with_one_commit_and_no_remote_opens_a_worktree_and_commits() {
    let f = fx(json!({}), None).await;
    let repo = f.tmp.path().join("fresh");
    let ws = f.tmp.path().join("fresh_ws");
    std::fs::create_dir_all(&ws).unwrap();
    sh_git(f.tmp.path(), &["init", "-b", "main", "fresh"]);
    sh_git(&repo, &["commit", "--allow-empty", "-m", "start"]);
    let create = json!({"type": "create_agent", "parent_id": bootstrap::DEFAULT_ROOT_ID,
        "handler_module": crate::HANDLER_MODULE, "id": "fresh",
        "repo_dir": repo.to_str().unwrap(), "workspace_root": ws.to_str().unwrap(),
        "remote": "origin", "default_branch": "main",
        "author_name": "Team Bot", "author_email": "bot@team.test"});
    let call = |to: &'static str, payload: Value| {
        let k = f.k.clone();
        async move {
            fantastic_kernel::test_support::send_settled(&k, vec![Item::new(to, payload)])
                .await
                .remove(0)
                .result
        }
    };
    let made = call("kernel", create).await;
    assert_eq!(made["id"], "fresh", "{made}");
    let wt = call(
        "fresh",
        json!({"type": "worktree_add", "path": "w1", "branch": "work/one", "base": "main"}),
    )
    .await;
    assert_eq!(wt["created"], true, "{wt}");
    let w1 = ws.join("w1");
    std::fs::write(w1.join("notes.txt"), "one\n").unwrap();
    let st = call("fresh", json!({"type": "status", "path": "w1"})).await;
    assert_eq!(st["branch"], "work/one", "{st}");
    assert_eq!(st["clean"], false, "{st}");
    let c = call(
        "fresh",
        json!({"type": "commit", "path": "w1", "message": "add notes"}),
    )
    .await;
    assert_eq!(c["commit"].as_str().map(str::len), Some(40), "{c}");
    assert_eq!(
        sh_git(&w1, &["log", "-1", "--format=%an <%ae>"]),
        "Team Bot <bot@team.test>"
    );
    std::fs::write(w1.join("notes.txt"), "one\ntwo\n").unwrap();
    let d = call("fresh", json!({"type": "diff_stat", "path": "w1"})).await;
    assert!(d["stat"].as_str().unwrap().contains("notes.txt"), "{d}");
    let r = call("fresh", json!({"type": "fetch"})).await;
    assert!(r["error"].is_string() && r["fetched"] != true, "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn fetch_updates_the_remote_refs() {
    let f = fx(json!({}), None).await;
    let other = f.tmp.path().join("other");
    sh_git(
        f.tmp.path(),
        &["clone", f.bare.to_str().unwrap(), other.to_str().unwrap()],
    );
    std::fs::write(other.join("later.txt"), "y\n").unwrap();
    sh_git(&other, &["add", "-A"]);
    sh_git(&other, &["commit", "-m", "later"]);
    sh_git(&other, &["push", "origin", "main"]);
    let want = sh_git(&other, &["rev-parse", "HEAD"]);
    let r = f.call(json!({"type": "fetch"})).await;
    assert_eq!(r["fetched"], true, "{r}");
    assert_eq!(sh_git(&f.repo, &["rev-parse", "origin/main"]), want);
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_remove_removes_it() {
    let f = fx(json!({}), None).await;
    f.call(
        json!({"type": "worktree_add", "path": "w1", "branch": "work/one", "base": "origin/main"}),
    )
    .await;
    let r = f
        .call(json!({"type": "worktree_remove", "path": "w1"}))
        .await;
    assert_eq!(r["removed"], true, "{r}");
    assert!(!f.ws.join("w1").exists());
    assert!(!sh_git(&f.repo, &["worktree", "list"]).contains("work/one"));
}

#[tokio::test(flavor = "multi_thread")]
async fn push_refuses_the_protected_branches() {
    let f = fx(json!({"default_branch": "develop"}), None).await;
    f.call(
        json!({"type": "worktree_add", "path": "w1", "branch": "work/one", "base": "origin/main"}),
    )
    .await;
    for b in ["develop", "main", "master"] {
        let r = f
            .call(json!({"type": "push", "path": "w1", "branch": b}))
            .await;
        assert_eq!(
            r["error"],
            format!("team_git push: `{b}` is a protected branch (the default branch, main or master) — push a work branch instead")
        );
    }
    assert_eq!(
        sh_git(&f.bare, &["for-each-ref", "refs/heads"])
            .lines()
            .count(),
        1
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn push_never_forces() {
    let f = fx(json!({}), None).await;
    f.call(
        json!({"type": "worktree_add", "path": "w1", "branch": "work/one", "base": "origin/main"}),
    )
    .await;
    let a = f
        .call(json!({"type": "push", "path": "w1", "branch": "work/one", "force": true}))
        .await;
    assert_eq!(
        a["error"],
        "team_git push: a force push is never made — push a new branch name instead"
    );
    let b = f
        .call(json!({"type": "push", "path": "w1", "branch": "+work/one"}))
        .await;
    assert_eq!(
        b["error"],
        "team_git push: a force push is never made — push a new branch name instead"
    );
    assert!(sh_git(&f.bare, &["for-each-ref", "refs/heads"])
        .lines()
        .all(|l| !l.ends_with("work/one")));
}

#[tokio::test(flavor = "multi_thread")]
async fn paths_outside_the_root_are_refused() {
    let f = fx(json!({}), None).await;
    f.call(
        json!({"type": "worktree_add", "path": "w1", "branch": "work/one", "base": "origin/main"}),
    )
    .await;
    #[cfg(unix)]
    std::os::unix::fs::symlink(f.tmp.path(), f.ws.join("link")).unwrap();
    let bad_paths: Vec<&str> = {
        #[cfg(unix)]
        {
            vec!["../escape", "/tmp", "link"]
        }
        #[cfg(not(unix))]
        {
            vec!["../escape", "/tmp"]
        }
    };
    for bad_path in bad_paths {
        let checks = [
            json!({"type": "status", "path": bad_path}),
            json!({"type": "commit", "path": bad_path, "message": "m"}),
            json!({"type": "push", "path": bad_path, "branch": "work/x"}),
            json!({"type": "diff_stat", "path": bad_path}),
            json!({"type": "worktree_remove", "path": bad_path}),
            json!({"type": "worktree_add", "path": bad_path, "branch": "work/x", "base": "origin/main"}),
        ];
        for payload in checks {
            let verb = payload["type"].as_str().unwrap().to_string();
            let r = f.call(payload).await;
            assert_eq!(
                r["error"],
                format!(
                    "team_git {verb}: path `{bad_path}` is outside the workspace root `{}`",
                    f.ws.display()
                ),
                "{verb} {bad_path}"
            );
        }
    }
    let plain = f.ws.join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    sh_git(&plain, &["init", "-b", "main"]);
    let r = f.call(json!({"type": "status", "path": "plain"})).await;
    assert_eq!(
        r["error"],
        format!(
            "team_git status: `plain` is not a worktree of `{}`",
            f.repo.display()
        )
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn options_cannot_be_injected() {
    let f = fx(json!({}), None).await;
    let a = f
        .call(json!({"type": "worktree_add", "path": "w1", "branch": "-D", "base": "origin/main"}))
        .await;
    assert_eq!(
        a["error"],
        "team_git worktree_add: `branch` must not start with `-`"
    );
    assert_eq!(a["reason"], "bad_arg");
    let b = f
        .call(json!({"type": "worktree_add", "path": "w2", "branch": "work/x", "base": "--upload-pack=x"}))
        .await;
    assert_eq!(
        b["error"],
        "team_git worktree_add: `base` must not start with `-`"
    );
    let c = f
        .call(
            json!({"type": "worktree_add", "path": "w3", "branch": "a..b", "base": "origin/main"}),
        )
        .await;
    assert_eq!(
        c["error"],
        "team_git worktree_add: `a..b` is not a valid branch name"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_record_is_validated() {
    isolate();
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let base = json!({
        "repo_dir": repo.to_str().unwrap(),
        "workspace_root": tmp.path().to_str().unwrap(),
        "remote": "origin",
        "default_branch": "main",
    });
    let cases: Vec<(Value, &str)> = vec![
        (json!({"repo_dir": null}), "needs field 'repo_dir'"),
        (json!({"workspace_root": "rel/dir"}), "`workspace_root` must be an absolute path"),
        (
            json!({"remote": "https://bob:hunter2@example.com/r.git"}),
            "team_git: the remote URL carries a user or password — remove it and name a credential store ref in credentials instead",
        ),
        (json!({"author_name": "A"}), "`author_name` and `author_email` go together"),
        (json!({"timeout_s": 0}), "timeout_s"),
    ];
    for (over, expect) in cases {
        let mut meta = base.clone();
        for (k, v) in over.as_object().unwrap() {
            if v.is_null() {
                meta.as_object_mut().unwrap().remove(k);
            } else {
                meta[k] = v.clone();
            }
        }
        let empty = serde_json::Map::new();
        let err = GitConnectorBundle
            .check_write("create_agent", meta.as_object().unwrap(), &empty, None)
            .err()
            .and_then(|r| fantastic_kernel::error_text(&r))
            .unwrap_or_default();
        assert!(err.contains(expect), "expected `{expect}` in `{err}`");
        assert!(!err.contains("hunter2"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_arg_and_an_unknown_verb_are_refused() {
    let f = fx(json!({}), None).await;
    let r = f.call(json!({"type": "push", "path": "w1"})).await;
    assert_eq!(r["reason"], "missing_arg");
    assert_eq!(r["arg"], "branch");
    let u = f.call(json!({"type": "rebase"})).await;
    assert_eq!(u["reason"], "unhandled");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_branch_named_refs_is_refused() {
    let f = fx(json!({}), None).await;
    for b in ["refs/heads/main", "refs/heads/x"] {
        let r = f
            .call(json!({"type": "push", "path": "w1", "branch": b}))
            .await;
        assert_eq!(
            r["error"],
            format!("branch names are short names (no refs/ prefix): {b}")
        );
    }
    let m = f
        .call(json!({"type": "push", "path": "w1", "branch": "main"}))
        .await;
    assert_eq!(
        m["error"],
        "team_git push: `main` is a protected branch (the default branch, main or master) — push a work branch instead"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn status_on_an_empty_branch_names_the_branch() {
    let f = fx(json!({}), None).await;
    f.call(
        json!({"type": "worktree_add", "path": "w1", "branch": "work/one", "base": "origin/main"}),
    )
    .await;
    let w1 = f.ws.join("w1");
    sh_git(&w1, &["checkout", "--orphan", "empty"]);
    let st = f.call(json!({"type": "status", "path": "w1"})).await;
    assert_eq!(st["branch"], "empty", "{st}");
    assert_eq!(st["empty"], true, "{st}");
}

#[tokio::test(flavor = "multi_thread")]
async fn no_workspace_root_means_the_default_folder_made_at_the_first_worktree() {
    let f = fx(json!({"workspace_root": null}), None).await;
    let root = crate::default_workspace_root("git");
    let _ = std::fs::remove_dir_all(&root); // a leftover of an earlier run
    let r = f.call(json!({"type": "reflect"})).await;
    assert_eq!(r["workspace_root"], root.to_str().unwrap(), "{r}");
    let r = f
        .call(json!({"type": "worktree_add", "path": "w1", "branch": "work/default", "base": "origin/main"}))
        .await;
    assert_eq!(r["created"], true, "{r}");
    let expect = crate::paths::simplify(root.canonicalize().unwrap()).join("w1");
    assert_eq!(r["path"], expect.to_str().unwrap());
    let r = f
        .call(json!({"type": "worktree_remove", "path": "w1"}))
        .await;
    assert_eq!(r["removed"], true, "{r}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_default_folder_is_the_temp_one() {
    assert!(crate::default_workspace_root("g").ends_with("fantastic_team/worktrees/g"));
}

// ---- what the connector publishes (one model, many view-models) ----

/// Every `repo_changed` a watcher of the connector got so far.
fn changes(rx: &mut fantastic_kernel::inbox::InboxReceiver) -> Vec<Value> {
    let mut out = Vec::new();
    while let Some(item) = rx.try_recv() {
        if item.payload["type"] == crate::REPO_CHANGED {
            out.push((*item.payload).clone());
        }
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn each_write_that_took_publishes_repo_changed_and_a_read_or_refusal_nothing() {
    let f = fx(json!({}), None).await;
    let w = AgentId::from("_t_view");
    let mut rx = f.k.ensure_inbox(&w);
    assert!(
        fantastic_kernel::send::as_operator(f.k.watch(&AgentId::from("git"), w))
            .await
            .is_none()
    );
    let ev = |c: &str| json!({"type": "repo_changed", "change": c});
    f.call(
        json!({"type": "worktree_add", "path": "w1", "branch": "work/one", "base": "origin/main"}),
    )
    .await;
    assert_eq!(changes(&mut rx), vec![ev("worktree_add")]);
    std::fs::write(f.ws.join("w1").join("new.txt"), "x\n").unwrap();
    f.call(json!({"type": "commit", "path": "w1", "message": "add"}))
        .await;
    assert_eq!(changes(&mut rx), vec![ev("commit")]);
    let p = f
        .call(json!({"type": "push", "path": "w1", "branch": "work/one"}))
        .await;
    assert_eq!(p["pushed"], true, "{p}");
    assert_eq!(changes(&mut rx), vec![ev("push")]);
    f.call(json!({"type": "fetch"})).await;
    assert_eq!(changes(&mut rx), vec![ev("fetch")]);
    // the reads and a refusal publish nothing
    f.call(json!({"type": "status", "path": "w1"})).await;
    f.call(json!({"type": "diff_stat", "path": "w1"})).await;
    f.call(json!({"type": "reflect"})).await;
    let again = f
        .call(json!({"type": "commit", "path": "w1", "message": "again"}))
        .await;
    assert!(again.get("error").is_some(), "{again}");
    let main = f
        .call(json!({"type": "push", "path": "w1", "branch": "main"}))
        .await;
    assert!(main.get("error").is_some(), "{main}");
    assert_eq!(changes(&mut rx), Vec::<Value>::new());
    f.call(json!({"type": "worktree_remove", "path": "w1"}))
        .await;
    assert_eq!(changes(&mut rx), vec![ev("worktree_remove")]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lock_and_a_gone_worktree_left_by_a_killed_run_are_repaired_before_a_write() {
    let f = fx(json!({}), None).await;
    // the first call notes the boot; a lock older than it is a dead run's
    f.call(json!({"type": "reflect"})).await;
    let r = f
        .call(json!({"type": "worktree_add", "path": "gone", "branch": "work/gone", "base": "origin/main"}))
        .await;
    assert_eq!(r["created"], true, "{r}");
    std::fs::remove_dir_all(f.ws.join("gone")).unwrap();
    let lock = f.repo.join(".git").join("index.lock");
    std::fs::write(&lock, "").unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(&lock)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let r = f
        .call(json!({"type": "worktree_add", "path": "w2", "branch": "work/two", "base": "origin/main"}))
        .await;
    assert_eq!(r["created"], true, "{r}");
    assert!(!lock.exists());
    assert!(!sh_git(&f.repo, &["worktree", "list"]).contains("work/gone"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lock_made_after_boot_is_left_alone() {
    let f = fx(json!({}), None).await;
    f.call(json!({"type": "reflect"})).await;
    // a file's time comes from the system's coarse clock, some milliseconds behind the boot's
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let lock = f.repo.join(".git").join("index.lock");
    std::fs::write(&lock, "").unwrap();
    let _ = f
        .call(json!({"type": "worktree_add", "path": "w3", "branch": "work/three", "base": "origin/main"}))
        .await;
    assert!(lock.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_worktrees_branch_is_opened_again_with_its_commits() {
    let f = fx(json!({}), None).await;
    let add = |path: &str, branch: &str| json!({"type": "worktree_add", "path": path, "branch": branch, "base": "origin/main"});
    f.call(add("w1", "work/one")).await;
    std::fs::write(f.ws.join("w1").join("a.txt"), "a\n").unwrap();
    let c = f
        .call(json!({"type": "commit", "path": "w1", "message": "a"}))
        .await;
    // held by a worktree, the branch is not opened a second time
    let held = f.call(add("w2", "work/one")).await;
    assert!(
        held["error"].as_str().unwrap().contains("work/one"),
        "{held}"
    );
    f.call(json!({"type": "worktree_remove", "path": "w1"}))
        .await;
    let r = f.call(add("w1", "work/one")).await;
    assert_eq!(r["created"], true, "{r}");
    assert_eq!(r["base"], Value::Null, "the base was not used: {r}");
    let w1 = f.ws.join("w1");
    assert_eq!(sh_git(&w1, &["rev-parse", "HEAD"]), c["commit"], "{c}");
    assert_eq!(
        sh_git(&w1, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "work/one"
    );
    // the default branch is never opened, held by a checkout or not
    sh_git(&f.repo, &["checkout", "--detach"]);
    let main = f.call(add("w3", "main")).await;
    assert!(
        main["error"].as_str().unwrap().contains("already exists"),
        "{main}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn worktrees_opened_at_the_same_moment_all_carry_the_author() {
    let f = Arc::new(fx(json!({}), None).await);
    // as an older git: a config file another git is writing is an error at once
    sh_git(&f.repo, &["config", "core.configLockTimeout", "0"]);
    let calls: Vec<_> = (0..16)
        .map(|i| {
            let f = Arc::clone(&f);
            let add = json!({"type": "worktree_add", "path": format!("w{i}"),
                             "branch": format!("work/{i}"), "base": "origin/main"});
            tokio::spawn(async move { f.call(add).await })
        })
        .collect();
    for (i, c) in calls.into_iter().enumerate() {
        let r = c.await.unwrap();
        assert_eq!(r["created"], true, "w{i}: {r}");
        assert_eq!(
            bare_git(&f.ws.join(format!("w{i}")), &["config", "user.email"]).as_deref(),
            Some("bot@team.test")
        );
    }
}

#[test]
fn a_git_command_has_no_time_limit_unless_the_record_names_one() {
    let limit = |meta: Value| {
        let v = crate::record::RECORD.get(meta.as_object().unwrap(), "timeout_s");
        v.and_then(|v| v.as_u64())
    };
    assert_eq!(limit(json!({})), None);
    assert_eq!(limit(json!({"timeout_s": 900})), Some(900));
}

/// The crate's refusal texts load, every call names a key the file holds with exactly its
/// parameters, and the file holds no key that no call names (#760).
#[test]
fn the_refusal_texts_match_their_calls() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let problems = fantastic_kernel::refusal::check::check_sources(&crate::REFUSAL_TEXTS, &root);
    assert!(problems.is_empty(), "{problems:#?}");
}

/// No refusal prose stays inline in the crate's error calls (#760).
#[test]
fn no_refusal_prose_stays_in_the_code() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let problems = fantastic_kernel::refusal::check::inline_prose(&root);
    assert!(problems.is_empty(), "{problems:#?}");
}

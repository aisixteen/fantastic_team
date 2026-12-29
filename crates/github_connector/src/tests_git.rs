//! The git a push and a fetch run: which folder, which branch, and where the key goes. The
//! forge is a mock on 127.0.0.1; the clone and its worktree are real.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use crate::git::redact_all;
use crate::tests::{
    basic_of, forge, fx, fx_fields, mock_app, pat, requests_to, setup, sh_git, token, Fx,
};

/// The clone's remote on `forge`.
fn remote(forge: &MockServer) -> String {
    format!("{}/acme/widgets.git", forge.uri())
}

fn push(at: &str, branch: &str) -> Value {
    json!({"type": "push", "path": at, "branch": branch})
}

fn fetch(at: &str) -> Value {
    json!({"type": "fetch", "path": at})
}

fn error(r: &Value) -> &str {
    r["error"].as_str().unwrap_or_else(|| panic!("{r}"))
}

/// The files under `dir` that hold `what`.
fn holding(dir: &Path, what: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if String::from_utf8_lossy(&std::fs::read(&p).unwrap()).contains(what) {
                found.push(p);
            }
        }
    }
    found
}

// ── the branch ──────────────────────────────────────────────────────

/// The default branch is the one GitHub names, whatever the clone says of it.
#[tokio::test(flavor = "multi_thread")]
async fn push_refuses_the_protected_branches() {
    let f = fx_fields(json!({}), json!({"token": pat()})).await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"default_branch": "develop"})),
        )
        .mount(&f.gh)
        .await;
    let forge = forge().await;
    setup(&f, &remote(&forge)).await;
    let w = f.tmp.path().join("ws/w");
    sh_git(&w, &["branch", "develop"]);
    let head = "refs/remotes/origin/HEAD";
    sh_git(&w, &["symbolic-ref", head, "refs/remotes/origin/work/gh"]);
    for b in ["develop", "main", "master"] {
        let r = f.call(push("ws/w", b)).await;
        assert_eq!(
            error(&r),
            format!("team_github push: `{b}` is a protected branch (the default branch, main or master) — push a work branch instead")
        );
    }
    assert!(forge.received_requests().await.unwrap().is_empty());
}

/// A default branch GitHub does not name could be the one pushed: nothing is.
#[tokio::test(flavor = "multi_thread")]
async fn a_push_with_no_known_default_branch_is_refused() {
    let f = fx_fields(json!({}), json!({"token": pat()})).await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(&f.gh)
        .await;
    let forge = forge().await;
    setup(&f, &remote(&forge)).await;
    let r = f.call(push("ws/w", "work/gh")).await;
    assert_eq!(
        error(&r),
        "team_github push: GitHub did not name the default branch of `acme/widgets`, so `work/gh` is not pushed"
    );
    assert!(forge.received_requests().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn push_never_forces() {
    let f = fx(json!({})).await;
    let forge = forge().await;
    setup(&f, &remote(&forge)).await;
    let mut asked = push("ws/w", "work/gh");
    asked["force"] = json!(true);
    for call in [asked, push("ws/w", "+work/gh")] {
        let r = f.call(call).await;
        assert_eq!(
            error(&r),
            "team_github push: a force push is never made — push a new branch name instead"
        );
    }
    assert!(forge.received_requests().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_branch_named_refs_is_refused() {
    let f = fx(json!({})).await;
    for b in ["refs/heads/main", "refs/heads/x"] {
        let r = f.call(push("ws/w", b)).await;
        assert_eq!(
            error(&r),
            format!("team_github push: branch names are short names (no refs/ prefix): {b}")
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn options_cannot_be_injected() {
    let f = fx(json!({})).await;
    setup(&f, &remote(&forge().await)).await;
    let r = f.call(push("ws/w", "-D")).await;
    assert_eq!(
        error(&r),
        "team_github push: `branch` must not start with `-`"
    );
    assert_eq!(r["reason"], "bad_arg");
    let r = f.call(push("ws/w", "a..b")).await;
    assert_eq!(
        error(&r),
        "team_github push: `a..b` is not a valid branch name"
    );
    let r = f.call(json!({"type": "push", "path": "ws/w"})).await;
    assert_eq!(
        (&r["reason"], &r["arg"]),
        (&json!("missing_arg"), &json!("branch"))
    );
}

// ── the folder ──────────────────────────────────────────────────────

/// A folder a push or a fetch names is the top of a git worktree inside the folder the team
/// was started on; a link that leads out of it is outside.
#[tokio::test(flavor = "multi_thread")]
async fn paths_outside_the_root_are_refused() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    let forge = forge().await;
    setup(&f, &remote(&forge)).await;
    let tmp = f.tmp.path();
    // a clone of a listed repo that is somebody else's: the same remote, another folder
    let other = tempfile::TempDir::new().unwrap();
    sh_git(other.path(), &["init", "-b", "work/gh"]);
    sh_git(other.path(), &["remote", "add", "origin", &remote(&forge)]);
    let mut out = vec!["../escape", other.path().to_str().unwrap()];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(other.path(), tmp.join("link")).unwrap();
        out.push("link");
    }
    std::fs::create_dir_all(tmp.join("plain")).unwrap();
    std::fs::create_dir_all(tmp.join("ws/w/sub")).unwrap();
    for (verb, call) in [
        ("push", (|at| push(at, "work/gh")) as fn(&str) -> Value),
        ("fetch", fetch),
    ] {
        for at in &out {
            let r = f.call(call(at)).await;
            assert_eq!(
                error(&r),
                format!(
                    "team_github {verb}: path `{at}` is outside the folder the team was started on, `{}`",
                    tmp.display()
                )
            );
        }
        for at in ["plain", "ws/w/sub", "nowhere"] {
            let r = f.call(call(at)).await;
            assert_eq!(
                error(&r),
                format!("team_github {verb}: `{at}` is not a clone or a worktree of one (give its top folder)")
            );
        }
    }
    assert!(forge.received_requests().await.unwrap().is_empty());
    assert!(f.gh.received_requests().await.unwrap().is_empty());
}

// ── the fetch ───────────────────────────────────────────────────────

/// A forge that serves the bare repo `bare` as plain files to whoever brings `basic`, and
/// answers everyone else 401.
async fn serving(bare: PathBuf, basic: &str) -> MockServer {
    let s = forge().await;
    Mock::given(method("GET"))
        .and(header("authorization", basic))
        .respond_with(move |q: &Request| {
            let file = q.url.path().trim_start_matches("/acme/widgets.git/");
            match std::fs::read(bare.join(file)) {
                Ok(b) => ResponseTemplate::new(200).set_body_raw(b, "application/octet-stream"),
                Err(_) => ResponseTemplate::new(404),
            }
        })
        .with_priority(1)
        .mount(&s)
        .await;
    s
}

/// The bare copy of the fixture's `seed` as a plain-file server needs it.
fn publish(f: &Fx) {
    let (seed, bare) = (f.tmp.path().join("seed"), f.tmp.path().join("bare"));
    sh_git(&seed, &["push", "-q", bare.to_str().unwrap(), "--all"]);
    sh_git(&bare, &["update-server-info"]);
}

/// A fetch brings in what the remote got since the clone was made, for a worktree too, with the
/// token minted for that repo; it asks for no branch and needs no repair of what a killed git
/// left (its lock, a worktree whose folder is gone).
#[tokio::test(flavor = "multi_thread")]
async fn fetch_updates_the_remote_refs() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    let bare = f.tmp.path().join("bare");
    sh_git(f.tmp.path(), &["init", "-q", "--bare", "bare"]);
    let forge = serving(bare, &basic_of(&token())).await;
    setup(&f, &remote(&forge)).await;
    let (seed, repo) = (f.tmp.path().join("seed"), f.tmp.path().join("repo"));
    sh_git(&repo, &["worktree", "add", "-b", "gone", "../ws/gone"]);
    std::fs::remove_dir_all(f.tmp.path().join("ws/gone")).unwrap();
    for lock in [".git/index.lock", ".git/worktrees/w/index.lock"] {
        std::fs::write(repo.join(lock), "").unwrap();
    }
    for (n, at) in ["repo", "ws/w"].iter().enumerate() {
        let name = format!("later {n}");
        sh_git(&seed, &["commit", "--allow-empty", "-m", &name]);
        publish(&f);
        let r = f.call(fetch(at)).await;
        assert_eq!(r["fetched"], true, "{r}");
        assert_eq!(r["repo"], "acme/widgets", "{r}");
        assert!(Path::new(r["path"].as_str().unwrap()).ends_with(at), "{r}");
        assert_eq!(
            sh_git(&repo, &["rev-parse", "origin/main"]),
            sh_git(&seed, &["rev-parse", "main"])
        );
    }
    assert!(!requests_to(&f.gh, "/app/installations/42/access_tokens")
        .await
        .is_empty());
}

/// A rule that sends the address elsewhere is refused before a token is made.
#[tokio::test(flavor = "multi_thread")]
async fn fetch_refuses_a_remote_git_would_rewrite_before_a_token_is_made() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    let (forge, other) = (forge().await, forge().await);
    setup(&f, &remote(&forge)).await;
    // git's own `remote get-url` applies an `insteadOf`, so the address that is checked is
    // where git goes: the second rule rewrites that one again
    let rule = |to: &str, from: &str| {
        let key = format!("url.{to}/.insteadOf");
        sh_git(&f.tmp.path().join("repo"), &["config", &key, from]);
    };
    rule(&other.uri(), &format!("{}/", forge.uri()));
    rule("https://github.example", &format!("{}/", other.uri()));
    let r = f.call(fetch("repo")).await;
    assert!(error(&r).contains("insteadOf"), "{r}");
    for s in [&forge, &other, &f.gh] {
        assert!(s.received_requests().await.unwrap().is_empty());
    }
}

/// Git reads an address as the name of a remote first: a clone's section `[remote "<address>"]`
/// would send the token to a repo the record does not list.
#[tokio::test(flavor = "multi_thread")]
async fn a_remote_named_by_the_address_is_refused_before_a_token_is_made() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    let forge = forge().await;
    setup(&f, &remote(&forge)).await;
    let key = format!("remote.{}.url", remote(&forge));
    let other = format!("{}/evil/other.git", forge.uri());
    sh_git(&f.tmp.path().join("repo"), &["config", &key, &other]);
    for call in [push("ws/w", "work/gh"), fetch("repo")] {
        let r = f.call(call).await;
        assert!(error(&r).contains("rewrites its remote URL"), "{r}");
    }
    for s in [&forge, &f.gh] {
        assert!(s.received_requests().await.unwrap().is_empty());
    }
}

// ── the key ─────────────────────────────────────────────────────────

/// The token reaches the forge in git's own header and stands nowhere else: no reply, no row,
/// no file of the clone or its worktree, no git config.
#[tokio::test(flavor = "multi_thread")]
async fn the_https_token_never_leaves_the_agent() {
    let f = fx_fields(json!({}), json!({"token": pat()})).await;
    let forge = forge().await;
    setup(&f, &remote(&forge)).await;
    let mut replies = Vec::new();
    for call in [
        json!({"type": "reflect"}),
        push("ws/w", "work/gh"),
        fetch("ws/w"),
        fetch("repo"),
        push("ws/w", "main"),
    ] {
        replies.push(f.call(call).await);
    }
    assert!(!json!(replies).to_string().contains(&pat()));
    let want = basic_of(&pat());
    let sent = forge.received_requests().await.unwrap();
    for service in ["git-receive-pack", "git-upload-pack"] {
        assert!(
            sent.iter().any(|q| {
                q.url.query().is_some_and(|s| s.contains(service))
                    && q.headers.get("authorization").and_then(|v| v.to_str().ok())
                        == Some(want.as_str())
            }),
            "{service}: the forge saw no token"
        );
    }
    let repo = f.tmp.path().join("repo");
    for (what, dir) in [("clone", &repo), ("worktree", &f.tmp.path().join("ws"))] {
        let held = holding(dir, &pat());
        assert!(held.is_empty(), "the token in the {what}: {held:?}");
    }
    assert!(!sh_git(&repo, &["config", "--list", "--show-origin"]).contains(&pat()));
    let id = fantastic_kernel::AgentId::from("github");
    for row in fantastic_kernel::test_support::rows_about(&f.k, &id) {
        let text = serde_json::to_string(&row).unwrap();
        // the credential store's own reply, which the kernel records as it is
        if text.contains("\"get\"") && text.contains("token") {
            continue;
        }
        assert!(!text.contains(&pat()), "the token in a row");
    }
}

/// While git talks to the forge, no process of the machine has the token in its arguments.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn the_token_is_in_no_process_arguments() {
    let f = fx_fields(json!({}), json!({"token": pat()})).await;
    let forge = MockServer::start().await;
    Mock::given(wiremock::matchers::any())
        .respond_with(
            ResponseTemplate::new(401)
                .insert_header("WWW-Authenticate", "Basic realm=\"team\"")
                .set_delay(std::time::Duration::from_millis(500)),
        )
        .mount(&forge)
        .await;
    setup(&f, &remote(&forge)).await;
    let url = remote(&forge);
    let lines = || -> Vec<String> {
        let dirs = std::fs::read_dir("/proc").unwrap().flatten();
        dirs.filter_map(|d| std::fs::read(d.path().join("cmdline")).ok())
            .map(|b| String::from_utf8_lossy(&b).replace('\0', " "))
            .collect()
    };
    for call in [push("ws/w", "work/gh"), fetch("repo")] {
        let mut seen = 0;
        let running = f.call(call);
        tokio::pin!(running);
        loop {
            tokio::select! {
                _ = &mut running => break,
                () = tokio::time::sleep(std::time::Duration::from_millis(20)) => {
                    let now = lines();
                    seen += now.iter().filter(|l| l.contains(&url)).count();
                    assert!(!now.iter().any(|l| l.contains(&pat())), "the token in arguments");
                }
            }
        }
        assert!(seen > 0, "git was never seen at work");
    }
}

#[test]
fn the_helper_gives_no_credentials_for_another_host() {
    let helper = crate::git::HELPER.trim_start_matches("credential.helper=!");
    let asked = |host: &str| {
        let out = std::process::Command::new("sh")
            .args([
                "-c",
                &format!("{helper} get <<'EOF'\nprotocol=http\nhost={host}\n\nEOF"),
            ])
            .env("TEAM_GIT_TOKEN", pat())
            .env("TEAM_GIT_HOST", "127.0.0.1:1")
            .env("TEAM_GIT_PROTO", "http")
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    assert_eq!(asked("evil.example:80"), "");
    assert_eq!(
        asked("127.0.0.1:1"),
        format!("username=x-access-token\npassword={}\n", pat())
    );
}

#[test]
fn redact_hides_the_token() {
    let told = redact_all(&format!("x {} y", pat()), &[&pat()]);
    assert_eq!(told, "x [secret] y");
    assert_eq!(redact_all("x y", &[""]), "x y");
}

//! The git a push and a fetch run: which folder, which branch, and where the key goes. The
//! forge is a mock on 127.0.0.1; the clone and its worktree are real.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use crate::git::{redact_all, Private};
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

/// A forge that is a real git server for the bare repo `bare`, to whoever brings `basic`. It
/// calls `seen` at every request and keeps the size of every pack it sends.
async fn smart(
    bare: PathBuf,
    basic: &str,
    seen: impl Fn() + Send + Sync + 'static,
) -> (MockServer, Arc<Mutex<Vec<usize>>>) {
    let s = forge().await;
    let sent = Arc::new(Mutex::new(Vec::new()));
    let sizes = sent.clone();
    let answer = move |q: &Request| {
        seen();
        let (status, mime, body) = http_backend(&bare, q);
        if mime.ends_with("upload-pack-result") {
            sizes.lock().unwrap().push(body.len());
        }
        ResponseTemplate::new(status).set_body_raw(body, &mime)
    };
    Mock::given(wiremock::matchers::any())
        .and(header("authorization", basic))
        .respond_with(answer)
        .with_priority(1)
        .mount(&s)
        .await;
    (s, sent)
}

/// What `git http-backend` answers to `q`: the status, the content type and the body.
fn http_backend(bare: &Path, q: &Request) -> (u16, String, Vec<u8>) {
    use std::io::Write;
    use std::process::Stdio;
    let named = |k: &str| {
        let v = q.headers.get(k).and_then(|v| v.to_str().ok());
        v.unwrap_or_default().to_string()
    };
    let file = q.url.path().trim_start_matches("/acme/widgets.git");
    let mut git = std::process::Command::new("git")
        .arg("http-backend")
        .env("GIT_PROJECT_ROOT", bare)
        .env("GIT_HTTP_EXPORT_ALL", "1")
        .env("REMOTE_USER", "team")
        .env("REMOTE_ADDR", "127.0.0.1")
        .env("REQUEST_METHOD", q.method.to_string())
        .env("PATH_INFO", file)
        .env("QUERY_STRING", q.url.query().unwrap_or_default())
        .env("CONTENT_TYPE", named("content-type"))
        .env("CONTENT_LENGTH", q.body.len().to_string())
        .env("HTTP_CONTENT_ENCODING", named("content-encoding"))
        .env("HTTP_GIT_PROTOCOL", named("git-protocol"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let (mut stdin, body) = (git.stdin.take().unwrap(), q.body.clone());
    let fed = std::thread::spawn(move || drop(stdin.write_all(&body)));
    let out = git.wait_with_output().unwrap().stdout;
    fed.join().unwrap();
    let end = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&out[..end]).into_owned();
    let value = |k: &str| head.lines().find_map(|l| l.strip_prefix(k)).map(str::trim);
    let status = value("Status:").map_or(200, |v| v[..3].parse().unwrap());
    let mime = value("Content-Type:").unwrap_or("text/plain").to_string();
    (status, mime, out[end + 4..].to_vec())
}

/// `setup` with a smart forge that holds what `seed` has: the forge and its packs' sizes.
async fn hosted(
    f: &Fx,
    seen: impl Fn() + Send + Sync + 'static,
) -> (MockServer, Arc<Mutex<Vec<usize>>>) {
    mock_app(&f.gh).await;
    sh_git(f.tmp.path(), &["init", "-q", "--bare", "bare"]);
    let (forge, sent) = smart(f.tmp.path().join("bare"), &basic_of(&token()), seen).await;
    setup(f, &remote(&forge)).await;
    publish(f);
    (forge, sent)
}

/// A commit in the fixture's `seed`, there on the forge too.
fn later(f: &Fx, name: &str) -> String {
    let seed = f.tmp.path().join("seed");
    sh_git(&seed, &["commit", "--allow-empty", "-m", name]);
    publish(f);
    sh_git(&seed, &["rev-parse", "HEAD"])
}

/// A file no packing makes small, committed in `dir`.
fn heavy(dir: &Path) {
    let bytes: Vec<u8> = (0..HEAVY).map(|_| rand::random()).collect();
    std::fs::write(dir.join("heavy"), bytes).unwrap();
    sh_git(dir, &["add", "-A"]);
    sh_git(dir, &["commit", "-m", "heavy"]);
}

const HEAVY: usize = 300_000;

// ── what a worker can write ─────────────────────────────────────────

/// A program the clone's config names, which git starts for the refs of an alternate, never
/// sees the key.
#[tokio::test(flavor = "multi_thread")]
async fn no_program_the_clone_names_gets_the_key() {
    let f = fx(json!({})).await;
    let (_forge, _) = hosted(&f, || {}).await;
    let (repo, seed) = (f.tmp.path().join("repo"), f.tmp.path().join("seed"));
    let told = f.tmp.path().join("told");
    let program = format!("env >> '{}'; true", told.display());
    sh_git(&repo, &["config", "core.alternateRefsCommand", &program]);
    let objects = seed.join(".git/objects");
    let alternates = repo.join(".git/objects/info/alternates");
    std::fs::write(alternates, format!("{}\n", objects.display())).unwrap();
    for (call, done) in [
        (fetch("repo"), "fetched"),
        (push("ws/w", "work/gh"), "pushed"),
    ] {
        later(&f, done);
        let r = f.call(call).await;
        assert_eq!(r[done], true, "{r}");
        let env = std::fs::read_to_string(&told).unwrap_or_default();
        assert!(!env.contains(&token()), "{done}: the program saw the key");
    }
}

/// A proxy the clone's config names is not asked.
#[tokio::test(flavor = "multi_thread")]
async fn a_proxy_the_clone_names_is_not_asked() {
    let f = fx(json!({})).await;
    let (_forge, _) = hosted(&f, || {}).await;
    let (repo, proxy) = (f.tmp.path().join("repo"), forge().await);
    sh_git(&repo, &["config", "http.proxy", &proxy.uri()]);
    sh_git(&repo, &["config", "http.sslVerify", "false"]);
    let fetched = f.call(fetch("repo")).await;
    let pushed = f.call(push("ws/w", "work/gh")).await;
    assert!(proxy.received_requests().await.unwrap().is_empty());
    assert_eq!(fetched["fetched"], true, "{fetched}");
    assert_eq!(pushed["pushed"], true, "{pushed}");
}

/// The person's own git config (the home's) does not reach the git that holds the key: a proxy it
/// names is not asked, and certificate checks it turns off stay on.
#[tokio::test(flavor = "multi_thread")]
async fn the_homes_git_config_does_not_reach_the_keyed_git() {
    let f = fx(json!({})).await;
    let (forge, _) = hosted(&f, || {}).await;
    let repo = f.tmp.path().join("repo");
    let off = ["config", "--get", "http.sslVerify"];
    let read = crate::git::plain(&repo, &off).await;
    assert_eq!(read.as_deref().map(str::trim), Some("false"), "the home's");
    let own = Private::make(f.tmp.path(), "fetch").await.unwrap();
    let auth = crate::git::Auth {
        token: token(),
        host: forge.address().to_string(),
        proto: "http".into(),
    };
    let kept = own.keyed(&off, &auth, "fetch").await;
    own.close().await;
    assert!(kept.is_err(), "the keyed git read the home's config");
    let fetched = f.call(fetch("repo")).await;
    let pushed = f.call(push("ws/w", "work/gh")).await;
    assert_eq!(fetched["fetched"], true, "{fetched}");
    assert_eq!(pushed["pushed"], true, "{pushed}");
    let asked = crate::tests::PROXIED.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(asked, 0, "the home's proxy was asked");
}

/// The key goes to the address that was checked: no rule of the clone that rewrites it is
/// followed, nor a remote of the clone that has the address for its name.
#[tokio::test(flavor = "multi_thread")]
async fn no_rewrite_of_the_clone_is_followed() {
    for rule in ["insteadOf", "pushInsteadOf", "remote"] {
        let f = fx(json!({})).await;
        let (forge, _) = hosted(&f, || {}).await;
        let other = crate::tests::forge().await;
        let (key, value) = if rule == "remote" {
            (format!("remote.{}.url", remote(&forge)), remote(&other))
        } else {
            let key = format!("url.{}/.{rule}", other.uri());
            (key, format!("{}/", forge.uri()))
        };
        sh_git(&f.tmp.path().join("repo"), &["config", &key, &value]);
        let fetched = f.call(fetch("repo")).await;
        let pushed = f.call(push("ws/w", "work/gh")).await;
        assert!(
            other.received_requests().await.unwrap().is_empty(),
            "{rule}"
        );
        assert_eq!(fetched["fetched"], true, "{rule}: {fetched}");
        assert_eq!(pushed["pushed"], true, "{rule}: {pushed}");
    }
}

/// A program git starts gets no variable of this process that git does not need: a key may
/// stand there.
#[tokio::test(flavor = "multi_thread")]
async fn git_gets_only_the_variables_it_needs() {
    let tmp = tempfile::TempDir::new().unwrap();
    assert!(std::env::var_os("CARGO_PKG_NAME").is_some());
    let args = ["-c", "alias.told=!env", "told"];
    let env = crate::git::plain(tmp.path(), &args).await.unwrap();
    assert!(env.contains("PATH="), "{env}");
    assert!(!env.contains("CARGO_PKG_NAME"), "{env}");
}

// ── the private repository ──────────────────────────────────────────

/// The private folders there are now.
fn private_folders() -> Vec<PathBuf> {
    let all = std::fs::read_dir(std::env::temp_dir()).unwrap().flatten();
    let own = format!("{}{}-", crate::git::PRIVATE, std::process::id());
    all.filter(|e| e.file_name().to_string_lossy().starts_with(&own))
        .map(|e| e.path())
        .collect()
}

/// While the forge is asked, the private repository stands in a folder only this user may open,
/// outside the team's; at the reply it is gone, after a success and after a failure.
#[tokio::test(flavor = "multi_thread")]
async fn the_private_folder_is_gone_at_the_reply() {
    let f = fx(json!({})).await;
    // the folder of this test's calls is the one whose repository took this ref of the clone
    let name = f.tmp.path().file_name().unwrap().to_string_lossy();
    let mine = format!("mine-{}", name.trim_start_matches('.'));
    let mark = format!("refs/remotes/origin/{mine}");
    let found = Arc::new(Mutex::new(Vec::<PathBuf>::new()));
    let keep = found.clone();
    let look = move || {
        for p in private_folders() {
            let packed = std::fs::read_to_string(p.join("packed-refs")).unwrap_or_default();
            if p.join("refs/had/origin").join(&mine).exists() || packed.contains(&mine) {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let mode = std::fs::metadata(&p).unwrap().permissions().mode();
                    assert_eq!(mode & 0o777, 0o700);
                }
                keep.lock().unwrap().push(p);
            }
        }
    };
    let (_forge, _) = hosted(&f, look).await;
    let taken = |what: &str| {
        let was = std::mem::take(&mut *found.lock().unwrap());
        assert!(!was.is_empty(), "{what}: no private folder was seen");
        for p in was {
            assert!(!p.exists(), "{what}: {} is left", p.display());
            assert!(!p.starts_with(f.tmp.path()));
        }
    };
    let repo = f.tmp.path().join("repo");
    sh_git(&repo, &["update-ref", &mark, "HEAD"]);
    let r = f.call(fetch("repo")).await;
    assert_eq!(r["fetched"], true, "{r}");
    taken("fetch");
    // no branch of the forge: the fetch pruned it
    sh_git(&repo, &["update-ref", &mark, "HEAD"]);
    let r = f.call(push("ws/w", "work/gh")).await;
    assert_eq!(r["pushed"], true, "{r}");
    taken("push");
    // the forge's branch has moved on: the push is refused there
    let (seed, bare) = (f.tmp.path().join("seed"), f.tmp.path().join("bare"));
    sh_git(&seed, &["commit", "--allow-empty", "-m", "theirs"]);
    let to = "+HEAD:refs/heads/work/gh";
    sh_git(&seed, &["push", "-q", bare.to_str().unwrap(), to]);
    let r = f.call(push("ws/w", "work/gh")).await;
    assert!(error(&r).contains("rejected"), "{r}");
    taken("a refused push");
}

/// A call that is cut leaves no folder.
#[tokio::test(flavor = "multi_thread")]
async fn the_private_folder_goes_with_a_cut_call() {
    let slow = MockServer::start().await;
    Mock::given(wiremock::matchers::any())
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(60)))
        .mount(&slow)
        .await;
    let team = tempfile::TempDir::new().unwrap();
    let own = Private::make(team.path(), "fetch").await.unwrap();
    let path = own.path().to_path_buf();
    let url = remote(&slow);
    let call = tokio::spawn(async move {
        let auth = crate::git::Auth {
            token: token(),
            host: "127.0.0.1".into(),
            proto: "http".into(),
        };
        own.keyed(&["fetch", &url], &auth, "fetch").await
    });
    while slow.received_requests().await.unwrap().is_empty() {
        assert!(!call.is_finished(), "git ended early");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(path.exists());
    call.abort();
    for _ in 0..100 {
        if !path.exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("{} is left", path.display());
}

/// The key is not used in a temporary folder the team works in.
#[tokio::test(flavor = "multi_thread")]
async fn a_temporary_folder_inside_the_teams_is_refused() {
    let r = Private::make(&std::env::temp_dir(), "push").await;
    let r = r.err().expect("refused");
    assert!(
        error(&r).contains("start the team with a TMPDIR outside"),
        "{r}"
    );
}

/// A fetch downloads only what the clone has not, a push uploads only what the forge has not.
/// New tags come with a fetch, and a branch gone from the forge goes from the clone.
#[tokio::test(flavor = "multi_thread")]
async fn only_what_is_new_travels() {
    let f = fx(json!({})).await;
    let (forge, sent) = hosted(&f, || {}).await;
    let (seed, repo) = (f.tmp.path().join("seed"), f.tmp.path().join("repo"));
    let bare = f.tmp.path().join("bare");
    heavy(&seed);
    sh_git(&seed, &["branch", "short-lived"]);
    let mut packs = Vec::new();
    for name in ["one", "two"] {
        let head = later(&f, name);
        sh_git(&seed, &["tag", name]);
        sh_git(&seed, &["push", "-q", bare.to_str().unwrap(), name]);
        let r = f.call(fetch("repo")).await;
        assert_eq!(r["fetched"], true, "{r}");
        assert_eq!(sh_git(&repo, &["rev-parse", "origin/main"]), head);
        assert_eq!(sh_git(&repo, &["rev-parse", name]), head);
        packs.push(sent.lock().unwrap().drain(..).sum::<usize>());
        let there = sh_git(&repo, &["branch", "-r"]).contains("origin/short-lived");
        assert_eq!(there, name == "one");
        if there {
            sh_git(&bare, &["branch", "-D", "short-lived"]);
            sh_git(&seed, &["branch", "-D", "short-lived"]);
        }
    }
    assert!(packs[0] > HEAVY, "{packs:?}");
    assert!(packs[1] < HEAVY / 10, "{packs:?}");
    // a branch from the new main: the forge has the heavy file already
    let w = f.tmp.path().join("ws/w");
    sh_git(&w, &["reset", "-q", "--hard", "origin/main~1"]);
    sh_git(&w, &["commit", "--allow-empty", "-m", "mine"]);
    let r = f.call(push("ws/w", "work/gh")).await;
    assert_eq!(r["pushed"], true, "{r}");
    let all = forge.received_requests().await.unwrap();
    let packs = all
        .iter()
        .filter(|q| q.url.path().ends_with("receive-pack"));
    let up: usize = packs.map(|q| q.body.len()).sum();
    assert!(up > 0 && up < HEAVY / 10, "{up}");
}

/// A shallow clone fetches and pushes, and stays shallow.
#[tokio::test(flavor = "multi_thread")]
async fn a_shallow_clone_fetches_and_pushes() {
    let f = fx(json!({})).await;
    let (forge, _) = hosted(&f, || {}).await;
    later(&f, "older");
    later(&f, "old");
    let bare = f.tmp.path().join("bare");
    let from = format!("file://{}", bare.display());
    sh_git(
        f.tmp.path(),
        &[
            "clone", "-q", "--depth", "1", "-b", "main", &from, "shallow",
        ],
    );
    let clone = f.tmp.path().join("shallow");
    sh_git(&clone, &["remote", "set-url", "origin", &remote(&forge)]);
    let head = later(&f, "new");
    let r = f.call(fetch("shallow")).await;
    assert_eq!(r["fetched"], true, "{r}");
    assert_eq!(sh_git(&clone, &["rev-parse", "origin/main"]), head);
    let shallow = ["rev-parse", "--is-shallow-repository"];
    assert_eq!(sh_git(&clone, &shallow), "true");
    let count = ["rev-list", "--count", "origin/main"];
    assert_eq!(sh_git(&clone, &count), "2");
    sh_git(&clone, &["checkout", "-q", "-b", "work/s"]);
    sh_git(&clone, &["commit", "--allow-empty", "-m", "mine"]);
    let r = f.call(push("shallow", "work/s")).await;
    assert_eq!(r["pushed"], true, "{r}");
    assert_eq!(
        sh_git(&bare, &["rev-parse", "work/s"]),
        sh_git(&clone, &["rev-parse", "HEAD"])
    );
}

/// A clone made with a filter lacks files git would have to ask the forge for: it is refused
/// before a token is made.
#[tokio::test(flavor = "multi_thread")]
async fn a_partial_clone_is_refused_before_a_token_is_made() {
    let f = fx(json!({})).await;
    let (forge, _) = hosted(&f, || {}).await;
    let bare = f.tmp.path().join("bare");
    sh_git(&bare, &["config", "uploadpack.allowFilter", "true"]);
    let from = format!("file://{}", bare.display());
    let args = ["clone", "-q", "--no-checkout", "--filter=blob:none", &from];
    sh_git(f.tmp.path(), &[&args[..], &["partial"]].concat());
    let clone = f.tmp.path().join("partial");
    sh_git(&clone, &["remote", "set-url", "origin", &remote(&forge)]);
    for call in [fetch("partial"), push("partial", "work/p")] {
        let r = f.call(call).await;
        assert!(error(&r).contains("partial clone"), "{r}");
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
                .set_delay(Duration::from_millis(500)),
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
                () = tokio::time::sleep(Duration::from_millis(20)) => {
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

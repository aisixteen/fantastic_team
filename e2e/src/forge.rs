//! A FAKE FORGE: the GitHub API a team needs, plus git over smart HTTP, on 127.0.0.1.
//!
//! It stands in for api.github.com AND the git host: the installation lookup, the token mint,
//! one open issue with a task comment, `POST /repos/acme/widgets/pulls` (recorded verbatim),
//! merges (squash or merge into the bare repo's main), check runs, the ready-for-review mutation,
//! and `/acme/widgets.git/...` served by `git http-backend` from a bare repo, only for the minted
//! installation token. Issues the connector creates (`POST .../issues`) are kept, listed, read,
//! closed, reopened and edited (`GET`/`PATCH .../issues/N`), each write moving `updated_at`; issue
//! 47 is a canned `epic`; the GraphQL board mutations (add an item, set a field) are recorded. A
//! branch's head and what it holds since a commit (`GET .../branches/B`, `GET
//! .../compare/C...B`) are read from the bare repo. A second repo, `acme/gadgets` (team
//! #414: one git and github pair per repo), has the same git, installation, repo and pull request
//! routes once a probe makes its bare repo ([`make_bare`]); it has no issue. Base's loopback server
//! keeps no query string and reads no chunked body,
//! both of which git's smart HTTP needs, so the forge parses its own requests.
//!
//! The token is built at run time from pieces: no token-shaped literal is in source.

use crate::Result;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub const OWNER: &str = "acme";
pub const NAME: &str = "widgets";
pub const REPO: &str = "acme/widgets";
/// The second repo's name and `owner/name` (no issue; its bare repo is made by the probe).
pub const SECOND_NAME: &str = "gadgets";
pub const SECOND_REPO: &str = "acme/gadgets";
/// The repos the forge answers for.
const REPOS: [&str; 2] = [REPO, SECOND_REPO];
pub const MAINTAINER: &str = "maintainer-login";
pub const ISSUE_NUMBER: u64 = 1;
/// The head of the forge's pull request 7.
pub const PR_SHA: &str = "abc123def456";
pub const ISSUE_TITLE: &str = "Add a greeting file";
pub const SPEC: &str = "Add a file greeting.txt that says hello, and check it with cat.\n";
/// A canned open issue labelled `epic` (only the maintainer closes it).
pub const EPIC_NUMBER: u64 = 47;
/// The number of the first issue `POST .../issues` creates.
pub const FIRST_MADE_ISSUE: u64 = 100;

/// An installation token the fake mints, new every run.
#[must_use]
pub fn make_token() -> String {
    ["gh", "s_", &fantastic_e2e::fixtures::token_hex(18)].concat()
}

/// Write a throwaway RSA private key (PEM) at `path`. False when openssl is absent or fails.
#[must_use]
pub fn make_app_key(path: &Path) -> bool {
    let Some(exe) = fantastic_e2e::oslayer::which("openssl") else {
        return false;
    };
    let gen = |extra: &[&str]| {
        Command::new(&exe)
            .arg("genrsa")
            .args(extra)
            .arg("-out")
            .arg(path)
            .arg("2048")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    if !gen(&["-traditional"]) && !gen(&[]) {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    true
}

/// One recorded request.
#[derive(Debug, Clone)]
pub struct Rec {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: HashMap<String, String>,
    /// The body (empty for a git request: its pack is no text).
    pub body: String,
    pub body_len: usize,
    /// A git request: did it carry the minted token?
    pub authorized: Option<bool>,
}

impl Rec {
    /// A header (lower-cased name), or "".
    #[must_use]
    pub fn header(&self, k: &str) -> String {
        self.headers.get(k).cloned().unwrap_or_default()
    }
    /// The body as JSON (`{}` when it is not).
    #[must_use]
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| json!({}))
    }
}

/// An opened pull request.
#[derive(Debug, Clone)]
pub struct Pr {
    pub number: u64,
    /// `owner/name` of the repo it is opened on.
    pub repo: String,
    pub head: String,
    pub base: String,
    pub title: String,
    pub draft: bool,
    pub state: String,
}

#[derive(Default)]
struct State {
    requests: Vec<Rec>,
    extra_issues: u64,
    prs: BTreeMap<u64, Pr>,
    /// comments posted on the issue (`POST .../issues/1/comments`), in order
    comments: Vec<Value>,
    /// the open issue was closed (`PATCH .../issues/1`, its `state`)
    closed: bool,
    /// check runs by head branch: (name, status, conclusion); a branch not named is green
    checks: HashMap<String, Vec<(String, String, Option<String>)>>,
    /// issues made with `POST .../issues`, by number (their last state and body)
    issues: BTreeMap<u64, Value>,
    /// the last `updated_at` given to a made issue (epoch seconds)
    updated: u64,
    /// the GraphQL board mutations, in order: (mutation name, its variables)
    board: Vec<(String, Value)>,
}

/// A running fake forge.
pub struct Forge {
    pub root: PathBuf,
    pub token: String,
    pub port: u16,
    st: Arc<Mutex<State>>,
    /// Woken when a request has been answered (a push's refs are on the bare repo by then).
    changed: Arc<tokio::sync::Notify>,
    task: tokio::task::JoinHandle<()>,
}

impl Forge {
    /// Serve `root` (which holds `acme/widgets.git`, made by [`make_bare`]) on a free port.
    ///
    /// # Errors
    /// No port.
    pub async fn start(root: &Path) -> Result<Self> {
        let l = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = l.local_addr()?.port();
        let st: Arc<Mutex<State>> = Arc::default();
        let token = make_token();
        let changed = Arc::new(tokio::sync::Notify::new());
        let (root2, st2, tok2, ch2) = (
            root.to_path_buf(),
            st.clone(),
            token.clone(),
            changed.clone(),
        );
        let task = tokio::spawn(async move {
            while let Ok((s, _)) = l.accept().await {
                let (root, st, tok, ch) = (root2.clone(), st2.clone(), tok2.clone(), ch2.clone());
                tokio::spawn(async move {
                    let _ = serve(s, &root, &st, &tok).await;
                    ch.notify_waiters();
                });
            }
        });
        Ok(Self {
            root: root.to_path_buf(),
            token,
            port,
            st,
            changed,
            task,
        })
    }

    /// `http://127.0.0.1:<port>`.
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
    /// `127.0.0.1:<port>`.
    #[must_use]
    pub fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }
    /// Stop serving.
    pub fn stop(&self) {
        self.task.abort();
    }

    /// Wait until `cond` holds of the forge. It is read now and again each time the forge has
    /// answered a request (a push lands through `git-receive-pack`, so its refs are on the bare
    /// repo then), never on a clock; `ceiling` seconds is a failure guard only. Whether it holds.
    pub async fn until(&self, cond: impl Fn(&Self) -> bool, ceiling: f64) -> bool {
        let deadline =
            tokio::time::Instant::now() + std::time::Duration::from_secs_f64(ceiling.max(0.0));
        loop {
            let next = self.changed.notified();
            tokio::pin!(next);
            next.as_mut().enable();
            if cond(self) {
                return true;
            }
            if tokio::time::timeout_at(deadline, next).await.is_err() {
                return cond(self);
            }
        }
    }

    /// Every request so far.
    #[must_use]
    pub fn requests(&self) -> Vec<Rec> {
        self.st.lock().expect("forge").requests.clone()
    }
    /// The requests of one method and path.
    #[must_use]
    pub fn to(&self, method: &str, path: &str) -> Vec<Rec> {
        self.requests()
            .into_iter()
            .filter(|r| r.method == method && r.path == path)
            .collect()
    }
    /// `POST /repos/acme/widgets/pulls`, with their JSON bodies.
    #[must_use]
    pub fn pulls(&self) -> Vec<(Rec, Value)> {
        self.pulls_of(REPO)
    }
    /// `POST /repos/<repo>/pulls`, with their JSON bodies.
    #[must_use]
    pub fn pulls_of(&self, repo: &str) -> Vec<(Rec, Value)> {
        self.to("POST", &format!("/repos/{repo}/pulls"))
            .into_iter()
            .map(|r| {
                let j = r.json();
                (r, j)
            })
            .collect()
    }
    /// `POST /repos/acme/widgets/issues/1/comments`, with their JSON bodies.
    #[must_use]
    pub fn comments(&self) -> Vec<(Rec, Value)> {
        self.to(
            "POST",
            &format!("/repos/{REPO}/issues/{ISSUE_NUMBER}/comments"),
        )
        .into_iter()
        .map(|r| {
            let j = r.json();
            (r, j)
        })
        .collect()
    }
    /// More open issues (numbers 2..) for the issue listing.
    pub fn set_extra_issues(&self, n: u64) {
        self.st.lock().expect("forge").extra_issues = n;
    }
    /// The check runs of a head branch.
    pub fn set_checks(&self, branch: &str, runs: Vec<(&str, &str, Option<&str>)>) {
        self.st.lock().expect("forge").checks.insert(
            branch.to_string(),
            runs.into_iter()
                .map(|(a, b, c)| (a.to_string(), b.to_string(), c.map(str::to_string)))
                .collect(),
        );
    }
    /// The issues made with `POST .../issues`, by number, as they stand now.
    #[must_use]
    pub fn made_issues(&self) -> BTreeMap<u64, Value> {
        self.st.lock().expect("forge").issues.clone()
    }
    /// The GraphQL board mutations, in order: (mutation name, its variables).
    #[must_use]
    pub fn board(&self) -> Vec<(String, Value)> {
        self.st.lock().expect("forge").board.clone()
    }
    /// The opened pull requests.
    #[must_use]
    pub fn prs(&self) -> BTreeMap<u64, Pr> {
        self.st.lock().expect("forge").prs.clone()
    }
    /// The bare repo.
    #[must_use]
    pub fn bare(&self) -> PathBuf {
        bare_of(&self.root, REPO)
    }
    /// The bare repo of `repo` (`owner/name`).
    #[must_use]
    pub fn bare_repo(&self, repo: &str) -> PathBuf {
        bare_of(&self.root, repo)
    }
    /// A ref's commit, or "".
    #[must_use]
    pub fn rev(&self, r: &str) -> String {
        git_out(&self.bare(), &["rev-parse", "--verify", "-q", r])
    }
    /// The subjects on the bare repo's main, newest first.
    #[must_use]
    pub fn main_log(&self) -> Vec<String> {
        git_out(&self.bare(), &["log", "--format=%s", "main"])
            .lines()
            .map(str::to_string)
            .collect()
    }
}

impl Drop for Forge {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn bare_of(root: &Path, repo: &str) -> PathBuf {
    root.join(format!("{repo}.git"))
}

/// The fake App's id (its `/app`, and the app every comment is made through).
const APP_ID: u64 = 123;

/// Now, as GitHub writes a time: `2026-01-02T03:04:05Z` (UTC).
fn iso_now() -> String {
    iso(now_secs())
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Epoch seconds as GitHub writes a time (the civil date of the days since 1970-01-01).
fn iso(secs: u64) -> String {
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn git_out(bare: &Path, args: &[&str]) -> String {
    Command::new("git")
        .arg("-C")
        .arg(bare)
        .args(args)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

struct Req {
    method: String,
    path: String,
    query: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

async fn read_req(s: &mut TcpStream) -> Result<Req> {
    let mut raw: Vec<u8> = Vec::new();
    let mut buf = vec![0u8; 65536];
    let (n, method, target, headers) = loop {
        let k = s.read(&mut buf).await?;
        if k == 0 {
            return Err("closed before the head".into());
        }
        raw.extend_from_slice(&buf[..k]);
        let mut hs = [httparse::EMPTY_HEADER; 96];
        let mut r = httparse::Request::new(&mut hs);
        if let httparse::Status::Complete(n) = r.parse(&raw)? {
            let headers: HashMap<String, String> = r
                .headers
                .iter()
                .map(|h| {
                    (
                        h.name.to_ascii_lowercase(),
                        String::from_utf8_lossy(h.value).to_string(),
                    )
                })
                .collect();
            break (
                n,
                r.method.unwrap_or("GET").to_string(),
                r.path.unwrap_or("/").to_string(),
                headers,
            );
        }
    };
    let mut rest = raw[n..].to_vec();
    let chunked = headers
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    let body = if chunked {
        let mut out = Vec::new();
        loop {
            // a size line
            while !rest.windows(2).any(|w| w == b"\r\n") {
                let k = s.read(&mut buf).await?;
                if k == 0 {
                    return Err("closed mid-chunk".into());
                }
                rest.extend_from_slice(&buf[..k]);
            }
            let at = rest.windows(2).position(|w| w == b"\r\n").unwrap_or(0);
            let line = String::from_utf8_lossy(&rest[..at]).to_string();
            let size = usize::from_str_radix(line.split(';').next().unwrap_or("0").trim(), 16)
                .unwrap_or(0);
            rest.drain(..at + 2);
            while rest.len() < size + 2 {
                let k = s.read(&mut buf).await?;
                if k == 0 {
                    return Err("closed mid-chunk".into());
                }
                rest.extend_from_slice(&buf[..k]);
            }
            if size == 0 {
                break;
            }
            out.extend_from_slice(&rest[..size]);
            rest.drain(..size + 2);
        }
        out
    } else {
        let want: usize = headers
            .get("content-length")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0);
        while rest.len() < want {
            let k = s.read(&mut buf).await?;
            if k == 0 {
                break;
            }
            rest.extend_from_slice(&buf[..k]);
        }
        rest.truncate(want);
        rest
    };
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target, String::new()),
    };
    Ok(Req {
        method,
        path,
        query,
        headers,
        body,
    })
}

async fn answer(
    s: &mut TcpStream,
    status: u16,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<()> {
    let mut head = format!(
        "HTTP/1.1 {status} {}\r\nConnection: close\r\n",
        if status < 300 { "OK" } else { "Status" }
    );
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
    s.write_all(head.as_bytes()).await?;
    s.write_all(body).await?;
    s.flush().await?;
    Ok(())
}

async fn serve(mut s: TcpStream, root: &Path, st: &Arc<Mutex<State>>, token: &str) -> Result<()> {
    let r = read_req(&mut s).await?;
    let git = REPOS
        .iter()
        .any(|repo| r.path.starts_with(&format!("/{repo}.git/")));
    let mut rec = Rec {
        method: r.method.clone(),
        path: r.path.clone(),
        query: r.query.clone(),
        headers: r.headers.clone(),
        body: if git {
            String::new()
        } else {
            String::from_utf8_lossy(&r.body).to_string()
        },
        body_len: r.body.len(),
        authorized: None,
    };
    if git {
        let want = format!(
            "Basic {}",
            fantastic_e2e::value::b64_encode(format!("x-access-token:{token}").as_bytes())
        );
        let ok = r.headers.get("authorization").is_some_and(|a| *a == want);
        rec.authorized = Some(ok);
        st.lock().expect("forge").requests.push(rec);
        if !ok {
            return answer(
                &mut s,
                401,
                &[("WWW-Authenticate".into(), "Basic realm=\"forge\"".into())],
                b"",
            )
            .await;
        }
        let (status, headers, body) = tokio::task::block_in_place(|| http_backend(root, &r));
        return answer(&mut s, status, &headers, &body).await;
    }
    st.lock().expect("forge").requests.push(rec);
    let (status, body) = tokio::task::block_in_place(|| api(root, st, token, &r));
    answer(
        &mut s,
        status,
        &[("Content-Type".into(), "application/json".into())],
        body.to_string().as_bytes(),
    )
    .await
}

fn http_backend(root: &Path, r: &Req) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let mut cmd = Command::new("git");
    cmd.arg("http-backend").env_clear().envs([
        ("PATH", crate::path_var()),
        ("GIT_PROJECT_ROOT", root.display().to_string()),
        ("GIT_HTTP_EXPORT_ALL", "1".into()),
        ("REQUEST_METHOD", r.method.clone()),
        ("PATH_INFO", r.path.clone()),
        ("QUERY_STRING", r.query.clone()),
        ("REMOTE_USER", "x-access-token".into()),
        ("REMOTE_ADDR", "127.0.0.1".into()),
        ("CONTENT_LENGTH", r.body.len().to_string()),
        (
            "CONTENT_TYPE",
            r.headers.get("content-type").cloned().unwrap_or_default(),
        ),
        ("GIT_CONFIG_NOSYSTEM", "1".into()),
        ("HOME", root.display().to_string()),
    ]);
    for k in ["content-encoding", "git-protocol"] {
        if let Some(v) = r.headers.get(k) {
            cmd.env(
                format!("HTTP_{}", k.to_ascii_uppercase().replace('-', "_")),
                v,
            );
        }
    }
    let out = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .and_then(|mut c| {
            if let Some(mut i) = c.stdin.take() {
                use std::io::Write as _;
                let _ = i.write_all(&r.body);
            }
            c.wait_with_output()
        });
    let raw = out.map(|o| o.stdout).unwrap_or_default();
    let (head, body) = match raw.windows(4).position(|w| w == b"\r\n\r\n") {
        Some(at) => (raw[..at].to_vec(), raw[at + 4..].to_vec()),
        None => match raw.windows(2).position(|w| w == b"\n\n") {
            Some(at) => (raw[..at].to_vec(), raw[at + 2..].to_vec()),
            None => (raw.clone(), Vec::new()),
        },
    };
    let mut status = 200;
    let mut headers = Vec::new();
    for line in String::from_utf8_lossy(&head).lines() {
        let (k, v) = line.split_once(':').unwrap_or((line, ""));
        if k.eq_ignore_ascii_case("status") {
            status = v
                .split_whitespace()
                .next()
                .and_then(|x| x.parse().ok())
                .unwrap_or(200);
        } else if !k.is_empty() {
            headers.push((k.to_string(), v.trim().to_string()));
        }
    }
    (status, headers, body)
}

fn squash(root: &Path, pr: &Pr, method: &str) -> std::result::Result<String, String> {
    let bare = bare_of(root, &pr.repo);
    // the scratch index of the three-way merge below (`None`: the repository's own)
    let index = bare.join(format!("forge-merge-{}.index", pr.number));
    let git_with = |idx: Option<&Path>, args: &[&str]| -> std::result::Result<String, String> {
        let mut c = Command::new("git");
        c.arg("-C").arg(&bare).args(args).envs([
            ("GIT_AUTHOR_NAME", "Forge"),
            ("GIT_AUTHOR_EMAIL", "forge@example.invalid"),
            ("GIT_COMMITTER_NAME", "Forge"),
            ("GIT_COMMITTER_EMAIL", "forge@example.invalid"),
        ]);
        if let Some(i) = idx {
            c.env("GIT_INDEX_FILE", i);
        }
        let o = c.output().map_err(|e| e.to_string())?;
        if !o.status.success() {
            return Err(String::from_utf8_lossy(&o.stderr).to_string());
        }
        Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let git = |args: &[&str]| git_with(None, args);
    // the merged tree: a three-way merge of main and the PR's head from their merge base, in a
    // scratch index (`read-tree -m`, which every git has; `merge-tree --write-tree` needs git
    // 2.38); a path both sides changed is a conflict, refused as GitHub refuses one
    let base = git(&["merge-base", "main", &pr.head])?;
    let merged = git_with(
        Some(&index),
        &[
            "read-tree",
            "-m",
            "-i",
            "--aggressive",
            &base,
            "main",
            &pr.head,
        ],
    )
    .and_then(|_| git_with(Some(&index), &["write-tree"]));
    let _ = std::fs::remove_file(&index);
    let tree = merged?;
    let msg = format!("{} (#{})", pr.title, pr.number);
    let mut args = vec!["commit-tree", tree.as_str(), "-p", "main"];
    if method == "merge" {
        args.extend(["-p", pr.head.as_str()]);
    }
    args.extend(["-m", msg.as_str()]);
    let sha = git(&args)?;
    git(&["update-ref", "refs/heads/main", &sha])?;
    Ok(sha)
}

#[allow(clippy::too_many_lines)]
fn api(root: &Path, st: &Arc<Mutex<State>>, token: &str, r: &Req) -> (u16, Value) {
    let (m, p) = (r.method.as_str(), r.path.as_str());
    // the repo the path names (`/repos/<owner>/<name>[/...]`); the first one otherwise
    let repo = REPOS
        .iter()
        .copied()
        .find(|repo| {
            let b = format!("/repos/{repo}");
            p == b || p.starts_with(&format!("{b}/"))
        })
        .unwrap_or(REPO);
    let base = format!("/repos/{repo}");
    // the issue routes and the canned pull request 7 are the first repo's only
    let first = repo == REPO;
    let body: Value = serde_json::from_slice(&r.body).unwrap_or_else(|_| json!({}));
    let rev = |rf: &str| git_out(&bare_of(root, repo), &["rev-parse", "--verify", "-q", rf]);
    let labeled = json!([{"name": "team-ready"}]);
    if m == "GET" && p == "/app" {
        return (
            200,
            json!({"id": APP_ID, "slug": "team-bot", "name": "Team Bot"}),
        );
    }
    if m == "GET" && p == format!("{base}/installation") {
        return (200, json!({"id": 42}));
    }
    if m == "POST" && p == "/app/installations/42/access_tokens" {
        return (
            201,
            json!({"token": token, "expires_at": "2099-01-01T00:00:00Z"}),
        );
    }
    if m == "GET" && p == base {
        return (200, json!({"full_name": repo, "default_branch": "main"}));
    }
    if first && m == "GET" && p == format!("{base}/issues") {
        let extra = st.lock().expect("forge").extra_issues;
        let mut issues = vec![
            json!({"number": ISSUE_NUMBER, "title": ISSUE_TITLE, "state": "open", "labels": labeled}),
        ];
        for i in 1..=extra {
            issues.push(json!({"number": ISSUE_NUMBER + i, "title": format!("{ISSUE_TITLE} {}", i + 1), "state": "open", "labels": labeled}));
        }
        issues.extend(made_issues_listed(st, &r.query));
        return (200, Value::Array(issues));
    }
    if m == "GET" {
        if let Some(a) = branch_facts(&bare_of(root, repo), &base, p) {
            return a;
        }
    }
    if first && (m == "GET" || m == "PATCH") && p == format!("{base}/issues/{ISSUE_NUMBER}") {
        let mut s = st.lock().expect("forge");
        if m == "PATCH" {
            s.closed = match body["state"].as_str() {
                Some(state) => state == "closed",
                None => s.closed,
            };
        }
        let state = if s.closed { "closed" } else { "open" };
        return (
            200,
            json!({"number": ISSUE_NUMBER, "title": ISSUE_TITLE, "state": state, "body": "Please add a greeting.", "labels": labeled,
                   "html_url": format!("https://forge.invalid/{REPO}/issues/{ISSUE_NUMBER}")}),
        );
    }
    if first && m == "GET" && p == format!("{base}/issues/{ISSUE_NUMBER}/comments") {
        let mut all = vec![
            json!({"user": {"login": MAINTAINER}, "created_at": "2026-01-01T00:00:00Z", "body": SPEC}),
        ];
        all.extend(st.lock().expect("forge").comments.iter().cloned());
        return (200, Value::Array(all));
    }
    if first && m == "POST" && p == format!("{base}/issues/{ISSUE_NUMBER}/comments") {
        let mut s = st.lock().expect("forge");
        let id = 1000 + s.comments.len() as u64;
        let c = json!({
            "id": id,
            "node_id": format!("IC_{id}"),
            "url": format!("https://forge.invalid/repos/{REPO}/issues/comments/{id}"),
            "html_url": format!("https://forge.invalid/{REPO}/issues/{ISSUE_NUMBER}#issuecomment-{id}"),
            "issue_url": format!("https://forge.invalid/repos/{REPO}/issues/{ISSUE_NUMBER}"),
            "user": {"login": "team-bot[bot]", "type": "Bot"},
            // as GitHub writes a comment made with an installation token: the app it was made
            // through, and the time it was made (the connector's repeat check reads both, #450)
            "performed_via_github_app": {"id": APP_ID, "slug": "team-bot"},
            "created_at": iso_now(),
            "updated_at": iso_now(),
            "author_association": "NONE",
            "body": body["body"].as_str().unwrap_or(""),
        });
        s.comments.push(c.clone());
        return (201, c);
    }
    if first && m == "GET" && p == format!("{base}/issues/{ISSUE_NUMBER}/events") {
        return (
            200,
            json!([{"event": "labeled", "label": {"name": "team-ready"}, "actor": {"login": MAINTAINER}, "created_at": "2026-01-01T00:00:00Z"}]),
        );
    }
    if m == "GET" && p == format!("{base}/pulls") {
        // the open pull requests, of one head (`owner:branch`) when the query names it
        let head = r
            .query
            .split('&')
            .find_map(|kv| kv.strip_prefix("head="))
            .map(|h| h.replace("%3A", ":").replace("%2F", "/"));
        let branch = head
            .as_deref()
            .map(|h| h.split_once(':').map_or(h, |(_, b)| b).to_string());
        let open: Vec<Value> = st
            .lock()
            .expect("forge")
            .prs
            .values()
            .filter(|pr| {
                pr.repo == repo
                    && pr.state == "open"
                    && branch.as_ref().is_none_or(|b| &pr.head == b)
            })
            .map(|pr| json!({"number": pr.number, "html_url": format!("https://forge.invalid/{repo}/pull/{}", pr.number), "draft": pr.draft, "base": {"ref": pr.base}, "head": {"ref": pr.head}}))
            .collect();
        return (200, Value::Array(open));
    }
    let has7 = st.lock().expect("forge").prs.contains_key(&7);
    if first && m == "GET" && p == format!("{base}/pulls/7") && !has7 {
        return (
            200,
            json!({"number": 7, "state": "open", "draft": true, "head": {"sha": PR_SHA}}),
        );
    }
    if first && m == "GET" && p == format!("{base}/commits/{PR_SHA}/check-runs") {
        return (200, json!({"total_count": 0, "check_runs": []}));
    }
    if first && m == "GET" && p == format!("{base}/pulls/7/reviews") {
        return (200, json!([]));
    }
    if m == "POST" && p == format!("{base}/pulls") {
        let mut s = st.lock().expect("forge");
        let n = 7 + s.prs.len() as u64;
        s.prs.insert(
            n,
            Pr {
                number: n,
                repo: repo.into(),
                head: body["head"].as_str().unwrap_or("").into(),
                base: body["base"].as_str().unwrap_or("main").into(),
                title: body["title"].as_str().unwrap_or("").into(),
                draft: true,
                state: "open".into(),
            },
        );
        return (
            201,
            json!({"number": n, "html_url": format!("https://forge.invalid/{repo}/pull/{n}"), "draft": true}),
        );
    }
    if let Some(rest) = p.strip_prefix(&format!("{base}/pulls/")) {
        let (num, merge) = match rest.strip_suffix("/merge") {
            Some(n) => (n, true),
            None => (rest, false),
        };
        if let Ok(n) = num.parse::<u64>() {
            let pr = st.lock().expect("forge").prs.get(&n).cloned();
            if let Some(pr) = pr.filter(|pr| pr.repo == repo) {
                if m == "GET" && !merge {
                    return (
                        200,
                        json!({"number": pr.number, "state": pr.state, "draft": pr.draft, "node_id": format!("PR_{}", pr.number),
                                        "base": {"ref": pr.base}, "head": {"ref": pr.head, "sha": rev(&format!("refs/heads/{}", pr.head))}}),
                    );
                }
                if m == "PUT" && merge {
                    if pr.draft {
                        return (405, json!({"message": "Pull Request is still a draft"}));
                    }
                    if pr.state != "open" {
                        return (405, json!({"message": "Pull Request is not mergeable"}));
                    }
                    let how = body["merge_method"]
                        .as_str()
                        .unwrap_or("squash")
                        .to_string();
                    return match squash(root, &pr, &how) {
                        Ok(sha) => {
                            if let Some(x) = st.lock().expect("forge").prs.get_mut(&n) {
                                x.state = "closed".into();
                            }
                            (
                                200,
                                json!({"merged": true, "sha": sha, "message": "Pull Request successfully merged"}),
                            )
                        }
                        Err(e) => (500, json!({"message": e})),
                    };
                }
            }
        }
    }
    if let Some(sha) = p
        .strip_prefix(&format!("{base}/commits/"))
        .and_then(|x| x.strip_suffix("/check-runs"))
    {
        if m == "GET" && !sha.is_empty() && sha.chars().all(|c| c.is_ascii_hexdigit()) {
            let s = st.lock().expect("forge");
            let mut runs: Vec<(String, String, Option<String>)> = Vec::new();
            for pr in s.prs.values().filter(|pr| pr.repo == repo) {
                if rev(&format!("refs/heads/{}", pr.head)) == sha {
                    runs = s.checks.get(&pr.head).cloned().unwrap_or_else(|| {
                        vec![("ci".into(), "completed".into(), Some("success".into()))]
                    });
                }
            }
            return (
                200,
                json!({"total_count": runs.len(), "check_runs": runs.iter().map(|(n, s, c)| json!({"name": n, "status": s, "conclusion": c})).collect::<Vec<_>>()}),
            );
        }
    }
    if m == "POST" && p == "/graphql" {
        if body["query"]
            .as_str()
            .unwrap_or("")
            .contains("markPullRequestReadyForReview")
        {
            let id = match &body["variables"]["id"] {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                other => other.to_string(),
            };
            let n = id.strip_prefix("PR_").unwrap_or(&id);
            if let Ok(n) = n.parse::<u64>() {
                if let Some(pr) = st.lock().expect("forge").prs.get_mut(&n) {
                    pr.draft = false;
                    return (
                        200,
                        json!({"data": {"markPullRequestReadyForReview": {"pullRequest": {"id": format!("PR_{n}")}}}}),
                    );
                }
            }
        }
        if let Some(r) = board_mutation(st, &body) {
            return r;
        }
        return (200, json!({"errors": [{"message": "unknown"}]}));
    }
    // the made issues and the epic are the first repo's only: the second has no issue
    if let Some(r) = first.then(|| made_issue(st, &base, m, p, &body)).flatten() {
        return r;
    }
    (404, json!({"message": "Not Found"}))
}

/// `GET {base}/branches/B` (its head) and `GET {base}/compare/C...B` (how B stands to the commit
/// C, the commits since it, oldest first, and the files they changed), read from the bare repo as
/// GitHub answers them; 404 for a branch or a commit it does not have. None for another route.
fn branch_facts(bare: &Path, base: &str, p: &str) -> Option<(u16, Value)> {
    let rev = |r: &str| git_out(bare, &["rev-parse", "--verify", "-q", r]);
    let missing = || Some((404, json!({"message": "Not Found"})));
    if let Some(b) = p.strip_prefix(&format!("{base}/branches/")) {
        let sha = rev(&format!("refs/heads/{b}"));
        if sha.is_empty() {
            return missing();
        }
        return Some((200, json!({"name": b, "commit": {"sha": sha}})));
    }
    let (from, to) = p
        .strip_prefix(&format!("{base}/compare/"))?
        .split_once("...")?;
    let from = rev(&format!("{from}^{{commit}}"));
    let to = rev(&format!("refs/heads/{to}"));
    if from.is_empty() || to.is_empty() {
        return missing();
    }
    let commits: Vec<Value> = git_out(
        bare,
        &[
            "log",
            "--reverse",
            "--format=%H%x09%s",
            &format!("{from}..{to}"),
        ],
    )
    .lines()
    .filter_map(|l| l.split_once('\t'))
    .map(|(sha, subject)| json!({"sha": sha, "commit": {"message": subject}}))
    .collect();
    let files: Vec<Value> = git_out(bare, &["diff", "--name-only", &format!("{from}...{to}")])
        .lines()
        .map(|f| json!({"filename": f}))
        .collect();
    let behind: usize = git_out(bare, &["rev-list", "--count", &format!("{to}..{from}")])
        .parse()
        .unwrap_or(0);
    let status = match (commits.len(), behind) {
        (0, 0) => "identical",
        (_, 0) => "ahead",
        (0, _) => "behind",
        _ => "diverged",
    };
    Some((
        200,
        json!({"status": status, "ahead_by": commits.len(), "behind_by": behind,
               "commits": commits, "files": files}),
    ))
}

/// A made issue as GitHub answers it: with its address and its node id.
fn issue_view(i: &Value) -> Value {
    let n = i["number"].as_u64().unwrap_or(0);
    let mut v = i.clone();
    v["html_url"] = json!(format!("https://forge.invalid/{REPO}/issues/{n}"));
    v["node_id"] = json!(format!("I_{n}"));
    v
}

/// The made issues a listing's query asks for: of its `state` (open when it names none, as
/// GitHub), none when it asks for a label (a made issue has none).
fn made_issues_listed(st: &Arc<Mutex<State>>, query: &str) -> Vec<Value> {
    let of = |k: &str| {
        query
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .find(|(n, _)| *n == k)
            .map(|(_, v)| v.to_string())
    };
    if of("labels").is_some() {
        return Vec::new();
    }
    let state = of("state").unwrap_or_else(|| "open".into());
    st.lock()
        .expect("forge")
        .issues
        .range(FIRST_MADE_ISSUE..)
        .filter(|(_, i)| state == "all" || i["state"] == state.as_str())
        .map(|(_, i)| issue_view(i))
        .collect()
}

/// The `updated_at` of a write to a made issue: now, and always later than the write before it
/// (GitHub's times are whole seconds; two writes of one second would read as none).
fn next_update(s: &mut State) -> String {
    s.updated = now_secs().max(s.updated + 1);
    iso(s.updated)
}

/// The routes of the issues the connector makes, and of the canned epic: create
/// (`POST {base}/issues`), read (`GET {base}/issues/N`), close, reopen or edit (`PATCH
/// {base}/issues/N`, its `state` or `body`). None for another route.
fn made_issue(
    st: &Arc<Mutex<State>>,
    base: &str,
    m: &str,
    p: &str,
    body: &Value,
) -> Option<(u16, Value)> {
    if m == "POST" && p == format!("{base}/issues") {
        let mut s = st.lock().expect("forge");
        let n = FIRST_MADE_ISSUE + s.issues.len() as u64;
        let issue = json!({"number": n, "title": body["title"], "body": body["body"],
                           "state": "open", "labels": [],
                           "user": {"login": "team-bot[bot]", "type": "Bot"},
                           "performed_via_github_app": {"id": APP_ID, "slug": "team-bot"},
                           "created_at": iso_now(), "updated_at": next_update(&mut s)});
        s.issues.insert(n, issue.clone());
        return Some((201, issue_view(&issue)));
    }
    let n = p
        .strip_prefix(&format!("{base}/issues/"))
        .and_then(|x| x.parse::<u64>().ok())?;
    if n == EPIC_NUMBER {
        let epic = json!({"number": n, "title": "An epic", "state": "open", "body": "",
                          "labels": [{"name": "epic"}]});
        return match m {
            "GET" => Some((200, issue_view(&epic))),
            // a close that got past the connector's check: recorded, so a probe sees it
            "PATCH" => {
                st.lock()
                    .expect("forge")
                    .issues
                    .insert(n, json!({"number": n, "patched": body}));
                Some((200, issue_view(&epic)))
            }
            _ => None,
        };
    }
    let mut s = st.lock().expect("forge");
    match m {
        "GET" => Some((200, issue_view(s.issues.get(&n)?))),
        "PATCH" if s.issues.contains_key(&n) => {
            let at = next_update(&mut s);
            let issue = s.issues.get_mut(&n)?;
            issue["updated_at"] = json!(at);
            for k in ["state", "body", "title"] {
                if let Some(v) = body.get(k) {
                    issue[k] = v.clone();
                }
            }
            Some((200, issue_view(issue)))
        }
        _ => None,
    }
}

/// A GraphQL board mutation (add an item to a board, set an item's field): recorded, and
/// answered as GitHub does. None for another query.
fn board_mutation(st: &Arc<Mutex<State>>, body: &Value) -> Option<(u16, Value)> {
    let q = body["query"].as_str().unwrap_or("");
    let vars = body["variables"].clone();
    let mut s = st.lock().expect("forge");
    if q.contains("addProjectV2ItemById") {
        let id = format!("PVTI_{}", s.board.len() + 1);
        s.board.push(("addProjectV2ItemById".into(), vars));
        return Some((
            200,
            json!({"data": {"addProjectV2ItemById": {"item": {"id": id}}}}),
        ));
    }
    if q.contains("updateProjectV2ItemFieldValue") {
        let item = vars["i"].clone();
        s.board.push(("updateProjectV2ItemFieldValue".into(), vars));
        return Some((
            200,
            json!({"data": {"updateProjectV2ItemFieldValue": {"projectV2Item": {"id": item}}}}),
        ));
    }
    None
}

fn run_git(args: &[&str], cwd: Option<&Path>, env: &[(&str, &str)]) -> Result<()> {
    let mut c = Command::new("git");
    c.args(args)
        .envs(env.iter().copied())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0");
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    let o = c.output()?;
    if !o.status.success() {
        return Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&o.stderr)
        )
        .into());
    }
    Ok(())
}

/// `<root>/<repo>.git` (`repo` is `owner/name`): a bare repo that accepts pushes over HTTP.
///
/// # Errors
/// git fails.
pub fn make_bare(root: &Path, repo: &str) -> Result<PathBuf> {
    let bare = bare_of(root, repo);
    std::fs::create_dir_all(bare.parent().unwrap_or(root))?;
    let b = bare.display().to_string();
    run_git(&["init", "-q", "--bare", "-b", "main", &b], None, &[])?;
    run_git(&["-C", &b, "config", "http.receivepack", "true"], None, &[])?;
    Ok(bare)
}

/// A clone of `bare` with one commit on main (a README naming the repo), pushed back (plain
/// file path).
///
/// # Errors
/// git fails.
pub fn seed_clone(bare: &Path, clone: &Path) -> Result<()> {
    let env = [
        ("GIT_AUTHOR_NAME", "Seed"),
        ("GIT_AUTHOR_EMAIL", "seed@example.invalid"),
        ("GIT_COMMITTER_NAME", "Seed"),
        ("GIT_COMMITTER_EMAIL", "seed@example.invalid"),
    ];
    run_git(
        &[
            "clone",
            "-q",
            &bare.display().to_string(),
            &clone.display().to_string(),
        ],
        None,
        &env,
    )?;
    run_git(&["checkout", "-q", "-B", "main"], Some(clone), &env)?;
    let name = bare
        .file_stem()
        .map_or_else(|| NAME.into(), |n| n.to_string_lossy());
    std::fs::write(clone.join("README.md"), format!("# {name}\n"))?;
    run_git(&["add", "-A"], Some(clone), &env)?;
    run_git(&["commit", "-q", "-m", "seed"], Some(clone), &env)?;
    run_git(&["push", "-q", "origin", "main"], Some(clone), &env)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(method: &str, path: &str, body: &str) -> Req {
        Req {
            method: method.into(),
            path: path.into(),
            query: String::new(),
            headers: HashMap::new(),
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn a_posted_issue_comment_is_stored_and_listed_after_the_spec() {
        let st = Arc::new(Mutex::new(State::default()));
        let root = Path::new("/nonexistent");
        let path = format!("/repos/{REPO}/issues/{ISSUE_NUMBER}/comments");
        let (code, c) = api(
            root,
            &st,
            "tok",
            &req("POST", &path, r#"{"body":"result: done"}"#),
        );
        assert_eq!(code, 201);
        assert_eq!(c["body"], "result: done");
        assert!(c["id"].is_u64() && c["html_url"].is_string() && c["user"]["login"].is_string());
        let (code, all) = api(root, &st, "tok", &req("GET", &path, ""));
        assert_eq!(code, 200);
        let all = all.as_array().cloned().unwrap_or_default();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0]["body"], SPEC);
        assert_eq!(all[1]["body"], "result: done");
    }

    #[test]
    fn a_github_time_is_written_as_github_writes_it() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(iso(1_767_323_045), "2026-01-02T03:04:05Z");
        assert_eq!(iso(4_102_444_799), "2099-12-31T23:59:59Z");
    }

    #[test]
    fn a_posted_comment_names_the_app_it_was_made_through_and_when() {
        let st = Arc::new(Mutex::new(State::default()));
        let root = Path::new("/nonexistent");
        let path = format!("/repos/{REPO}/issues/{ISSUE_NUMBER}/comments");
        let (_, c) = api(
            root,
            &st,
            "tok",
            &req("POST", &path, r#"{"body":"result: done"}"#),
        );
        assert_eq!(c["performed_via_github_app"]["id"], APP_ID);
        let (_, app) = api(root, &st, "tok", &req("GET", "/app", ""));
        assert_eq!(app["id"], c["performed_via_github_app"]["id"]);
        let at = c["created_at"].as_str().unwrap_or_default();
        assert!(
            at.len() == 20 && at.ends_with('Z') && at > "2026-01-01T00:00:00Z",
            "{at}"
        );
    }

    #[test]
    fn the_open_issue_closes_and_opens_again() {
        let st = Arc::new(Mutex::new(State::default()));
        let one = format!("/repos/{REPO}/issues/{ISSUE_NUMBER}");
        let state = |m: &str, body: &str| {
            let (code, got) = api(Path::new("/nonexistent"), &st, "tok", &req(m, &one, body));
            (code, got["state"].clone())
        };
        assert_eq!(state("GET", ""), (200, json!("open")));
        assert_eq!(
            state("PATCH", r#"{"state":"closed"}"#),
            (200, json!("closed"))
        );
        assert_eq!(state("GET", ""), (200, json!("closed")));
        assert_eq!(state("PATCH", r#"{"state":"open"}"#), (200, json!("open")));
    }

    #[test]
    fn a_made_issue_is_kept_closed_reopened_and_edited() {
        let st = Arc::new(Mutex::new(State::default()));
        let root = Path::new("/nonexistent");
        let base = format!("/repos/{REPO}/issues");
        let (code, made) = api(
            root,
            &st,
            "tok",
            &req("POST", &base, r##"{"title":"T","body":"- [ ] a"}"##),
        );
        assert_eq!(code, 201);
        assert_eq!(made["number"], FIRST_MADE_ISSUE);
        assert!(made["node_id"].is_string() && made["html_url"].is_string());
        let one = format!("{base}/{FIRST_MADE_ISSUE}");
        let (_, _) = api(
            root,
            &st,
            "tok",
            &req("PATCH", &one, r#"{"state":"closed"}"#),
        );
        let (_, got) = api(root, &st, "tok", &req("GET", &one, ""));
        assert_eq!(got["state"], "closed");
        let (_, _) = api(
            root,
            &st,
            "tok",
            &req("PATCH", &one, r##"{"body":"- [x] a"}"##),
        );
        let (_, got) = api(root, &st, "tok", &req("GET", &one, ""));
        assert_eq!(
            (got["state"].clone(), got["body"].clone()),
            (json!("closed"), json!("- [x] a"))
        );
        let (code, epic) = api(
            root,
            &st,
            "tok",
            &req("GET", &format!("{base}/{EPIC_NUMBER}"), ""),
        );
        assert_eq!(code, 200);
        assert_eq!(epic["labels"][0]["name"], "epic");
        let (code, _) = api(root, &st, "tok", &req("GET", &format!("{base}/99"), ""));
        assert_eq!(code, 404, "an issue nobody made is not found");
    }

    #[test]
    fn a_made_issue_is_listed_by_its_state_names_its_app_and_moves_with_each_write() {
        let st = Arc::new(Mutex::new(State::default()));
        let root = Path::new("/nonexistent");
        let base = format!("/repos/{REPO}/issues");
        let listed = |query: &str| -> Vec<u64> {
            let mut q = req("GET", &base, "");
            q.query = query.into();
            let (_, all) = api(root, &st, "tok", &q);
            all.as_array()
                .into_iter()
                .flatten()
                .filter_map(|i| i["number"].as_u64())
                .collect()
        };
        let (_, made) = api(root, &st, "tok", &req("POST", &base, r#"{"title":"T"}"#));
        assert_eq!(made["performed_via_github_app"]["id"], APP_ID);
        assert_eq!(listed("state=open"), [ISSUE_NUMBER, FIRST_MADE_ISSUE]);
        assert_eq!(
            listed("state=open&labels=team-ready"),
            [ISSUE_NUMBER],
            "it has no label"
        );
        let one = format!("{base}/{FIRST_MADE_ISSUE}");
        let (_, shut) = api(
            root,
            &st,
            "tok",
            &req("PATCH", &one, r#"{"state":"closed"}"#),
        );
        assert_ne!(shut["updated_at"], made["updated_at"], "a write moves it");
        let (_, read) = api(root, &st, "tok", &req("GET", &one, ""));
        assert_eq!(read["updated_at"], shut["updated_at"], "a read does not");
        assert_eq!(listed(""), [ISSUE_NUMBER], "open ones when none is asked");
        assert_eq!(
            listed("state=all&per_page=100"),
            [ISSUE_NUMBER, FIRST_MADE_ISSUE]
        );
    }

    #[test]
    fn a_branch_is_compared_with_a_commit_as_the_bare_repo_holds_them() {
        let root = std::env::temp_dir().join(format!("forge-compare-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bare = make_bare(&root, REPO).expect("a bare repo");
        let clone = root.join("clone");
        seed_clone(&bare, &clone).expect("a seeded clone");
        let st = Arc::new(Mutex::new(State::default()));
        let get = |path: String| api(&root, &st, "tok", &req("GET", &path, ""));
        let (code, main) = get(format!("/repos/{REPO}/branches/main"));
        let seed = main["commit"]["sha"].as_str().unwrap_or("").to_string();
        assert_eq!((code, seed.len()), (200, 40), "{main}");
        let (_, same) = get(format!("/repos/{REPO}/compare/{seed}...main"));
        assert_eq!(same["status"], "identical", "{same}");
        for name in ["one", "two"] {
            std::fs::write(clone.join(format!("{name}.md")), name).expect("a file");
            for args in [
                &["add", "-A"][..],
                &[
                    "-c",
                    "user.name=Seed",
                    "-c",
                    "user.email=seed@example.invalid",
                    "commit",
                    "-q",
                    "-m",
                    name,
                ],
                &["push", "-q", "origin", "main"],
            ] {
                run_git(args, Some(&clone), &[]).expect("git");
            }
        }
        let (code, cmp) = get(format!("/repos/{REPO}/compare/{seed}...main"));
        assert_eq!((code, cmp["status"].clone()), (200, json!("ahead")));
        assert_eq!(
            (cmp["ahead_by"].clone(), cmp["behind_by"].clone()),
            (json!(2), json!(0))
        );
        assert_eq!(
            cmp["commits"][0]["commit"]["message"], "one",
            "oldest first"
        );
        assert_eq!(cmp["commits"][1]["commit"]["message"], "two");
        assert_eq!(
            cmp["files"],
            json!([{"filename": "one.md"}, {"filename": "two.md"}])
        );
        let none = "0".repeat(40);
        assert_eq!(get(format!("/repos/{REPO}/compare/{none}...main")).0, 404);
        assert_eq!(get(format!("/repos/{REPO}/branches/none")).0, 404);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn board_mutations_are_recorded_and_answered() {
        let st = Arc::new(Mutex::new(State::default()));
        let root = Path::new("/nonexistent");
        let add = r#"{"query":"mutation { addProjectV2ItemById(input: {}) { item { id } } }","variables":{"project":"PVT_1","content":"I_100"}}"#;
        let (_, a) = api(root, &st, "tok", &req("POST", "/graphql", add));
        assert_eq!(a["data"]["addProjectV2ItemById"]["item"]["id"], "PVTI_1");
        let set = r#"{"query":"mutation { updateProjectV2ItemFieldValue(input: {}) { projectV2Item { id } } }","variables":{"p":"PVT_1","i":"PVTI_1","f":"PVTF_9","v":"Done"}}"#;
        let (_, b) = api(root, &st, "tok", &req("POST", "/graphql", set));
        assert_eq!(
            b["data"]["updateProjectV2ItemFieldValue"]["projectV2Item"]["id"],
            "PVTI_1"
        );
        let board = st.lock().expect("forge").board.clone();
        assert_eq!(board.len(), 2);
        assert_eq!(board[0].1["content"], "I_100");
        assert_eq!(board[1].1["v"], "Done");
        let (_, other) = api(
            root,
            &st,
            "tok",
            &req("POST", "/graphql", r#"{"query":"query { x }"}"#),
        );
        assert!(other["errors"].is_array(), "{other}");
    }

    #[test]
    fn the_open_pulls_of_a_head_are_listed() {
        let st = Arc::new(Mutex::new(State::default()));
        let root = Path::new("/nonexistent");
        let path = format!("/repos/{REPO}/pulls");
        let (code, pr) = api(
            root,
            &st,
            "tok",
            &req(
                "POST",
                &path,
                r#"{"head":"work/a","base":"main","title":"t"}"#,
            ),
        );
        assert_eq!(code, 201);
        let mut q = req("GET", &path, "");
        q.query = "state=open&head=acme%3Awork%2Fa".into();
        let (_, mine) = api(root, &st, "tok", &q);
        assert_eq!(mine.as_array().map(Vec::len), Some(1), "{mine}");
        assert_eq!(mine[0]["number"], pr["number"]);
        q.query = "state=open&head=acme%3Awork%2Fb".into();
        let (_, other) = api(root, &st, "tok", &q);
        assert_eq!(other, json!([]));
    }

    #[test]
    fn the_second_repo_has_its_own_pulls_and_no_issue() {
        let st = Arc::new(Mutex::new(State::default()));
        let root = Path::new("/nonexistent");
        let (code, repo) = api(
            root,
            &st,
            "tok",
            &req("GET", &format!("/repos/{SECOND_REPO}"), ""),
        );
        assert_eq!(code, 200);
        assert_eq!(repo["full_name"], SECOND_REPO);
        let (code, inst) = api(
            root,
            &st,
            "tok",
            &req("GET", &format!("/repos/{SECOND_REPO}/installation"), ""),
        );
        assert_eq!((code, inst["id"].clone()), (200, json!(42)));
        let (code, pr) = api(
            root,
            &st,
            "tok",
            &req(
                "POST",
                &format!("/repos/{SECOND_REPO}/pulls"),
                r#"{"head":"work/g","base":"main","title":"t"}"#,
            ),
        );
        assert_eq!(code, 201);
        assert!(pr["html_url"]
            .as_str()
            .is_some_and(|u| u.contains(SECOND_REPO)));
        let (_, second) = api(
            root,
            &st,
            "tok",
            &req("GET", &format!("/repos/{SECOND_REPO}/pulls"), ""),
        );
        assert_eq!(second.as_array().map(Vec::len), Some(1), "{second}");
        let (_, first) = api(
            root,
            &st,
            "tok",
            &req("GET", &format!("/repos/{REPO}/pulls"), ""),
        );
        assert_eq!(first, json!([]), "a pull request stays on its own repo");
        let n = pr["number"].as_u64().unwrap_or(0);
        let (code, _) = api(
            root,
            &st,
            "tok",
            &req("GET", &format!("/repos/{REPO}/pulls/{n}"), ""),
        );
        assert_eq!(
            code, 404,
            "the first repo does not answer the second's pull request"
        );
        let (code, _) = api(
            root,
            &st,
            "tok",
            &req(
                "GET",
                &format!("/repos/{SECOND_REPO}/issues/{ISSUE_NUMBER}"),
                "",
            ),
        );
        assert_eq!(code, 404, "the second repo has no issue");
        let (code, _) = api(
            root,
            &st,
            "tok",
            &req(
                "POST",
                &format!("/repos/{SECOND_REPO}/issues"),
                r#"{"title":"T","body":"b"}"#,
            ),
        );
        assert_eq!(code, 404, "nor does it make one");
        let (code, _) = api(
            root,
            &st,
            "tok",
            &req(
                "GET",
                &format!("/repos/{SECOND_REPO}/issues/{EPIC_NUMBER}"),
                "",
            ),
        );
        assert_eq!(code, 404, "the epic is the first repo's");
    }
}

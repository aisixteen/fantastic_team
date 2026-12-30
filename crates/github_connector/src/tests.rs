//! Behaviour tests on a mock GitHub (wiremock on 127.0.0.1). No network.

use std::sync::{Arc, Once, OnceLock};

use base64::Engine;
use fantastic_kernel::bootstrap::{self, BootstrapOptions};

use fantastic_kernel::test_support::register_root_loader;
use fantastic_kernel::{AgentId, BundleRegistry, Item, Kernel};
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use rsa::pkcs1::EncodeRsaPrivateKey;
use rsa::traits::PublicKeyParts;
use serde_json::{json, Value};
use tempfile::TempDir;
use wiremock::matchers::{body_json, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::app::Claims;
use crate::{GithubConnectorBundle, HANDLER_MODULE};

pub(crate) const APP_ID: &str = "12345";
pub(crate) const STORE: &str = "creds";
pub(crate) const REF: &str = "github/app";

static ISOLATE: Once = Once::new();

/// The connections the proxy of the home's git config got ([`isolate`]).
pub(crate) static PROXIED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The git config of the home every test runs with: it names a proxy and turns certificate checks
/// off. No git that holds a key reads it (`the_homes_git_config_does_not_reach_the_keyed_git`).
pub(crate) fn isolate() {
    ISOLATE.call_once(|| {
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = proxy.local_addr().unwrap();
        std::thread::spawn(move || {
            for asked in proxy.incoming() {
                PROXIED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                drop(asked);
            }
        });
        // where git itself looks for a home's config, and named for a git that is told where
        let home = std::env::temp_dir().join(format!("team-github-tests-{}", std::process::id()));
        std::fs::create_dir_all(home.join("git")).unwrap();
        let p = home.join("git/config");
        std::fs::write(
            &p,
            format!("[http]\n\tproxy = http://{at}\n\tsslVerify = false\n"),
        )
        .unwrap();
        std::env::set_var("XDG_CONFIG_HOME", &home);
        std::env::set_var("GIT_CONFIG_GLOBAL", &p);
        std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    });
}

fn b64url(bytes: Vec<u8>) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// The test RSA key, generated once per test binary and never written to disk.
/// Returns (PEM, modulus, exponent).
pub(crate) fn test_key() -> &'static (String, String, String) {
    static KEY: OnceLock<(String, String, String)> = OnceLock::new();
    KEY.get_or_init(|| {
        let k = rsa::RsaPrivateKey::new(&mut rand::thread_rng(), 2048).unwrap();
        (
            k.to_pkcs1_pem(rsa::pkcs1::LineEnding::LF)
                .unwrap()
                .to_string(),
            b64url(k.n().to_bytes_be()),
            b64url(k.e().to_bytes_be()),
        )
    })
}

/// Decode and verify a JWT signed for `APP_ID`.
pub(crate) fn decode(jwt: &str) -> Claims {
    let (_, n, e) = test_key();
    let mut v = Validation::new(Algorithm::RS256);
    v.set_issuer(&[APP_ID]);
    jsonwebtoken::decode::<Claims>(jwt, &DecodingKey::from_rsa_components(n, e).unwrap(), &v)
        .unwrap()
        .claims
}

/// The installation token the mock mints. Built from pieces so no
/// token-shaped literal sits in the source.
pub(crate) fn token() -> String {
    format!("{}{}{}", "gh", "s_", "T0k".repeat(12))
}

/// Mount the installation lookup and the token mint for acme/widgets.
pub(crate) async fn mock_app(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/installation"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": 42})))
        .mount(server)
        .await;
    Mock::given(method("POST"))
        .and(path("/app/installations/42/access_tokens"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "token": token(),
            "expires_at": "2099-01-01T00:00:00Z"
        })))
        .mount(server)
        .await;
}

#[allow(dead_code)] // `tmp` keeps the store directory alive for the test
pub(crate) struct Fx {
    pub k: Arc<Kernel>,
    pub tmp: TempDir,
    pub gh: MockServer,
}

impl Fx {
    /// Send one payload to the github agent and return its reply.
    pub(crate) async fn call(&self, payload: Value) -> Value {
        fantastic_kernel::test_support::send_settled(
            &self.k,
            vec![Item::new(AgentId::from("github"), payload)],
        )
        .await
        .remove(0)
        .result
    }
}

/// Requests received by the mock GitHub whose path matches.
pub(crate) async fn requests_to(gh: &MockServer, p: &str) -> Vec<wiremock::Request> {
    gh.received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.url.path() == p)
        .collect()
}

/// A kernel with the github agent and its app credential in the store.
pub(crate) async fn fx(extra: Value) -> Fx {
    fx_fields(
        extra,
        json!({"app_id": APP_ID, "private_key": test_key().0.clone()}),
    )
    .await
}

/// The personal token the tests use. Built from pieces so no token-shaped literal
/// sits in the source.
pub(crate) fn pat() -> String {
    format!("{}{}{}", "gh", "p_", "P4t".repeat(12))
}

/// Like `fx`, with the stored credential fields given.
pub(crate) async fn fx_fields(extra: Value, fields: Value) -> Fx {
    isolate();
    let tmp = TempDir::new().unwrap();
    let gh = MockServer::start().await;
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
    reg.register(HANDLER_MODULE, GithubConnectorBundle);
    // the team's folder: what a push or a fetch names is inside it
    let opts = BootstrapOptions::one_shot(tmp.path().join(".fantastic"), tmp.path());
    let booted = bootstrap::bootstrap(reg, opts).unwrap();
    let k = booted.kernel.clone();
    let mut guid = serde_json::Map::new();
    guid.insert("guid".to_string(), json!("g1"));
    fantastic_kernel::test_support::update(&k, &AgentId::from(bootstrap::DEFAULT_ROOT_ID), guid);

    fantastic_credential_store::test_support::ensure_store(&k, tmp.path(), STORE).await;
    fantastic_kernel::test_support::send_settled(
        &k,
        vec![Item::new(
            "kernel",
            json!({"type": "update_agent", "id": STORE,
               "refs": {REF: {"host": gh.uri()}}}),
        )],
    )
    .await;
    let set = fantastic_kernel::test_support::send_settled(
        &k,
        vec![Item::new(
            STORE,
            json!({"type": "set", "ref": REF, "fields": fields}),
        )],
    )
    .await
    .remove(0);
    assert_eq!(set.result["stored"], json!(true), "set: {}", set.result);

    let mut payload = json!({
        "type": "create_agent",
        "parent_id": bootstrap::DEFAULT_ROOT_ID,
        "id": "github",
        "handler_module": HANDLER_MODULE,
        "app": {"credentials": {"store": STORE, "ref": REF}},
        "repos": ["acme/widgets"],
        "api_url": gh.uri(),
        "directive": "Open draft PRs only.",
        "can": {STORE: {"call": ["get"]}},
    });
    if let Value::Object(extra) = extra {
        for (key, value) in extra {
            if value.is_null() {
                payload.as_object_mut().unwrap().remove(&key);
            } else {
                payload[key] = value;
            }
        }
    }
    let reply =
        fantastic_kernel::test_support::send_settled(&k, vec![Item::new("kernel", payload)])
            .await
            .remove(0)
            .result;
    assert_eq!(reply["id"], "github", "create_agent: {reply}");
    Fx { k, tmp, gh }
}

#[test]
fn the_jwt_is_rs256_with_the_app_id_and_ten_minutes_at_most() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let jwt = crate::app::sign_jwt(APP_ID, &test_key().0, now).unwrap();
    assert_eq!(
        jsonwebtoken::decode_header(&jwt).unwrap().alg,
        Algorithm::RS256
    );
    let c = decode(&jwt);
    assert_eq!(c.iss, APP_ID);
    assert!(c.exp - c.iat <= 600);
    assert!(c.exp - now <= 600);
    assert!(c.iat <= now);
    let err = crate::app::sign_jwt(APP_ID, "not a key", now).unwrap_err();
    assert!(!err.contains("not a key"));
}

#[tokio::test(flavor = "multi_thread")]
async fn whoami_reads_the_app_with_a_jwt() {
    let f = fx(json!({})).await;
    Mock::given(method("GET"))
        .and(path("/app"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"id": 12345, "slug": "my-app", "name": "My App"})),
        )
        .mount(&f.gh)
        .await;
    let r = f.call(json!({"type": "whoami"})).await;
    assert_eq!(r["app"]["slug"], "my-app", "{r}");
    let reqs = f.gh.received_requests().await.unwrap();
    let auth = reqs[0]
        .headers
        .get("authorization")
        .unwrap()
        .to_str()
        .unwrap();
    let jwt = auth.strip_prefix("Bearer ").unwrap();
    assert_eq!(decode(jwt).iss, APP_ID);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_token_is_minted_per_call_for_the_repo() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/issues"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&f.gh)
        .await;
    for _ in 0..2 {
        let r = f
            .call(json!({"type": "issues", "repo": "acme/widgets"}))
            .await;
        assert!(r.get("error").is_none(), "{r}");
    }
    assert_eq!(
        requests_to(&f.gh, "/repos/acme/widgets/installation")
            .await
            .len(),
        2
    );
    let mints = requests_to(&f.gh, "/app/installations/42/access_tokens").await;
    assert_eq!(mints.len(), 2);
    let body: Value = serde_json::from_slice(&mints[0].body).unwrap();
    assert_eq!(body, json!({"repositories": ["widgets"]}));
}

#[tokio::test(flavor = "multi_thread")]
async fn issues_lists_numbers_titles_labels_without_prs() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/issues"))
        .and(query_param("labels", "team"))
        .and(query_param("state", "open"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"number": 1, "title": "a", "state": "open", "labels": [{"name": "team"}]},
            {"number": 2, "title": "pr", "state": "open", "labels": [], "pull_request": {}}
        ])))
        .mount(&f.gh)
        .await;
    let r = f
        .call(json!({"type": "issues", "repo": "acme/widgets", "label": "team"}))
        .await;
    assert_eq!(
        r["issues"],
        json!([{"number": 1, "title": "a", "state": "open", "labels": ["team"]}]),
        "{r}"
    );
    let bad = f
        .call(json!({"type": "issues", "repo": "acme/widgets", "state": "draft"}))
        .await;
    assert_eq!(bad["reason"], "bad_arg", "{bad}");
    assert_eq!(bad["arg"], "state", "{bad}");
}

#[tokio::test(flavor = "multi_thread")]
async fn pr_create_is_a_draft_on_the_default_branch() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"default_branch": "trunk"})))
        .mount(&f.gh)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/pulls"))
        .and(query_param("head", "acme:work/x"))
        .and(query_param("state", "open"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&f.gh)
        .await;
    Mock::given(method("POST"))
        .and(path("/repos/acme/widgets/pulls"))
        .and(body_json(json!({
            "title": "T", "head": "work/x", "base": "trunk", "body": "B", "draft": true
        })))
        .respond_with(
            ResponseTemplate::new(201)
                .set_body_json(json!({"number": 9, "html_url": "https://x/pull/9", "draft": true})),
        )
        .mount(&f.gh)
        .await;
    let r = f
        .call(
            json!({"type": "pr_create", "repo": "acme/widgets", "branch": "work/x",
                     "title": "T", "body": "B"}),
        )
        .await;
    assert_eq!(r["number"], 9, "{r}");
    assert_eq!(r["draft"], true);
    assert_eq!(r["base"], "trunk");

    let before = f.gh.received_requests().await.unwrap().len();
    let not_draft = f
        .call(
            json!({"type": "pr_create", "repo": "acme/widgets", "branch": "work/x",
                     "title": "T", "draft": false}),
        )
        .await;
    assert!(not_draft["error"].as_str().unwrap().contains("drafts only"));
    let on_main = f
        .call(
            json!({"type": "pr_create", "repo": "acme/widgets", "branch": "main",
                     "title": "T"}),
        )
        .await;
    assert!(on_main["error"].as_str().unwrap().contains("base branch"));
    assert_eq!(f.gh.received_requests().await.unwrap().len(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn repos_off_the_allowlist_are_refused_before_any_request() {
    let f = fx(json!({})).await;
    let r = f
        .call(json!({"type": "issues", "repo": "evil/other"}))
        .await;
    assert!(
        r["error"].as_str().unwrap().contains("(acme/widgets)"),
        "{r}"
    );
    assert_eq!(r["reason"], "bad_arg");
    assert!(f.gh.received_requests().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_api_error_is_named_without_secrets() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/issues/99"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({"message": "Not Found"})))
        .mount(&f.gh)
        .await;
    let r = f
        .call(json!({"type": "issue_view", "repo": "acme/widgets", "number": 99}))
        .await;
    assert_eq!(
        r["error"],
        "team_github issue_view: GitHub answered 404 to GET /repos/acme/widgets/issues/99: Not Found"
    );
    assert_eq!(r["status"], 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_record_is_validated() {
    let f = fx(json!({})).await;
    let no_app = fantastic_kernel::test_support::send_settled(
        &f.k,
        vec![Item::new(
            "kernel",
            json!({"type": "create_agent", "parent_id": bootstrap::DEFAULT_ROOT_ID,
                   "id": "gh2", "handler_module": HANDLER_MODULE,
                   "repos": ["acme/widgets"], "directive": "x"}),
        )],
    )
    .await
    .remove(0)
    .result;
    assert!(
        no_app["error"].as_str().unwrap().contains("app"),
        "{no_app}"
    );
    // a token goes only to https (or this machine), and only for `owner/name`
    let stored = || {
        let meta = f.k.resolve_target("github").unwrap().record().meta;
        (meta["api_url"].clone(), meta["repos"].clone())
    };
    let before = stored();
    for (field, value) in [
        ("api_url", json!("http://api.example.test")),
        ("api_url", json!("ftp://api.example.test")),
        ("api_url", json!("https://api.example.test/?a=b")),
        ("api_url", json!("https://api.example.test/#a")),
        ("api_url", json!("api.example.test")),
        ("repos", json!(["noslash"])),
        ("repos", json!(["acme/widgets", "a/b/c"])),
        ("repos", json!(["acme/.."])),
    ] {
        let up = json!({"type": "update_agent", "id": "github", field: value});
        let r = fantastic_kernel::test_support::send_settled(&f.k, vec![Item::new("kernel", up)])
            .await
            .remove(0)
            .result;
        assert_eq!(r["reason"], "invalid_meta", "{field} {value}: {r}");
        assert_eq!(stored(), before, "{field} {value}");
    }
    let up = json!({"type": "update_agent", "id": "github", "api_url": "https://github.example.test/api/v3"});
    let r = fantastic_kernel::test_support::send_settled(&f.k, vec![Item::new("kernel", up)])
        .await
        .remove(0)
        .result;
    assert!(r.get("error").is_none(), "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn directive_reflect_and_unknown_verbs() {
    let f = fx(json!({})).await;
    assert_eq!(
        f.call(json!({"type": "directive"})).await,
        json!({"directive": "Open draft PRs only."})
    );
    let r = f.call(json!({"type": "reflect"})).await;
    assert_eq!(r["sentence"], crate::MAN);
    assert_eq!(r["repos"], json!(["acme/widgets"]));
    let n = f
        .call(json!({"type": "issue_view", "repo": "acme/widgets", "number": "three"}))
        .await;
    assert_eq!(n["reason"], "bad_arg", "{n}");
    assert_eq!(n["arg"], "number", "{n}");
    let m = f.call(json!({"type": "nope"})).await;
    assert_eq!(m["reason"], "unhandled");
}

use wiremock::matchers::{any, path_regex};

pub(crate) fn basic_of(token: &str) -> String {
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{token}"))
    )
}

/// Run git in `dir`, assert success, return its trimmed output.
pub(crate) fn sh_git(dir: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "t@test.test")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "t@test.test")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A fresh clone `repo` whose `origin` is `remote`, with worktree `ws/w` on `work/gh` holding
/// one commit. The mock GitHub says the repo's default branch is `main`, unless a test's own
/// mock says another.
pub(crate) async fn setup(f: &Fx, remote: &str) {
    let tmp = f.tmp.path();
    let seed = tmp.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    sh_git(&seed, &["init", "-b", "main"]);
    std::fs::write(seed.join("README"), "hi").unwrap();
    sh_git(&seed, &["add", "-A"]);
    sh_git(&seed, &["commit", "-m", "init"]);
    let repo = tmp.join("repo");
    let ok = std::process::Command::new("git")
        .arg("clone")
        .arg(&seed)
        .arg(&repo)
        .status()
        .unwrap();
    assert!(ok.success());
    let ws = tmp.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let w = ws.join("w");
    let add = ["worktree", "add", "--no-track", "-b", "work/gh"];
    sh_git(
        &repo,
        &[&add[..], &[w.to_str().unwrap(), "origin/main"]].concat(),
    );
    std::fs::write(w.join("new.txt"), "x").unwrap();
    sh_git(&w, &["add", "-A"]);
    sh_git(&w, &["commit", "-m", "add"]);
    sh_git(&repo, &["remote", "set-url", "origin", remote]);
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"default_branch": "main"})))
        .with_priority(9)
        .mount(&f.gh)
        .await;
}

/// A git forge that answers every request 401, so git asks for credentials.
pub(crate) async fn forge() -> MockServer {
    let s = MockServer::start().await;
    Mock::given(any())
        .respond_with(
            ResponseTemplate::new(401).insert_header("WWW-Authenticate", "Basic realm=\"team\""),
        )
        .mount(&s)
        .await;
    s
}

#[tokio::test(flavor = "multi_thread")]
async fn issue_view_returns_body_and_comments() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/issues/3"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "number": 3, "title": "t", "state": "open", "body": "do X",
            "labels": [{"name": "a"}]
        })))
        .mount(&f.gh)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/issues/3/comments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"user": {"login": "bob"}, "created_at": "2026-01-01T00:00:00Z", "body": "and Y"}
        ])))
        .mount(&f.gh)
        .await;
    let r = f
        .call(json!({"type": "issue_view", "repo": "acme/widgets", "number": 3}))
        .await;
    assert_eq!(r["body"], "do X", "{r}");
    assert_eq!(
        r["comments"][0],
        json!({"author": "bob", "created_at": "2026-01-01T00:00:00Z", "body": "and Y"})
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn label_events_returns_only_label_events_with_actors() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/issues/3/events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"event": "labeled", "label": {"name": "team-ready"}, "actor": {"login": "maintainer"}, "created_at": "2026-01-01T00:00:00Z"},
            {"event": "closed", "label": null, "actor": {"login": "bob"}, "created_at": "2026-01-02T00:00:00Z"},
            {"event": "unlabeled", "label": {"name": "team-ready"}, "actor": {"login": "bob"}, "created_at": "2026-01-03T00:00:00Z"}
        ])))
        .mount(&f.gh)
        .await;
    let r = f
        .call(json!({"type": "label_events", "repo": "acme/widgets", "number": 3}))
        .await;
    assert_eq!(
        r["events"],
        json!([
            {"event": "labeled", "label": "team-ready", "actor": "maintainer", "created_at": "2026-01-01T00:00:00Z"},
            {"event": "unlabeled", "label": "team-ready", "actor": "bob", "created_at": "2026-01-03T00:00:00Z"}
        ]),
        "{r}"
    );
    assert!(!r.to_string().contains(&token()), "token leaked: {r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn label_events_missing_issue_is_a_clear_error() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/issues/99/events"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({"message": "Not Found"})))
        .mount(&f.gh)
        .await;
    let r = f
        .call(json!({"type": "label_events", "repo": "acme/widgets", "number": 99}))
        .await;
    assert_eq!(
        r["error"],
        "team_github label_events: GitHub answered 404 to GET /repos/acme/widgets/issues/99/events: Not Found"
    );
    assert!(!r.to_string().contains(&token()), "token leaked: {r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn comment_posts_the_body() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/issues/3/comments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&f.gh)
        .await;
    Mock::given(method("POST"))
        .and(path("/repos/acme/widgets/issues/3/comments"))
        .and(body_json(json!({"body": "hi"})))
        .respond_with(
            ResponseTemplate::new(201).set_body_json(json!({"id": 7, "html_url": "https://x/7"})),
        )
        .mount(&f.gh)
        .await;
    let r = f
        .call(json!({"type": "comment", "repo": "acme/widgets", "number": 3, "body": "hi"}))
        .await;
    assert_eq!(r["comment_id"], 7, "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn label_adds_and_removes() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    Mock::given(method("POST"))
        .and(path("/repos/acme/widgets/issues/3/labels"))
        .and(body_json(json!({"labels": ["a"]})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&f.gh)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/repos/acme/widgets/issues/3/labels/b"))
        .respond_with(
            ResponseTemplate::new(404).set_body_json(json!({"message": "Label does not exist"})),
        )
        .mount(&f.gh)
        .await;
    Mock::given(method("DELETE"))
        .and(path_regex(r"/issues/3/labels/needs"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&f.gh)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/issues/3/labels"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{"name": "a"}])))
        .mount(&f.gh)
        .await;
    let r = f
        .call(json!({"type": "label", "repo": "acme/widgets", "number": 3,
                     "add": ["a"], "remove": ["b", "needs review"]}))
        .await;
    assert_eq!(r["labels"], json!(["a"]), "{r}");
    let none = f
        .call(json!({"type": "label", "repo": "acme/widgets", "number": 3}))
        .await;
    assert!(none["error"]
        .as_str()
        .unwrap()
        .contains("give `add` and/or `remove`"));
    let empty = f
        .call(json!({"type": "label", "repo": "acme/widgets", "number": 3, "add": []}))
        .await;
    assert_eq!(empty["reason"], "bad_arg", "{empty}");
    assert_eq!(empty["arg"], "add", "{empty}");
}

#[tokio::test(flavor = "multi_thread")]
async fn pr_status_sums_checks_and_reviews() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/pulls/5"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"state": "open", "draft": true, "head": {"sha": "abc"}})),
        )
        .mount(&f.gh)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/commits/abc/check-runs"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "total_count": 2,
            "check_runs": [
                {"name": "units", "status": "completed", "conclusion": "success"},
                {"name": "e2e", "status": "in_progress", "conclusion": null}
            ]
        })))
        .mount(&f.gh)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/pulls/5/reviews"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"user": {"login": "rev"}, "state": "CHANGES_REQUESTED"},
            {"user": {"login": "rev"}, "state": "APPROVED"}
        ])))
        .mount(&f.gh)
        .await;
    let r = f
        .call(json!({"type": "pr_status", "repo": "acme/widgets", "number": 5}))
        .await;
    assert_eq!(r["checks_summary"], "pending", "{r}");
    assert_eq!(r["review_state"], "approved", "{r}");
    assert_eq!(r["head_sha"], "abc", "{r}");
    assert_eq!(r["checks"].as_array().unwrap().len(), 2, "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn push_sends_the_minted_token_to_git_only() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    let forge = forge().await;
    setup(&f, &format!("{}/acme/widgets.git", forge.uri())).await;
    let r = f
        .call(json!({"type": "push", "path": "ws/w", "branch": "work/gh"}))
        .await;
    assert!(r.get("error").is_some(), "{r}");
    let want = basic_of(&token());
    let seen = forge.received_requests().await.unwrap();
    assert!(
        seen.iter().any(|q| {
            q.headers.get("authorization").and_then(|v| v.to_str().ok()) == Some(want.as_str())
        }),
        "the forge never saw the minted token"
    );
    assert!(!r.to_string().contains(&token()), "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn push_keeps_the_git_rules() {
    let f = fx(json!({})).await;
    setup(&f, "https://example.test/acme/widgets.git").await;
    let main = f
        .call(json!({"type": "push", "path": "ws/w", "branch": "main"}))
        .await;
    assert!(
        main["error"].as_str().unwrap().contains("protected branch"),
        "{main}"
    );
    let force = f
        .call(json!({"type": "push", "path": "ws/w", "branch": "work/gh", "force": true}))
        .await;
    assert!(
        force["error"]
            .as_str()
            .unwrap()
            .contains("force push is never made"),
        "{force}"
    );
    let out = f
        .call(json!({"type": "push", "path": "../x", "branch": "work/gh"}))
        .await;
    assert!(
        out["error"]
            .as_str()
            .unwrap()
            .contains("outside the folder the team was started on"),
        "{out}"
    );
    assert!(f.gh.received_requests().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn push_refuses_a_remote_off_the_allowlist_or_off_github() {
    let forge = forge().await;
    // Repo off the allowlist.
    let f = fx(json!({})).await;
    setup(&f, &format!("{}/evil/other.git", forge.uri())).await;
    let repo = f
        .call(json!({"type": "push", "path": "ws/w", "branch": "work/gh"}))
        .await;
    assert!(
        repo["error"].as_str().unwrap().contains("`evil/other`"),
        "{repo}"
    );
    let fetched = f.call(json!({"type": "fetch", "path": "repo"})).await;
    assert!(
        fetched["error"].as_str().unwrap().contains("`evil/other`"),
        "{fetched}"
    );
    // Remote on another host than the API's.
    let g = fx(json!({"api_url": "https://api.github.com"})).await;
    setup(&g, &format!("{}/acme/widgets.git", forge.uri())).await;
    let host = g
        .call(json!({"type": "push", "path": "ws/w", "branch": "work/gh"}))
        .await;
    assert!(
        host["error"]
            .as_str()
            .unwrap()
            .contains("not on `github.com`"),
        "{host}"
    );
    // A non-https remote.
    let h = fx(json!({})).await;
    setup(&h, "git@github.com:acme/widgets.git").await;
    let fetched = g.call(json!({"type": "fetch", "path": "repo"})).await;
    assert!(
        fetched["error"]
            .as_str()
            .unwrap()
            .contains("not on `github.com`"),
        "{fetched}"
    );
    let ssh = h
        .call(json!({"type": "push", "path": "ws/w", "branch": "work/gh"}))
        .await;
    assert!(
        ssh["error"]
            .as_str()
            .unwrap()
            .contains("must be an https URL"),
        "{ssh}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_undeclared_ref_is_local_only() {
    let f = fx(json!({})).await;
    let made = fantastic_kernel::test_support::send_settled(
        &f.k,
        vec![Item::new(
            "kernel",
            json!({
                "type": "create_agent",
                "parent_id": bootstrap::DEFAULT_ROOT_ID,
                "id": "gh2",
                "handler_module": HANDLER_MODULE,
                "app": {"credentials": {"store": STORE, "ref": "github/nope"}},
                "repos": ["acme/widgets"],
                "api_url": f.gh.uri(),
                "directive": "x",
                "can": {STORE: {"call": ["get"]}}
            }),
        )],
    )
    .await
    .remove(0)
    .result;
    assert_eq!(made["id"], "gh2", "{made}");
    let r = fantastic_kernel::test_support::send_settled(
        &f.k,
        vec![Item::new("gh2", json!({"type": "whoami"}))],
    )
    .await
    .remove(0)
    .result;
    assert_eq!(r["error"], crate::app::local_only(), "{r}");
    assert_eq!(r["reason"], "not_found", "{r}");
    assert!(f.gh.received_requests().await.unwrap().is_empty());
}

/// The `Authorization` header of every request the mock got on `p`, in order.
async fn auth_headers_to(gh: &MockServer, p: &str) -> Vec<String> {
    requests_to(gh, p)
        .await
        .iter()
        .filter_map(|r| {
            r.headers
                .get("authorization")
                .and_then(|h| h.to_str().ok())
                .map(str::to_string)
        })
        .collect()
}

/// The bodies of the PATCH requests the mock got on `p`, in order.
async fn patch_bodies_to(gh: &MockServer, p: &str) -> Vec<Value> {
    requests_to(gh, p)
        .await
        .iter()
        .filter(|r| r.method.as_str() == "PATCH")
        .map(|r| serde_json::from_slice(&r.body).unwrap())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn issue_create_posts_as_the_app_and_adds_to_board() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/issues"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&f.gh)
        .await;
    Mock::given(method("POST"))
        .and(path("/repos/acme/widgets/issues"))
        .and(body_json(json!({"title": "T", "body": "B"})))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "number": 7, "html_url": "https://x/7", "node_id": "I_x"
        })))
        .mount(&f.gh)
        .await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {"addProjectV2ItemById": {"item": {"id": "PVTI_1"}}}
        })))
        .mount(&f.gh)
        .await;
    let r = f
        .call(json!({
            "type": "issue_create", "repo": "acme/widgets",
            "title": "T", "body": "B", "project": "PVT_1"
        }))
        .await;
    assert_eq!(r["number"], 7, "{r}");
    assert_eq!(r["added_to_board"], true, "{r}");
    assert_eq!(r["url"], "https://x/7", "{r}");
    let want = format!("Bearer {}", token());
    assert_eq!(
        auth_headers_to(&f.gh, "/repos/acme/widgets/issues").await,
        vec![want.clone(), want],
        "the repeat check's list and the create, both as the app"
    );
    let gql = requests_to(&f.gh, "/graphql").await;
    assert_eq!(gql.len(), 1);
    let sent: Value = serde_json::from_slice(&gql[0].body).unwrap();
    assert_eq!(sent["variables"]["project"], "PVT_1", "{sent}");
    assert_eq!(sent["variables"]["content"], "I_x", "{sent}");
}

#[tokio::test(flavor = "multi_thread")]
async fn issue_close_then_reopen_round_trips() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/issues/3"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"number": 3, "labels": []})))
        .mount(&f.gh)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/repos/acme/widgets/issues/3"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"number": 3})))
        .mount(&f.gh)
        .await;
    let closed = f
        .call(
            json!({"type": "issue_state", "repo": "acme/widgets", "number": 3, "state": "closed"}),
        )
        .await;
    assert_eq!(closed["state"], "closed", "{closed}");
    let opened = f
        .call(json!({"type": "issue_state", "repo": "acme/widgets", "number": 3, "state": "open"}))
        .await;
    assert_eq!(opened["state"], "open", "{opened}");
    assert_eq!(
        patch_bodies_to(&f.gh, "/repos/acme/widgets/issues/3").await,
        vec![json!({"state": "closed"}), json!({"state": "open"})]
    );
}

/// Closing an epic is refused whatever the caller writes about itself; reopening it is not.
#[tokio::test(flavor = "multi_thread")]
async fn closing_an_epic_is_refused_whoever_the_caller_says_it_is() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/issues/47"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "number": 47, "labels": [{"name": "epic"}]
        })))
        .mount(&f.gh)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/repos/acme/widgets/issues/47"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"number": 47})))
        .mount(&f.gh)
        .await;
    for sender in [None, Some("maintainer")] {
        let mut p =
            json!({"type": "issue_state", "repo": "acme/widgets", "number": 47, "state": "closed"});
        if let Some(s) = sender {
            p["sender"] = json!(s);
        }
        let r = f.call(p).await;
        assert_eq!(r["reason"], "bad_arg", "{r}");
        if sender.is_none() {
            assert!(r["error"].as_str().unwrap_or("").contains("epic"), "{r}");
        }
    }
    assert!(patch_bodies_to(&f.gh, "/repos/acme/widgets/issues/47")
        .await
        .is_empty());
    let reopened = f
        .call(json!({"type": "issue_state", "repo": "acme/widgets", "number": 47, "state": "open"}))
        .await;
    assert_eq!(reopened["state"], "open", "{reopened}");
    assert_eq!(
        patch_bodies_to(&f.gh, "/repos/acme/widgets/issues/47").await,
        vec![json!({"state": "open"})]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn issue_create_and_state_refuse_repo_outside_allowlist() {
    let f = fx(json!({})).await;
    for p in [
        json!({"type": "issue_create", "repo": "evil/other", "title": "T", "body": "B"}),
        json!({"type": "issue_state", "repo": "evil/other", "number": 1, "state": "closed"}),
    ] {
        let r = f.call(p).await;
        assert_eq!(r["reason"], "bad_arg", "{r}");
        assert!(
            r["error"]
                .as_str()
                .unwrap()
                .contains("not in this connector's repos"),
            "{r}"
        );
    }
    assert!(f.gh.received_requests().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn issue_state_rejects_other_state_values() {
    let f = fx(json!({})).await;
    let r = f
        .call(json!({"type": "issue_state", "repo": "acme/widgets", "number": 1, "state": "all"}))
        .await;
    assert_eq!(r["reason"], "bad_arg", "{r}");
    assert_eq!(r["arg"], "state", "{r}");
    assert!(f.gh.received_requests().await.unwrap().is_empty());
}

/// Mount GET and PATCH for issue `number` on acme/widgets; the GET returns `body`.
async fn mock_issue_body(gh: &MockServer, number: u64, body: &str) {
    let p = format!("/repos/acme/widgets/issues/{number}");
    Mock::given(method("GET"))
        .and(path(p.clone()))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"number": number, "body": body})),
        )
        .mount(gh)
        .await;
    Mock::given(method("PATCH"))
        .and(path(p))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"number": number})))
        .mount(gh)
        .await;
}

fn edit(old: &str, new: &str) -> Value {
    json!({"type": "issue_edit", "repo": "acme/widgets", "number": 5, "old": old, "new": new})
}

#[tokio::test(flavor = "multi_thread")]
async fn issue_edit_replaces_exactly_the_one_matching_line() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    mock_issue_body(&f.gh, 5, "# T\n- [ ] a\n- [ ] b\n## Notes\n- [ ] c").await;
    let r = f.call(edit("- [ ] b", "- [x] b")).await;
    assert_eq!(r["number"], 5, "{r}");
    assert_eq!(r["line"], 3, "{r}");
    assert!(r.get("error").is_none(), "{r}");
    let p = "/repos/acme/widgets/issues/5";
    assert_eq!(
        patch_bodies_to(&f.gh, p).await,
        vec![json!({"body": "# T\n- [ ] a\n- [x] b\n## Notes\n- [ ] c"})]
    );
    let patch_auth: Vec<String> = requests_to(&f.gh, p)
        .await
        .iter()
        .filter(|r| r.method.as_str() == "PATCH")
        .filter_map(|r| {
            r.headers
                .get("authorization")
                .and_then(|h| h.to_str().ok())
                .map(str::to_string)
        })
        .collect();
    assert_eq!(patch_auth, vec![format!("Bearer {}", token())]);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_edits_of_one_issue_at_the_same_moment_both_stay() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    let p = "/repos/acme/widgets/issues/5";
    // a GitHub that keeps the body, and is slow enough for the two edits to overlap
    let body = Arc::new(std::sync::Mutex::new("- [ ] a\n- [ ] b".to_string()));
    let slow = std::time::Duration::from_millis(100);
    let kept = Arc::clone(&body);
    Mock::given(method("GET"))
        .and(path(p))
        .respond_with(move |_: &wiremock::Request| {
            let now = kept.lock().unwrap().clone();
            ResponseTemplate::new(200)
                .set_body_json(json!({"number": 5, "body": now}))
                .set_delay(slow)
        })
        .mount(&f.gh)
        .await;
    let kept = Arc::clone(&body);
    Mock::given(method("PATCH"))
        .and(path(p))
        .respond_with(move |r: &wiremock::Request| {
            let sent: Value = serde_json::from_slice(&r.body).unwrap();
            *kept.lock().unwrap() = sent["body"].as_str().unwrap().to_string();
            ResponseTemplate::new(200).set_body_json(json!({"number": 5}))
        })
        .mount(&f.gh)
        .await;
    let (a, b) = tokio::join!(
        f.call(edit("- [ ] a", "- [x] a")),
        f.call(edit("- [ ] b", "- [x] b"))
    );
    assert_eq!((&a["line"], &b["line"]), (&json!(1), &json!(2)), "{a} {b}");
    assert_eq!(*body.lock().unwrap(), "- [x] a\n- [x] b");
}

#[tokio::test(flavor = "multi_thread")]
async fn issue_edit_refuses_when_no_line_matches() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    mock_issue_body(&f.gh, 5, "# T\n- [ ] a").await;
    let r = f.call(edit("- [ ] zzz", "x")).await;
    assert_eq!(r["reason"], "bad_arg", "{r}");
    assert!(
        r["error"]
            .as_str()
            .unwrap()
            .contains("no line of #5 matches"),
        "{r}"
    );
    assert!(patch_bodies_to(&f.gh, "/repos/acme/widgets/issues/5")
        .await
        .is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn issue_edit_refuses_when_more_than_one_line_matches() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    mock_issue_body(&f.gh, 5, "- [ ] a\nmid\n- [ ] a").await;
    let r = f.call(edit("- [ ] a", "- [x] a")).await;
    assert_eq!(r["reason"], "bad_arg", "{r}");
    let e = r["error"].as_str().unwrap();
    assert!(
        e.contains("2 lines of #5 match") && e.contains("give a unique line"),
        "{r}"
    );
    assert!(patch_bodies_to(&f.gh, "/repos/acme/widgets/issues/5")
        .await
        .is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn issue_edit_refuses_a_repo_off_the_allowlist() {
    let f = fx(json!({})).await;
    let r = f
        .call(json!({"type": "issue_edit", "repo": "evil/other", "number": 5, "old": "a", "new": "b"}))
        .await;
    assert_eq!(r["reason"], "bad_arg", "{r}");
    assert!(
        r["error"]
            .as_str()
            .unwrap()
            .contains("not in this connector's repos"),
        "{r}"
    );
    assert!(f.gh.received_requests().await.unwrap().is_empty());
}

fn field_set() -> Value {
    json!({"type": "project_field_set", "repo": "acme/widgets", "project": "PVT_1",
           "item": "PVTI_1", "field": "PVTF_9", "value": "Done"})
}

#[tokio::test(flavor = "multi_thread")]
async fn project_field_set_sends_one_graphql_mutation_with_item_field_value() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {"updateProjectV2ItemFieldValue": {"projectV2Item": {"id": "PVTI_1"}}}
        })))
        .mount(&f.gh)
        .await;
    let r = f.call(field_set()).await;
    assert_eq!(
        r,
        json!({"repo": "acme/widgets", "item": "PVTI_1", "field": "PVTF_9"})
    );
    let reqs = requests_to(&f.gh, "/graphql").await;
    assert_eq!(reqs.len(), 1);
    let b: Value = serde_json::from_slice(&reqs[0].body).unwrap();
    assert_eq!(
        b["variables"],
        json!({"p": "PVT_1", "i": "PVTI_1", "f": "PVTF_9", "v": "Done"})
    );
    assert!(b["query"]
        .as_str()
        .unwrap()
        .contains("updateProjectV2ItemFieldValue"));
    assert_eq!(
        auth_headers_to(&f.gh, "/graphql").await,
        vec![format!("Bearer {}", token())]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn project_field_set_graphql_errors_are_named_without_the_token() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "errors": [{"message": format!("Could not resolve to a node with the global id of 'PVTF_9' {}", token())}]
        })))
        .mount(&f.gh)
        .await;
    let r = f.call(field_set()).await;
    let e = r["error"].as_str().unwrap_or_default();
    assert!(e.starts_with("team_github project_field_set:"), "{r}");
    assert!(e.contains("Could not resolve"), "{r}");
    assert_eq!(r["reason"], "bad_arg", "{r}");
    assert_eq!(r["field"], "PVTF_9", "{r}");
    assert!(!r.to_string().contains(&token()), "{r}");
}

async fn mock_issue(f: &Fx, n: u64, status: u16) {
    Mock::given(method("GET"))
        .and(path(format!("/repos/acme/widgets/issues/{n}")))
        .respond_with(
            ResponseTemplate::new(status)
                .set_body_json(json!({"number": n, "title": "t", "state": "open", "body": "b", "labels": [], "message": "Not Found"})),
        )
        .mount(&f.gh)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/repos/acme/widgets/issues/{n}/comments")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&f.gh)
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reflect_lists_recent_calls_with_verb_target_result() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    mock_issue(&f, 3, 200).await;
    let r = f
        .call(json!({"type": "issue_view", "repo": "acme/widgets", "number": 3}))
        .await;
    assert_eq!(r["number"], 3, "{r}");
    let _ = f.call(json!({"type": "directive"})).await;
    let rf = f.call(json!({"type": "reflect"})).await;
    assert_eq!(
        rf["recent_calls"],
        json!([{"verb": "issue_view", "target": "acme/widgets#3", "result": "ok"}]),
        "{rf}"
    );
}

/// Every `call_served` a watcher of the connector got so far.
fn served(rx: &mut fantastic_kernel::inbox::InboxReceiver) -> Vec<Value> {
    let mut out = Vec::new();
    while let Some(item) = rx.try_recv() {
        if item.payload["type"] == crate::CALL_SERVED {
            out.push((*item.payload).clone());
        }
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn each_logged_call_publishes_call_served_and_reflect_publishes_nothing() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    mock_issue(&f, 3, 200).await;
    let w = AgentId::from("_t_view");
    let mut rx = f.k.ensure_inbox(&w);
    assert!(
        fantastic_kernel::send::as_operator(f.k.watch(&AgentId::from("github"), w))
            .await
            .is_none()
    );
    f.call(json!({"type": "issue_view", "repo": "acme/widgets", "number": 3}))
        .await;
    assert_eq!(
        served(&mut rx),
        vec![
            json!({"type": "call_served", "verb": "issue_view", "target": "acme/widgets#3", "result": "ok"})
        ]
    );
    // a refused call is logged, so it is published too
    f.call(json!({"type": "issues", "repo": "evil/other"}))
        .await;
    assert_eq!(
        served(&mut rx),
        vec![
            json!({"type": "call_served", "verb": "issues", "target": "evil/other", "result": "refused"})
        ]
    );
    // the unlogged verbs (the view's own reflect among them) publish nothing
    f.call(json!({"type": "reflect"})).await;
    f.call(json!({"type": "directive"})).await;
    assert_eq!(served(&mut rx), Vec::<Value>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn reflect_logs_a_refused_repo_as_refused_without_a_request() {
    let f = fx(json!({})).await;
    let r = f
        .call(json!({"type": "issues", "repo": "evil/other"}))
        .await;
    assert!(r.get("error").is_some(), "{r}");
    let rf = f.call(json!({"type": "reflect"})).await;
    assert_eq!(
        rf["recent_calls"],
        json!([{"verb": "issues", "target": "evil/other", "result": "refused"}])
    );
    assert!(f.gh.received_requests().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn reflect_logs_http_error_as_error_status() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    mock_issue(&f, 99, 404).await;
    let _ = f
        .call(json!({"type": "issue_view", "repo": "acme/widgets", "number": 99}))
        .await;
    let rf = f.call(json!({"type": "reflect"})).await;
    assert_eq!(rf["recent_calls"][0]["result"], "error 404", "{rf}");
    assert_eq!(rf["recent_calls"][0]["target"], "acme/widgets#99");
}

#[tokio::test(flavor = "multi_thread")]
async fn reflect_recent_calls_are_capped_at_fifty() {
    let f = fx(json!({})).await;
    for _ in 0..60 {
        let _ = f
            .call(json!({"type": "issues", "repo": "evil/other"}))
            .await;
    }
    let _ = f.call(json!({"type": "issues", "repo": "evil/last"})).await;
    let rf = f.call(json!({"type": "reflect"})).await;
    let calls = rf["recent_calls"].as_array().unwrap();
    assert_eq!(calls.len(), 50);
    assert_eq!(calls[49]["target"], "evil/last");
}

#[tokio::test(flavor = "multi_thread")]
async fn reflect_reports_rate_from_response_headers() {
    let f = fx(json!({})).await;
    assert_eq!(
        f.call(json!({"type": "reflect"})).await["rate"],
        Value::Null
    );
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/installation"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("x-ratelimit-limit", "5000")
                .insert_header("x-ratelimit-remaining", "4990")
                .insert_header("x-ratelimit-reset", "1760000000")
                .set_body_json(json!({"id": 42})),
        )
        .mount(&f.gh)
        .await;
    Mock::given(method("POST"))
        .and(path("/app/installations/42/access_tokens"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "token": token(), "expires_at": "2099-01-01T00:00:00Z"
        })))
        .mount(&f.gh)
        .await;
    mock_issue(&f, 3, 200).await;
    let _ = f
        .call(json!({"type": "issue_view", "repo": "acme/widgets", "number": 3}))
        .await;
    let rf = f.call(json!({"type": "reflect"})).await;
    assert_eq!(
        rf["rate"],
        json!({"limit": 5000, "remaining": 4990, "reset": 1760000000u64}),
        "{rf}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn reflect_after_calls_holds_no_token_or_key() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    mock_issue(&f, 3, 200).await;
    let _ = f
        .call(json!({"type": "issue_view", "repo": "acme/widgets", "number": 3}))
        .await;
    let rf = f.call(json!({"type": "reflect"})).await.to_string();
    let (pem, _, _) = test_key();
    assert!(!rf.contains(&token()));
    assert!(!rf.contains("BEGIN"));
    assert!(!rf.contains(pem.lines().nth(1).unwrap()));
    for r in f.gh.received_requests().await.unwrap() {
        if let Some(a) = r.headers.get("authorization").and_then(|h| h.to_str().ok()) {
            if let Some(j) = a.strip_prefix("Bearer ") {
                assert!(!rf.contains(j));
            }
        }
    }
}

fn green() -> Value {
    json!([{"name": "build", "status": "completed", "conclusion": "success"}])
}

/// Mount a pull request #7 on acme/widgets, its checks, the merge PUT and the graphql mutation.
async fn merge_setup(f: &Fx, draft: bool, base: &str, checks: Value, status: u16, reply: Value) {
    mock_app(&f.gh).await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"default_branch": "trunk"})))
        .mount(&f.gh)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/pulls/7"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "state": "open", "draft": draft, "node_id": "PR_node",
            "base": {"ref": base}, "head": {"sha": "abc"}
        })))
        .mount(&f.gh)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/commits/abc/check-runs"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"check_runs": checks})))
        .mount(&f.gh)
        .await;
    Mock::given(method("PUT"))
        .and(path("/repos/acme/widgets/pulls/7/merge"))
        .respond_with(ResponseTemplate::new(status).set_body_json(reply))
        .mount(&f.gh)
        .await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {"markPullRequestReadyForReview": {"pullRequest": {"id": "PR_node"}}}
        })))
        .mount(&f.gh)
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn merge_squashes_a_green_pr() {
    let f = fx(json!({})).await;
    merge_setup(
        &f,
        false,
        "trunk",
        green(),
        200,
        json!({"merged": true, "sha": "merged123", "message": "ok"}),
    )
    .await;
    let r = f
        .call(json!({"type": "merge", "repo": "acme/widgets", "number": 7}))
        .await;
    assert_eq!(
        r,
        json!({"merged": true, "sha": "merged123", "number": 7, "checks_summary": "success", "not_passed": []}),
        "{r}"
    );
    let puts = requests_to(&f.gh, "/repos/acme/widgets/pulls/7/merge").await;
    assert_eq!(puts.len(), 1);
    let body: Value = serde_json::from_slice(&puts[0].body).unwrap();
    assert_eq!(body["merge_method"], "squash");
    assert_eq!(body["sha"], "abc");
    assert!(requests_to(&f.gh, "/graphql").await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn merge_makes_a_draft_ready_first() {
    let f = fx(json!({})).await;
    merge_setup(
        &f,
        true,
        "trunk",
        green(),
        200,
        json!({"merged": true, "sha": "merged123"}),
    )
    .await;
    let r = f
        .call(json!({"type": "merge", "repo": "acme/widgets", "number": 7}))
        .await;
    assert_eq!(r["merged"], true, "{r}");
    let reqs = f.gh.received_requests().await.unwrap();
    let gql = reqs
        .iter()
        .position(|q| q.url.path() == "/graphql")
        .expect("graphql request");
    let put = reqs
        .iter()
        .position(|q| q.url.path() == "/repos/acme/widgets/pulls/7/merge")
        .expect("merge request");
    assert!(gql < put, "the draft must be made ready before the merge");
    let gb: Value = serde_json::from_slice(&reqs[gql].body).unwrap();
    assert!(gb["query"]
        .as_str()
        .unwrap()
        .contains("markPullRequestReadyForReview"));
}

#[tokio::test(flavor = "multi_thread")]
async fn merge_sends_a_red_or_pending_check_and_names_it_in_the_reply() {
    let f = fx(json!({})).await;
    merge_setup(
        &f,
        false,
        "trunk",
        json!([
            {"name": "lint", "status": "completed", "conclusion": "failure"},
            {"name": "build", "status": "in_progress", "conclusion": null}
        ]),
        200,
        json!({"merged": true, "sha": "x"}),
    )
    .await;
    let r = f
        .call(json!({"type": "merge", "repo": "acme/widgets", "number": 7}))
        .await;
    assert_eq!(r["merged"], true, "{r}");
    assert_eq!(r["sha"], "x", "{r}");
    assert_eq!(r["number"], 7, "{r}");
    assert_eq!(r["checks_summary"], "failure", "{r}");
    assert_eq!(
        r["not_passed"],
        json!(["lint (failure)", "build (in_progress)"]),
        "{r}"
    );
    assert!(r.get("error").is_none(), "{r}");
    assert_eq!(
        requests_to(&f.gh, "/repos/acme/widgets/pulls/7/merge")
            .await
            .len(),
        1
    );

    let g = fx(json!({})).await;
    merge_setup(
        &g,
        false,
        "trunk",
        json!([{"name": "build", "status": "in_progress", "conclusion": null}]),
        200,
        json!({"merged": true, "sha": "y"}),
    )
    .await;
    let p = g
        .call(json!({"type": "merge", "repo": "acme/widgets", "number": 7}))
        .await;
    assert_eq!(p["merged"], true, "{p}");
    assert_eq!(p["checks_summary"], "pending", "{p}");
    assert_eq!(p["not_passed"], json!(["build (in_progress)"]), "{p}");
    assert_eq!(
        requests_to(&g.gh, "/repos/acme/widgets/pulls/7/merge")
            .await
            .len(),
        1
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn merge_merges_a_pr_with_no_checks_and_says_so() {
    let f = fx(json!({})).await;
    merge_setup(
        &f,
        false,
        "trunk",
        json!([]),
        200,
        json!({"merged": true, "sha": "z"}),
    )
    .await;
    let r = f
        .call(json!({"type": "merge", "repo": "acme/widgets", "number": 7}))
        .await;
    assert_eq!(r["merged"], true, "{r}");
    assert_eq!(r["sha"], "z", "{r}");
    assert_eq!(r["checks_summary"], "none", "{r}");
    assert_eq!(r["not_passed"], json!([]), "{r}");
    assert_eq!(
        requests_to(&f.gh, "/repos/acme/widgets/pulls/7/merge")
            .await
            .len(),
        1
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn merge_refuses_a_repo_off_the_allowlist_with_no_request() {
    let f = fx(json!({})).await;
    let r = f
        .call(json!({"type": "merge", "repo": "evil/other", "number": 7}))
        .await;
    assert_eq!(r["reason"], "bad_arg", "{r}");
    assert!(f.gh.received_requests().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn merge_refuses_rebase_and_unknown_methods_with_no_request() {
    let f = fx(json!({})).await;
    for m in ["rebase", "fast-forward", ""] {
        let r = f
            .call(json!({"type": "merge", "repo": "acme/widgets", "number": 7, "method": m}))
            .await;
        assert_eq!(r["reason"], "bad_arg", "{r}");
        assert_eq!(r["arg"], "method", "{r}");
    }
    assert!(f.gh.received_requests().await.unwrap().is_empty());

    merge_setup(
        &f,
        false,
        "trunk",
        green(),
        200,
        json!({"merged": true, "sha": "s"}),
    )
    .await;
    let r = f
        .call(json!({"type": "merge", "repo": "acme/widgets", "number": 7, "method": "merge"}))
        .await;
    assert_eq!(r["merged"], true, "{r}");
    let puts = requests_to(&f.gh, "/repos/acme/widgets/pulls/7/merge").await;
    let body: Value = serde_json::from_slice(&puts[0].body).unwrap();
    assert_eq!(body["merge_method"], "merge");
}

#[tokio::test(flavor = "multi_thread")]
async fn merge_refuses_a_base_that_is_not_the_default_branch() {
    let f = fx(json!({})).await;
    merge_setup(&f, false, "dev", green(), 200, json!({"merged": true})).await;
    let r = f
        .call(json!({"type": "merge", "repo": "acme/widgets", "number": 7}))
        .await;
    assert!(r["error"].as_str().unwrap().contains("`dev`"), "{r}");
    assert!(requests_to(&f.gh, "/repos/acme/widgets/pulls/7/merge")
        .await
        .is_empty());
    assert!(requests_to(&f.gh, "/graphql").await.is_empty());
}

async fn merge_refusal_is_named(status: u16, message: &str) {
    let f = fx(json!({})).await;
    merge_setup(
        &f,
        false,
        "trunk",
        green(),
        status,
        json!({"message": message}),
    )
    .await;
    let r = f
        .call(json!({"type": "merge", "repo": "acme/widgets", "number": 7}))
        .await;
    let e = r["error"].as_str().unwrap();
    assert!(e.contains(&status.to_string()), "{r}");
    assert!(e.contains(message), "{r}");
    assert!(r.get("reason").is_some(), "{r}");
    assert_eq!(r["status"], json!(status));
    assert!(!r.to_string().contains(&token()), "token leaked: {r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn merge_github_405_and_409_come_back_as_error_and_reason_without_the_token() {
    merge_refusal_is_named(405, "Pull Request is not mergeable").await;
    merge_refusal_is_named(409, "Head branch was modified").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_connector_is_drawn_by_its_renderer() {
    let f = fx(json!({})).await;
    let r = f.call(json!({"type": "reflect"})).await;
    assert!(r.get("view").is_none(), "{r}");
    let html = crate::renderer_source();
    assert!(html.contains("export function mount(ctx)"));
    assert!(!html.contains("{{"), "every placeholder is filled");
    // the verbs the page lists are the connector's own
    let line = html
        .lines()
        .find(|l| l.starts_with("var VERBS = "))
        .unwrap();
    assert!(
        line.starts_with(r#"var VERBS = ["boot","directive","whoami","push""#),
        "{line}"
    );
    assert!(line.contains(r#""read_file"]"#), "{line}");
    assert!(
        !line.contains("reflect") && !line.contains("docs"),
        "{line}"
    );
}

/// THE REPEAT CHECK (#450): a create made again after a kill answers what the first try made.
mod repeat_after_a_kill {
    use super::*;

    /// A GitHub time before this process's start (made by the killed run).
    fn before_start() -> String {
        crate::repeat::iso(crate::repeat::started() - 60)
    }

    /// A GitHub time after this process's start (made by this process).
    fn after_start() -> String {
        crate::repeat::iso(crate::repeat::started() + 1)
    }

    async fn posts_to(gh: &MockServer, p: &str) -> usize {
        requests_to(gh, p)
            .await
            .iter()
            .filter(|r| r.method.as_str() == "POST")
            .count()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn pr_create_answers_the_open_pull_request_of_its_branch() {
        let f = fx(json!({})).await;
        mock_app(&f.gh).await;
        Mock::given(method("GET"))
            .and(path("/repos/acme/widgets"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({"default_branch": "main"})),
            )
            .mount(&f.gh)
            .await;
        Mock::given(method("GET"))
            .and(path("/repos/acme/widgets/pulls"))
            .and(query_param("head", "acme:work/x"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {"number": 4, "html_url": "https://x/pull/4", "draft": true, "base": {"ref": "main"}}
            ])))
            .mount(&f.gh)
            .await;
        let r = f
            .call(json!({"type": "pr_create", "repo": "acme/widgets", "branch": "work/x", "title": "T"}))
            .await;
        assert_eq!(
            r,
            json!({"repo": "acme/widgets", "number": 4, "url": "https://x/pull/4", "draft": true, "base": "main"})
        );
        assert_eq!(
            posts_to(&f.gh, "/repos/acme/widgets/pulls").await,
            0,
            "no second pull request"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn comment_answers_its_own_same_body_made_before_the_start() {
        let f = fx(json!({})).await;
        mock_app(&f.gh).await;
        Mock::given(method("GET"))
            .and(path("/repos/acme/widgets/issues/3/comments"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {"id": 1, "body": "hi", "html_url": "https://x/1", "created_at": before_start(),
                 "user": {"login": "someone"}},
                {"id": 2, "body": "hi", "html_url": "https://x/2", "created_at": after_start(),
                 "performed_via_github_app": {"id": 12345}},
                {"id": 3, "body": "hi", "html_url": "https://x/3", "created_at": before_start(),
                 "performed_via_github_app": {"id": 12345}}
            ])))
            .mount(&f.gh)
            .await;
        let r = f
            .call(json!({"type": "comment", "repo": "acme/widgets", "number": 3, "body": "hi"}))
            .await;
        assert_eq!(
            r["comment_id"], 3,
            "only the app's own, made before the start: {r}"
        );
        assert_eq!(r["url"], "https://x/3", "{r}");
        assert_eq!(
            posts_to(&f.gh, "/repos/acme/widgets/issues/3/comments").await,
            0
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn comment_with_another_body_is_made() {
        let f = fx(json!({})).await;
        mock_app(&f.gh).await;
        Mock::given(method("GET"))
            .and(path("/repos/acme/widgets/issues/3/comments"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {"id": 3, "body": "hello", "created_at": before_start(), "performed_via_github_app": {"id": 12345}}
            ])))
            .mount(&f.gh)
            .await;
        Mock::given(method("POST"))
            .and(path("/repos/acme/widgets/issues/3/comments"))
            .respond_with(
                ResponseTemplate::new(201)
                    .set_body_json(json!({"id": 8, "html_url": "https://x/8"})),
            )
            .mount(&f.gh)
            .await;
        let r = f
            .call(json!({"type": "comment", "repo": "acme/widgets", "number": 3, "body": "hi"}))
            .await;
        assert_eq!(r["comment_id"], 8, "{r}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn issue_create_answers_its_own_same_title_and_still_adds_it_to_the_board() {
        let f = fx(json!({})).await;
        mock_app(&f.gh).await;
        Mock::given(method("GET"))
            .and(path("/repos/acme/widgets/issues"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {"number": 6, "title": "T", "pull_request": {}, "created_at": before_start(),
                 "performed_via_github_app": {"id": 12345}},
                {"number": 5, "title": "T", "html_url": "https://x/5", "node_id": "I_5",
                 "created_at": before_start(), "performed_via_github_app": {"id": 12345}}
            ])))
            .mount(&f.gh)
            .await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": {"addProjectV2ItemById": {"item": {"id": "PVTI_1"}}}
            })))
            .mount(&f.gh)
            .await;
        let r = f
            .call(json!({"type": "issue_create", "repo": "acme/widgets", "title": "T", "body": "B", "project": "PVT_1"}))
            .await;
        assert_eq!(
            r["number"], 5,
            "the issue, not the pull request of that title: {r}"
        );
        assert_eq!(r["added_to_board"], true, "{r}");
        assert_eq!(posts_to(&f.gh, "/repos/acme/widgets/issues").await, 0);
        let gql = requests_to(&f.gh, "/graphql").await;
        let sent: Value = serde_json::from_slice(&gql[0].body).unwrap();
        assert_eq!(sent["variables"]["content"], "I_5", "{sent}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn issue_create_makes_a_new_one_when_its_same_title_was_made_after_the_start() {
        let f = fx(json!({})).await;
        mock_app(&f.gh).await;
        Mock::given(method("GET"))
            .and(path("/repos/acme/widgets/issues"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {"number": 5, "title": "T", "html_url": "https://x/5", "node_id": "I_5",
                 "created_at": after_start(), "performed_via_github_app": {"id": 12345}}
            ])))
            .mount(&f.gh)
            .await;
        Mock::given(method("POST"))
            .and(path("/repos/acme/widgets/issues"))
            .respond_with(
                ResponseTemplate::new(201).set_body_json(
                    json!({"number": 9, "html_url": "https://x/9", "node_id": "I_9"}),
                ),
            )
            .mount(&f.gh)
            .await;
        let r = f
            .call(
                json!({"type": "issue_create", "repo": "acme/widgets", "title": "T", "body": "B"}),
            )
            .await;
        assert_eq!(
            r["number"], 9,
            "this process's own issue is no first try: {r}"
        );
        assert_eq!(posts_to(&f.gh, "/repos/acme/widgets/issues").await, 1);
    }

    /// The first try's issue may have been closed since: the check asks GitHub for issues of
    /// every state (its list holds the open ones only, unless asked).
    #[tokio::test(flavor = "multi_thread")]
    async fn issue_create_answers_its_first_try_that_was_closed_since() {
        let f = fx(json!({})).await;
        mock_app(&f.gh).await;
        Mock::given(method("GET"))
            .and(path("/repos/acme/widgets/issues"))
            .and(query_param("state", "all"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {"number": 5, "title": "T", "state": "closed", "html_url": "https://x/5",
                 "node_id": "I_5", "created_at": before_start(),
                 "performed_via_github_app": {"id": 12345}}
            ])))
            .with_priority(1)
            .mount(&f.gh)
            .await;
        // GitHub's list without that state: the closed issue is not in it
        Mock::given(method("GET"))
            .and(path("/repos/acme/widgets/issues"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .with_priority(2)
            .mount(&f.gh)
            .await;
        Mock::given(method("POST"))
            .and(path("/repos/acme/widgets/issues"))
            .respond_with(
                ResponseTemplate::new(201).set_body_json(
                    json!({"number": 9, "html_url": "https://x/9", "node_id": "I_9"}),
                ),
            )
            .mount(&f.gh)
            .await;
        let r = f
            .call(
                json!({"type": "issue_create", "repo": "acme/widgets", "title": "T", "body": "B"}),
            )
            .await;
        assert_eq!(r["number"], 5, "the closed first try is answered: {r}");
        assert_eq!(posts_to(&f.gh, "/repos/acme/widgets/issues").await, 0);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_personal_token_matches_its_own_login() {
        let f = fx_fields(json!({}), json!({"token": pat()})).await;
        Mock::given(method("GET"))
            .and(path("/user"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"login": "ann"})))
            .mount(&f.gh)
            .await;
        Mock::given(method("GET"))
            .and(path("/repos/acme/widgets/issues/3/comments"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {"id": 1, "body": "hi", "created_at": before_start(), "user": {"login": "bob"}},
                {"id": 2, "body": "hi", "created_at": before_start(), "user": {"login": "ann"}}
            ])))
            .mount(&f.gh)
            .await;
        let r = f
            .call(json!({"type": "comment", "repo": "acme/widgets", "number": 3, "body": "hi"}))
            .await;
        assert_eq!(r["comment_id"], 2, "{r}");
        assert!(!r.to_string().contains(&pat()), "{r}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_failed_check_creates_nothing() {
        let f = fx(json!({})).await;
        mock_app(&f.gh).await;
        Mock::given(method("GET"))
            .and(path("/repos/acme/widgets/issues/3/comments"))
            .respond_with(
                ResponseTemplate::new(502).set_body_json(json!({"message": "Bad Gateway"})),
            )
            .mount(&f.gh)
            .await;
        let r = f
            .call(json!({"type": "comment", "repo": "acme/widgets", "number": 3, "body": "hi"}))
            .await;
        assert!(r["error"].as_str().unwrap_or("").contains("502"), "{r}");
        assert_eq!(
            posts_to(&f.gh, "/repos/acme/widgets/issues/3/comments").await,
            0
        );
    }
}

/// Mount the reviews of pull request #7.
async fn mock_reviews(gh: &MockServer, reviews: Value) {
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/pulls/7/reviews"))
        .respond_with(ResponseTemplate::new(200).set_body_json(reviews))
        .mount(gh)
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_check_read_does_not_stop_pr_status_or_merge() {
    let f = fx(json!({})).await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/commits/abc/check-runs"))
        .respond_with(
            ResponseTemplate::new(403).set_body_json(
                json!({"message": "Resource not accessible by personal access token"}),
            ),
        )
        .with_priority(1)
        .mount(&f.gh)
        .await;
    merge_setup(
        &f,
        false,
        "trunk",
        green(),
        200,
        json!({"merged": true, "sha": "m1"}),
    )
    .await;
    mock_reviews(
        &f.gh,
        json!([{"user": {"login": "rev"}, "state": "APPROVED"}]),
    )
    .await;
    let s = f
        .call(json!({"type": "pr_status", "repo": "acme/widgets", "number": 7}))
        .await;
    assert_eq!(s["state"], "open", "{s}");
    assert_eq!(s["review_state"], "approved", "{s}");
    let m = f
        .call(json!({"type": "merge", "repo": "acme/widgets", "number": 7}))
        .await;
    assert_eq!(m["merged"], true, "{m}");
    // null, never "none" or an empty list: the checks were not read
    for (r, key) in [
        (&s, "checks"),
        (&s, "checks_summary"),
        (&m, "checks_summary"),
        (&m, "not_passed"),
    ] {
        assert_eq!(r.get(key), Some(&Value::Null), "{key}: {r}");
    }
}

/// Mount pull request #7 of acme/widgets as GitHub answers it.
async fn mock_pr(gh: &MockServer, pr: Value) {
    Mock::given(method("GET"))
        .and(path("/repos/acme/widgets/pulls/7"))
        .respond_with(ResponseTemplate::new(200).set_body_json(pr))
        .with_priority(1)
        .mount(gh)
        .await;
}

/// Mount `p` as a list of two pages: `first` (100 entries) and `second`.
async fn mock_pages(gh: &MockServer, p: &str, first: Value, second: Value) {
    Mock::given(method("GET"))
        .and(path(p))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(second))
        .with_priority(1)
        .mount(gh)
        .await;
    Mock::given(method("GET"))
        .and(path(p))
        .respond_with(ResponseTemplate::new(200).set_body_json(first))
        .with_priority(2)
        .mount(gh)
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_of_more_than_one_page_is_read_whole() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    let hundred = |v: Value| Value::Array(vec![v; 100]);
    let base = "/repos/acme/widgets";
    // pull requests count in GitHub's page of issues: a page of them holds no issue
    mock_pages(
        &f.gh,
        &format!("{base}/issues"),
        hundred(json!({"number": 9, "title": "pr", "pull_request": {}})),
        json!([{"number": 1, "title": "the oldest", "state": "open", "labels": []}]),
    )
    .await;
    Mock::given(method("GET"))
        .and(path(format!("{base}/issues/3")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"title": "t"})))
        .mount(&f.gh)
        .await;
    mock_pages(
        &f.gh,
        &format!("{base}/issues/3/comments"),
        hundred(json!({"id": 1, "body": "old"})),
        json!([{"id": 2, "body": "the newest", "html_url": "https://x/2",
                "created_at": "2020-01-01T00:00:00Z", "performed_via_github_app": {"id": 12345}}]),
    )
    .await;
    mock_pages(
        &f.gh,
        &format!("{base}/issues/3/events"),
        hundred(json!({"event": "mentioned"})),
        json!([{"event": "labeled", "label": {"name": "ready"}}]),
    )
    .await;
    mock_pr(&f.gh, json!({"state": "open", "head": {"sha": "abc"}})).await;
    mock_pages(
        &f.gh,
        &format!("{base}/commits/abc/check-runs"),
        json!({"check_runs": hundred(json!({"name": "a", "status": "completed", "conclusion": "success"}))}),
        json!({"check_runs": [{"name": "z", "status": "completed", "conclusion": "failure"}]}),
    )
    .await;
    mock_pages(
        &f.gh,
        &format!("{base}/pulls/7/reviews"),
        hundred(json!({"user": {"login": "a"}, "state": "COMMENTED"})),
        json!([{"user": {"login": "b"}, "state": "CHANGES_REQUESTED"}]),
    )
    .await;

    let ask = |verb: &str, more: Value| {
        let mut p = json!({"type": verb, "repo": "acme/widgets"});
        for (k, v) in more.as_object().unwrap() {
            p[k] = v.clone();
        }
        p
    };
    let issues = f.call(ask("issues", json!({}))).await;
    let view = f.call(ask("issue_view", json!({"number": 3}))).await;
    let events = f.call(ask("label_events", json!({"number": 3}))).await;
    let status = f.call(ask("pr_status", json!({"number": 7}))).await;
    let again = f
        .call(ask("comment", json!({"number": 3, "body": "the newest"})))
        .await;
    assert_eq!(
        json!({
            "issues": issues["issues"][0]["number"],
            "comments": view["comments"].as_array().map(Vec::len),
            "newest": view["comments"][100]["body"],
            "events": events["events"][0]["label"],
            "checks": status["checks_summary"],
            "reviews": status["review_state"],
            "comment answered": again["comment_id"],
        }),
        json!({
            "issues": 1, "comments": 101, "newest": "the newest", "events": "ready",
            "checks": "failure", "reviews": "changes_requested", "comment answered": 2,
        })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_success_whose_body_is_cut_or_not_json_is_an_error() {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let served = std::thread::spawn(move || {
        // the first answer ends before its length, the second is whole and not JSON
        for body in [
            "Content-Length: 50\r\n\r\n[{\"number\"",
            "Content-Length: 6\r\n\r\n<html>",
        ] {
            let (mut s, _) = l.accept().unwrap();
            let _ = s.read(&mut [0u8; 4096]).unwrap();
            write!(s, "HTTP/1.1 200 OK\r\nConnection: close\r\n{body}").unwrap();
        }
    });
    let cfg = GithubConnectorBundle::cfg(json!({"api_url": base}).as_object().unwrap());
    let api = crate::api::Api::new(&cfg);
    for what in ["cut", "not JSON"] {
        let r = api
            .call("issues", reqwest::Method::GET, "/x", &[], "tok", None)
            .await;
        let (_, e) = r.expect_err(what);
        assert_eq!(e["transport"], true, "{what}: {e}");
    }
    served.join().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merged_pull_request_is_told_from_a_closed_one() {
    let f = fx(json!({})).await;
    merge_setup(&f, false, "trunk", green(), 405, json!({"message": "no"})).await;
    mock_reviews(&f.gh, json!([])).await;
    let closed = json!({"state": "closed", "merged": false, "base": {"ref": "trunk"}, "head": {"sha": "abc"}});
    let mut merged = closed.clone();
    merged["merged"] = json!(true);
    merged["merge_commit_sha"] = json!("m1");
    mock_pr(&f.gh, merged).await;
    let ask = |verb: &str| json!({"type": verb, "repo": "acme/widgets", "number": 7});
    let s = f.call(ask("pr_status")).await;
    assert_eq!(s["state"], "merged", "{s}");
    let m = f.call(ask("merge")).await;
    assert_eq!(
        m,
        json!({"merged": true, "sha": "m1", "number": 7, "checks_summary": "success", "not_passed": []})
    );
    assert!(requests_to(&f.gh, "/repos/acme/widgets/pulls/7/merge")
        .await
        .is_empty());

    // closed without a merge stays closed, and is not merged
    let g = fx(json!({})).await;
    merge_setup(&g, false, "trunk", green(), 405, json!({"message": "no"})).await;
    mock_reviews(&g.gh, json!([])).await;
    mock_pr(&g.gh, closed).await;
    assert_eq!(g.call(ask("pr_status")).await["state"], "closed");
    let m = g.call(ask("merge")).await;
    assert!(m["error"].as_str().unwrap().contains("not open"), "{m}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_later_remark_keeps_the_reviewers_verdict() {
    let f = fx(json!({})).await;
    merge_setup(&f, false, "trunk", green(), 200, json!({})).await;
    let review = |who: &str, state: &str| json!({"user": {"login": who}, "state": state});
    mock_reviews(
        &f.gh,
        json!([
            review("ann", "CHANGES_REQUESTED"),
            review("bob", "APPROVED"),
            review("ann", "COMMENTED"),
            review("bob", "COMMENTED"),
            review("cat", "COMMENTED")
        ]),
    )
    .await;
    let r = f
        .call(json!({"type": "pr_status", "repo": "acme/widgets", "number": 7}))
        .await;
    assert_eq!(r["review_state"], "changes_requested", "{r}");
    assert_eq!(
        r["reviews"],
        json!([
            {"author": "ann", "state": "CHANGES_REQUESTED"},
            {"author": "bob", "state": "APPROVED"},
            {"author": "cat", "state": "COMMENTED"}
        ])
    );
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

//! What a caller sees of the ways below the verbs (#147): the credential, the HTTP answers,
//! the push and the call log, on the mock GitHub. Every reply goes through [`ask`], which
//! fails without printing when a credential stands in it.

use std::time::Duration;

use fantastic_kernel::{Outcome, Status};
use rsa::pkcs1::EncodeRsaPrivateKey;
use serde_json::{json, Value};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::app::{read_cred, Cred, CredErr};
use crate::tests::{
    basic_of, forge, fx, fx_fields, mock_app, pat, setup, sh_git, test_key, token, Fx, APP_ID, REF,
    STORE,
};
use crate::tests_errors::{answer, ask, on_widgets, BASE};
use crate::GithubConnectorBundle;

/// A fixture in personal mode: a call asks GitHub for nothing but its own requests.
async fn personal(extra: Value) -> Fx {
    fx_fields(extra, json!({"token": pat()})).await
}

fn issues() -> Value {
    on_widgets("issues", json!({}))
}

// ── the credential ──────────────────────────────────────────────────

/// The ref is bound to another host than the record's `api_url`, so the store refuses the
/// read. There is a credential: the caller must hear that it could not be read, and not that
/// none is defined.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_the_store_refuses_is_not_told_as_no_credential() {
    let f = fx(json!({"api_url": "https://github.example/api/v3"})).await;
    let r = ask(&f, json!({"type": "whoami"})).await;
    assert_eq!(
        r["error"], "team_github: credential `github/app` in `creds`: the store refused the read",
        "{r}"
    );
    let rf = ask(&f, json!({"type": "reflect"})).await;
    assert_eq!(rf["auth"]["mode"], "invalid", "{rf}");
}

/// A key that cannot sign is named by its ref and store, never by its value or its path, and
/// GitHub is asked nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_private_key_that_cannot_sign_is_refused_without_its_value() {
    let dir = tempfile::TempDir::new().unwrap();
    let note = dir.path().join("note.pem");
    std::fs::write(&note, "no key here").unwrap();
    // RS256 needs 2048 bits at least
    let small = rsa::RsaPrivateKey::new(&mut rand::thread_rng(), 1024)
        .unwrap()
        .to_pkcs1_pem(rsa::pkcs1::LineEnding::LF)
        .unwrap()
        .to_string();
    let no_pem = "`private_key` is neither PEM text nor a readable .pem file";
    for (key, want) in [
        ("/no-such-folder/team-key.pem".to_string(), no_pem),
        ("~/no-such-folder/team-key.pem".to_string(), no_pem),
        (note.to_string_lossy().into_owned(), no_pem),
        (
            "-----BEGIN NOTHING-----".to_string(),
            "private_key is not an RSA private key in PEM form",
        ),
        (small, "could not sign the JWT"),
    ] {
        let f = fx_fields(
            json!({}),
            json!({"app_id": APP_ID, "private_key": key.clone()}),
        )
        .await;
        // whoami signs by itself, every other verb on its way to a token
        for payload in [json!({"type": "whoami"}), issues()] {
            let r = ask(&f, payload).await;
            assert!(!r.to_string().contains(&key), "the key's value is told");
            assert_eq!(
                r["error"],
                json!(format!(
                    "team_github: credential `{REF}` in `{STORE}`: {want}"
                )),
                "{r}"
            );
        }
        assert!(f.gh.received_requests().await.unwrap().is_empty());
    }
}

/// What `read_cred` makes of a store's answer with these fields.
async fn cred_of(fields: Value) -> Result<Cred, CredErr> {
    let record = json!({"app": {"credentials": {"store": STORE, "ref": REF}}});
    let mut cfg = GithubConnectorBundle::cfg(record.as_object().unwrap());
    cfg.cred = Some(Outcome::new(
        None,
        Status::Completed,
        json!({"fields": fields}),
    ));
    read_cred(&cfg).await
}

/// An app id written as a number in the store's file is an app id; 0 is none.
#[tokio::test]
async fn an_app_id_may_be_a_number() {
    let pem = &test_key().0;
    let Ok(Cred::App(key)) = cred_of(json!({"app_id": 12345, "private_key": pem})).await else {
        panic!("a number was not taken as an app id");
    };
    assert_eq!(key.app_id, "12345");
    let Err(CredErr::Bad(r)) = cred_of(json!({"app_id": 0, "private_key": pem})).await else {
        panic!("0 was taken as an app id");
    };
    assert!(
        r["error"]
            .as_str()
            .unwrap()
            .contains("has `private_key` but no `app_id`"),
        "{r}"
    );
}

/// A key file the disk does not hand over holds up its own call alone: the thread the agents
/// share goes on.
#[cfg(unix)]
#[tokio::test]
async fn a_key_file_the_disk_does_not_hand_over_holds_up_no_other_work() {
    let dir = tempfile::tempdir().unwrap();
    let stuck = fantastic_fs::test_support::Stuck::at(dir.path().join("app.pem"));
    let path = stuck.path().display().to_string();
    let read = tokio::spawn(cred_of(json!({"app_id": 1, "private_key": path})));
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(!read.is_finished(), "the key was not read from the file");
    assert!(stuck.free(), "this went on only once the disk answered");
    assert!(matches!(read.await.unwrap(), Err(CredErr::Bad(_))));
}

/// Each way GitHub gives no installation token: the verb says which, and its own request is
/// never made.
#[tokio::test(flavor = "multi_thread")]
async fn a_token_github_does_not_mint_is_told_and_the_verb_asks_nothing() {
    let install = format!("{BASE}/installation");
    let mint = "/app/installations/42/access_tokens";
    let no = json!({"message": "no luck"});
    for (found, minted, want) in [
        (
            (404, no.clone()),
            None,
            format!("GitHub answered 404 to GET {install}: no luck"),
        ),
        (
            (200, json!({})),
            None,
            "no installation id for acme/widgets".to_string(),
        ),
        (
            (200, json!({"id": 42})),
            Some((403, no)),
            format!("GitHub answered 403 to POST {mint}: no luck"),
        ),
        (
            (200, json!({"id": 42})),
            Some((201, json!({}))),
            "GitHub minted no token".to_string(),
        ),
        (
            (200, json!({"id": 42})),
            Some((201, json!({"token": ""}))),
            "GitHub minted no token".to_string(),
        ),
    ] {
        let f = fx(json!({})).await;
        answer(&f.gh, "GET", &install, found.0, found.1).await;
        let asked = 1 + usize::from(minted.is_some());
        if let Some((status, body)) = minted {
            answer(&f.gh, "POST", mint, status, body).await;
        }
        let r = ask(&f, issues()).await;
        assert_eq!(
            r["error"],
            json!(format!("team_github issues: {want}")),
            "{r}"
        );
        assert_eq!(f.gh.received_requests().await.unwrap().len(), asked);
    }
}

// ── the HTTP answers ────────────────────────────────────────────────

/// GitHub does not answer within the record's `timeout_s`: nothing is known of what it did,
/// so the reply is no refusal of GitHub's, and the call log says so too.
#[tokio::test(flavor = "multi_thread")]
async fn a_github_that_does_not_answer_in_time_is_unreachable() {
    let f = personal(json!({"timeout_s": 1})).await;
    Mock::given(method("GET"))
        .and(path(format!("{BASE}/issues")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!([]))
                .set_delay(Duration::from_secs(10)),
        )
        .mount(&f.gh)
        .await;
    let r = ask(&f, issues()).await;
    assert!(
        r["error"]
            .as_str()
            .unwrap()
            .starts_with("team_github issues: GitHub unreachable: "),
        "{r}"
    );
    assert_eq!(r["transport"], true, "{r}");
    assert!(r.get("status").is_none(), "{r}");
    let rf = ask(&f, json!({"type": "reflect"})).await;
    assert_eq!(
        rf["recent_calls"],
        json!([{"verb": "issues", "target": "acme/widgets", "result": "unreachable"}])
    );
}

/// A gateway's page in place of GitHub's JSON: the status is told, the page is not.
#[tokio::test(flavor = "multi_thread")]
async fn an_error_page_that_is_not_json_is_told_by_its_status() {
    let f = personal(json!({})).await;
    Mock::given(method("GET"))
        .and(path(format!("{BASE}/issues")))
        .respond_with(ResponseTemplate::new(502).set_body_string("<html>Bad Gateway</html>"))
        .mount(&f.gh)
        .await;
    let r = ask(&f, issues()).await;
    let e = r["error"].as_str().unwrap();
    assert!(
        e.starts_with(&format!(
            "team_github issues: GitHub answered 502 to GET {BASE}/issues"
        )),
        "{r}"
    );
    assert!(!e.contains("html"), "{r}");
    assert_eq!(r["status"], 502, "{r}");
}

/// GitHub's message is told up to 300 characters, a token in it as the marker.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_message_is_cut_and_a_token_in_it_is_withheld() {
    let f = personal(json!({})).await;
    let message = format!("{} {}", pat(), "Z".repeat(400));
    answer(
        &f.gh,
        "GET",
        &format!("{BASE}/issues"),
        400,
        json!({"message": message}),
    )
    .await;
    let r = ask(&f, issues()).await;
    let e = r["error"].as_str().unwrap();
    assert!(e.contains(fantastic_kernel::secret::SHOWN), "{r}");
    assert_eq!(
        e.matches('Z').count(),
        300 - fantastic_kernel::secret::SHOWN.len() - 1,
        "the cut: {r}"
    );
}

/// The cut must not leave the first half of a token, which no longer matches the whole one.
#[tokio::test(flavor = "multi_thread")]
async fn a_token_the_cut_falls_into_is_not_told_in_part() {
    let f = personal(json!({})).await;
    let message = format!("{}{}", "Z".repeat(280), pat());
    answer(
        &f.gh,
        "GET",
        &format!("{BASE}/issues"),
        400,
        json!({"message": message}),
    )
    .await;
    let r = ask(&f, issues()).await;
    // no reply in the message: it may hold a part of the token
    let told = r.to_string().contains(&pat()[..12]);
    assert!(!told, "a part of the token stands in the reply");
}

/// The limit reached: the caller gets GitHub's words, `reflect` the numbers, and an agent
/// that has just booted starts without either.
#[tokio::test(flavor = "multi_thread")]
async fn a_reached_limit_is_told_and_boot_forgets_it() {
    let f = personal(json!({})).await;
    Mock::given(method("GET"))
        .and(path(format!("{BASE}/issues")))
        .respond_with(
            ResponseTemplate::new(403)
                .insert_header("x-ratelimit-limit", "5000")
                .insert_header("x-ratelimit-remaining", "0")
                .insert_header("x-ratelimit-reset", "1760000000")
                .set_body_json(json!({"message": "API rate limit exceeded"})),
        )
        .mount(&f.gh)
        .await;
    let r = ask(&f, issues()).await;
    assert_eq!(r["status"], 403, "{r}");
    assert!(
        r["error"]
            .as_str()
            .unwrap()
            .ends_with(": API rate limit exceeded"),
        "{r}"
    );
    let rf = ask(&f, json!({"type": "reflect"})).await;
    assert_eq!(
        rf["rate"],
        json!({"limit": 5000, "remaining": 0, "reset": 1_760_000_000_u64}),
        "{rf}"
    );
    assert_eq!(rf["recent_calls"][0]["result"], "error 403", "{rf}");

    let agent = f.k.resolve_target("github").unwrap();
    let booted =
        fantastic_kernel::test_support::bookkeeping(&f.k, &agent, json!({"type": "boot"})).await;
    assert!(booted.is_completed(), "{}", booted.result);
    let rf = ask(&f, json!({"type": "reflect"})).await;
    assert_eq!(rf["rate"], Value::Null, "{rf}");
    assert_eq!(rf["recent_calls"], json!([]), "{rf}");
}

/// Two of the three numbers, or one that is no number, are no rate.
#[tokio::test(flavor = "multi_thread")]
async fn a_rate_with_a_part_missing_is_not_shown() {
    let f = personal(json!({})).await;
    Mock::given(method("GET"))
        .and(path(format!("{BASE}/issues")))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("x-ratelimit-limit", "5000")
                .insert_header("x-ratelimit-remaining", "many")
                .insert_header("x-ratelimit-reset", "1760000000")
                .set_body_json(json!([])),
        )
        .mount(&f.gh)
        .await;
    answer(&f.gh, "GET", "/user", 200, json!({"login": "ann"})).await;
    for payload in [issues(), json!({"type": "whoami"})] {
        let r = ask(&f, payload).await;
        assert!(r.get("error").is_none(), "{r}");
        let rf = ask(&f, json!({"type": "reflect"})).await;
        assert_eq!(rf["rate"], Value::Null, "{rf}");
    }
}

// ── the call log ────────────────────────────────────────────────────

/// The log holds the target the caller named: the issue's repo of a `staleness` without
/// versions, nothing where none is named, and no more than 100 characters.
#[tokio::test(flavor = "multi_thread")]
async fn the_call_log_holds_the_named_target_cut_to_its_length() {
    let f = personal(json!({})).await;
    answer(&f.gh, "GET", "/user", 200, json!({"login": "ann"})).await;
    let mut long = issues();
    long["repo"] = json!(format!("evil/{}", "x".repeat(200)));
    for payload in [
        json!({"type": "whoami"}),
        json!({"type": "staleness"}),
        json!({"type": "staleness", "issue": {"repo": "evil/other", "number": 1}}),
        long,
    ] {
        ask(&f, payload).await;
    }
    let rf = ask(&f, json!({"type": "reflect"})).await;
    let cut = format!("evil/{}", "x".repeat(95));
    assert_eq!(
        rf["recent_calls"],
        json!([
            {"verb": "whoami", "target": "", "result": "ok"},
            {"verb": "staleness", "target": "", "result": "refused"},
            {"verb": "staleness", "target": "evil/other", "result": "refused"},
            {"verb": "issues", "target": cut, "result": "refused"},
        ])
    );
}

// ── the push ────────────────────────────────────────────────────────

fn push() -> Value {
    json!({"type": "push", "path": "ws/w", "branch": "work/gh"})
}

fn fetch() -> Value {
    json!({"type": "fetch", "path": "repo"})
}

/// Give the clone another remote.
fn set_remote(f: &Fx, remote: &str) {
    let repo = f.tmp.path().join("repo");
    sh_git(&repo, &["remote", "set-url", "origin", remote]);
}

/// A remote a token may not be sent to is refused before one is made, and its address is
/// never told.
#[tokio::test(flavor = "multi_thread")]
async fn push_and_fetch_refuse_a_remote_no_token_may_go_to_and_withhold_it() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    setup(&f, "https://github.example/acme/widgets.git").await;
    let https = "must be an https URL of a GitHub repository";
    let named = "does not name a repository as owner/name";
    let creds = "carries a user or password";
    for (remote, want) in [
        ("http://github.example/acme/widgets.git", https),
        ("ssh://git@github.example/acme/widgets.git", https),
        ("http://127.0.0.1:9/hidden.git", named),
        ("http://127.0.0.1:9/a/hidden/c.git", named),
        ("https://bob:hidden@github.example/acme/widgets.git", creds),
    ] {
        set_remote(&f, remote);
        for call in [push(), fetch()] {
            let r = ask(&f, call).await;
            assert_eq!(r["reason"], "bad_arg", "{r}");
            assert!(r["error"].as_str().unwrap().contains(want), "{r}");
            assert_eq!(r["remote"], "[url withheld]", "{r}");
            let told = r.to_string();
            assert!(
                !told.contains("github.example") && !told.contains("hidden"),
                "{r}"
            );
        }
    }
    // a clone with no `origin` (a new repository)
    sh_git(&f.tmp.path().join("repo"), &["remote", "remove", "origin"]);
    for call in [push(), fetch()] {
        let r = ask(&f, call).await;
        let told = r["error"].as_str().unwrap();
        assert!(told.contains("the clone has no remote `origin`"), "{r}");
    }
    assert!(
        f.gh.received_requests().await.unwrap().is_empty(),
        "a token was made"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn push_without_a_token_does_not_reach_the_forge() {
    let f = fx(json!({})).await;
    answer(
        &f.gh,
        "GET",
        &format!("{BASE}/installation"),
        404,
        json!({"message": "Not Found"}),
    )
    .await;
    let forge = forge().await;
    setup(&f, &format!("{}/acme/widgets.git", forge.uri())).await;
    let r = ask(&f, push()).await;
    assert_eq!(r["status"], 404, "{r}");
    assert!(r.get("pushed").is_none(), "{r}");
    assert!(forge.received_requests().await.unwrap().is_empty());
}

/// One line of git's wire protocol: its length in four hex digits, then its text.
fn pkt(line: &str) -> String {
    format!("{:04x}{line}", line.len() + 4)
}

/// A forge that takes the push of whoever brings the minted token: the caller is told what
/// was pushed and where from.
#[tokio::test(flavor = "multi_thread")]
async fn a_push_the_forge_takes_is_told_as_pushed() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    // 401 to every request without the token
    let forge = forge().await;
    let basic = basic_of(&token());
    let refs = format!(
        "{}0000{}0000",
        pkt("# service=git-receive-pack\n"),
        pkt(&format!(
            "{} refs/heads/main\0report-status\n",
            "1".repeat(40)
        ))
    );
    let taken = format!(
        "{}{}0000",
        pkt("unpack ok\n"),
        pkt("ok refs/heads/work/gh\n")
    );
    for (m, p, body, mime) in [
        ("GET", "info/refs", refs, "advertisement"),
        ("POST", "git-receive-pack", taken, "result"),
    ] {
        Mock::given(method(m))
            .and(path(format!("/acme/widgets.git/{p}")))
            .and(header("authorization", basic.as_str()))
            .respond_with(ResponseTemplate::new(200).set_body_raw(
                body.into_bytes(),
                &format!("application/x-git-receive-pack-{mime}"),
            ))
            .with_priority(1)
            .mount(&forge)
            .await;
    }
    setup(&f, &format!("{}/acme/widgets.git", forge.uri())).await;
    // the clone's own settings add no repository to a push
    let repo = f.tmp.path().join("repo");
    sh_git(&repo, &["config", "push.recurseSubmodules", "only"]);
    let r = ask(&f, push()).await;
    assert!(r.get("error").is_none(), "{r}");
    assert_eq!(r["pushed"], true, "{r}");
    assert_eq!(r["repo"], "acme/widgets", "{r}");
    assert_eq!(r["branch"], "work/gh", "{r}");
    assert!(
        std::path::Path::new(r["path"].as_str().unwrap()).ends_with("ws/w"),
        "{r}"
    );
    let posted = forge
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|q| q.method.as_str() == "POST")
        .count();
    assert_eq!(posted, 1, "the branch was sent once");
}

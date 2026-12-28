//! What a caller sees when GitHub answers with an error, and the refusals a verb makes itself
//! (#147), on the mock GitHub. Every reply goes through [`ask`], which fails without printing
//! when a credential stands in it.

use base64::Engine;
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::calls::{issue_facts, summarize_compare};
use crate::tests::{fx, fx_fields, mock_app, pat, requests_to, test_key, token, Fx};

/// The one repo of the fixture, as the API's path.
pub(crate) const BASE: &str = "/repos/acme/widgets";

/// Call the connector. No credential may stand in the reply, so what a later check prints of
/// it holds none.
pub(crate) async fn ask(f: &Fx, payload: Value) -> Value {
    let r = f.call(payload).await;
    let text = r.to_string();
    let (token, pat) = (token(), pat());
    let line = test_key().0.lines().nth(1).expect("a line of the key");
    let held = [token.as_str(), pat.as_str(), line, "BEGIN", "eyJ"]
        .iter()
        .any(|secret| text.contains(secret));
    assert!(!held, "a credential stands in the reply");
    r
}

/// `verb` on acme/widgets, with the fields of `more`.
pub(crate) fn on_widgets(verb: &str, more: Value) -> Value {
    let mut p = json!({"type": verb, "repo": "acme/widgets"});
    for (k, v) in more.as_object().cloned().unwrap_or_default() {
        p[k] = v;
    }
    p
}

/// GitHub's answer to `m p`; one mounted with [`answer_first`] goes before it.
pub(crate) async fn answer(gh: &MockServer, m: &str, p: &str, status: u16, body: Value) {
    Mock::given(method(m))
        .and(path(p))
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
        .mount(gh)
        .await;
}

/// GitHub's answer to `m p`, before any other.
async fn answer_first(gh: &MockServer, m: &str, p: &str, status: u16, body: Value) {
    Mock::given(method(m))
        .and(path(p))
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
        .with_priority(1)
        .mount(gh)
        .await;
}

/// How many `m p` requests GitHub got.
async fn sent(gh: &MockServer, m: &str, p: &str) -> usize {
    requests_to(gh, p)
        .await
        .iter()
        .filter(|r| r.method.as_str() == m)
        .count()
}

/// A GitHub that answers every request of the connector's verbs well: issue #3, the draft
/// pull request #7 on `trunk`, the branch `main` and the file `a.txt`.
async fn healthy(gh: &MockServer) {
    mock_app(gh).await;
    answer(gh, "GET", "/app", 200, json!({"id": 1, "slug": "s"})).await;
    answer(gh, "POST", "/graphql", 200, json!({"data": {}})).await;
    let text = base64::engine::general_purpose::STANDARD.encode("hi");
    for (m, p, status, body) in [
        ("GET", "", 200, json!({"default_branch": "trunk"})),
        ("GET", "/pulls", 200, json!([])),
        ("POST", "/pulls", 201, json!({"number": 9})),
        ("GET", "/issues", 200, json!([])),
        (
            "POST",
            "/issues",
            201,
            json!({"number": 8, "node_id": "I_8"}),
        ),
        (
            "GET",
            "/issues/3",
            200,
            json!({"number": 3, "body": "- [ ] a", "labels": []}),
        ),
        ("PATCH", "/issues/3", 200, json!({"number": 3})),
        ("GET", "/issues/3/comments", 200, json!([])),
        ("POST", "/issues/3/comments", 201, json!({"id": 1})),
        ("GET", "/issues/3/labels", 200, json!([])),
        ("POST", "/issues/3/labels", 200, json!([])),
        ("DELETE", "/issues/3/labels/old", 200, json!([])),
        (
            "GET",
            "/pulls/7",
            200,
            json!({"state": "open", "draft": true, "node_id": "PR_7",
                   "base": {"ref": "trunk"}, "head": {"sha": "abc"}}),
        ),
        (
            "GET",
            "/commits/abc/check-runs",
            200,
            json!({"check_runs": []}),
        ),
        ("GET", "/pulls/7/reviews", 200, json!([])),
        (
            "PUT",
            "/pulls/7/merge",
            200,
            json!({"merged": true, "sha": "m"}),
        ),
        (
            "GET",
            "/branches/main",
            200,
            json!({"commit": {"sha": "abc"}}),
        ),
        (
            "GET",
            "/contents/a.txt",
            200,
            json!({"encoding": "base64", "content": text}),
        ),
    ] {
        answer(gh, m, &format!("{BASE}{p}"), status, body).await;
    }
}

/// Each request of each verb, answered with an error by GitHub: not found, no right, the
/// limit reached, gone, a broken GitHub. The caller gets the status, the request and
/// GitHub's own words, and the verb asks nothing more.
#[tokio::test(flavor = "multi_thread")]
async fn an_error_answer_to_any_request_is_named_and_ends_the_verb() {
    let on = |p: &str| format!("{BASE}{p}");
    let number = |n: u64| json!({"number": n});
    let pr = json!({"branch": "work/x", "title": "T"});
    let comment = json!({"number": 3, "body": "hi"});
    let edit = json!({"number": 3, "old": "- [ ] a", "new": "- [x] a"});
    let field = json!({"project": "P", "item": "I", "field": "F", "value": "V"});
    let issue = json!({"title": "T", "body": "B"});
    let boarded = json!({"title": "T", "body": "B", "project": "P"});
    let close = json!({"number": 3, "state": "closed"});
    let branch =
        json!({"type": "staleness", "versions": [{"repo": "acme/widgets", "branch": "main"}]});
    let moved = json!({"type": "staleness", "issue": {"repo": "acme/widgets", "number": 3}});
    let cases = [
        (json!({"type": "whoami"}), "GET", "/app".to_string(), 401),
        (
            on_widgets("read_file", json!({"path": "a.txt"})),
            "GET",
            on("/contents/a.txt"),
            403,
        ),
        (on_widgets("pr_create", pr.clone()), "GET", on(""), 404),
        (
            on_widgets("pr_create", pr.clone()),
            "GET",
            on("/pulls"),
            403,
        ),
        (on_widgets("pr_create", pr), "POST", on("/pulls"), 422),
        (on_widgets("issues", json!({})), "GET", on("/issues"), 429),
        (
            on_widgets("issue_view", number(3)),
            "GET",
            on("/issues/3/comments"),
            500,
        ),
        (
            on_widgets("comment", comment),
            "POST",
            on("/issues/3/comments"),
            403,
        ),
        (
            on_widgets("label", json!({"number": 3, "add": ["new"]})),
            "POST",
            on("/issues/3/labels"),
            403,
        ),
        (
            on_widgets("label", json!({"number": 3, "remove": ["old"]})),
            "DELETE",
            on("/issues/3/labels/old"),
            403,
        ),
        (
            on_widgets("label", json!({"number": 3, "remove": ["old"]})),
            "GET",
            on("/issues/3/labels"),
            500,
        ),
        (
            on_widgets("pr_status", number(7)),
            "GET",
            on("/pulls/7"),
            404,
        ),
        (
            on_widgets("pr_status", number(7)),
            "GET",
            on("/commits/abc/check-runs"),
            500,
        ),
        (
            on_widgets("pr_status", number(7)),
            "GET",
            on("/pulls/7/reviews"),
            403,
        ),
        (on_widgets("merge", number(7)), "GET", on(""), 404),
        (on_widgets("merge", number(7)), "GET", on("/pulls/7"), 404),
        (
            on_widgets("merge", number(7)),
            "GET",
            on("/commits/abc/check-runs"),
            502,
        ),
        (
            on_widgets("merge", number(7)),
            "POST",
            "/graphql".to_string(),
            403,
        ),
        (branch, "GET", on("/branches/main"), 404),
        (moved, "GET", on("/issues/3"), 410),
        (
            on_widgets("issue_edit", edit.clone()),
            "GET",
            on("/issues/3"),
            404,
        ),
        (
            on_widgets("issue_edit", edit),
            "PATCH",
            on("/issues/3"),
            403,
        ),
        (
            on_widgets("project_field_set", field),
            "POST",
            "/graphql".to_string(),
            403,
        ),
        (
            on_widgets("issue_create", issue.clone()),
            "GET",
            on("/issues"),
            403,
        ),
        (
            on_widgets("issue_create", issue),
            "POST",
            on("/issues"),
            410,
        ),
        (
            on_widgets("issue_create", boarded),
            "POST",
            "/graphql".to_string(),
            500,
        ),
        (
            on_widgets("issue_state", close.clone()),
            "GET",
            on("/issues/3"),
            404,
        ),
        (
            on_widgets("issue_state", close),
            "PATCH",
            on("/issues/3"),
            403,
        ),
    ];
    for (payload, m, p, status) in cases {
        let f = fx(json!({})).await;
        healthy(&f.gh).await;
        answer_first(&f.gh, m, &p, status, json!({"message": "no luck"})).await;
        let verb = payload["type"].as_str().unwrap().to_string();
        let r = ask(&f, payload).await;
        assert_eq!(
            r["error"],
            json!(format!(
                "team_github {verb}: GitHub answered {status} to {m} {p}: no luck"
            )),
            "{r}"
        );
        assert_eq!(r["status"], json!(status), "{r}");
        if verb == "merge" {
            assert_eq!(r["reason"], "github_error", "{r}");
        }
        let seen = f.gh.received_requests().await.unwrap();
        let last = seen.last().expect("GitHub was asked");
        assert_eq!(
            (last.method.as_str(), last.url.path()),
            (m, p.as_str()),
            "{verb} asked on after the error"
        );
    }
}

/// A personal token GitHub no longer takes: the caller is told, and nothing is made.
#[tokio::test(flavor = "multi_thread")]
async fn a_personal_token_github_refuses_is_told_and_nothing_is_made() {
    let f = fx_fields(json!({}), json!({"token": pat()})).await;
    healthy(&f.gh).await;
    answer(
        &f.gh,
        "GET",
        "/user",
        401,
        json!({"message": "Bad credentials"}),
    )
    .await;
    for payload in [
        json!({"type": "whoami"}),
        on_widgets("comment", json!({"number": 3, "body": "hi"})),
        on_widgets("issue_create", json!({"title": "T", "body": "B"})),
    ] {
        let verb = payload["type"].as_str().unwrap().to_string();
        let r = ask(&f, payload).await;
        assert_eq!(
            r["error"],
            json!(format!(
                "team_github {verb}: GitHub answered 401 to GET /user: Bad credentials"
            )),
            "{r}"
        );
    }
    let seen = f.gh.received_requests().await.unwrap();
    assert!(seen.iter().all(|r| r.method.as_str() == "GET"));
}

/// Every verb that names a repo refuses one off the allowlist, asks GitHub nothing, and
/// stands in the call log under its own name with the target the caller named.
#[tokio::test(flavor = "multi_thread")]
async fn every_verb_refuses_a_repo_off_the_allowlist_and_is_logged_by_name() {
    let f = fx(json!({})).await;
    let cases = [
        ("pr_create", json!({"branch": "work/x", "title": "T"})),
        ("issues", json!({})),
        ("issue_create", json!({"title": "T", "body": "B"})),
        (
            "project_field_set",
            json!({"project": "P", "item": "I", "field": "F", "value": "V"}),
        ),
        ("read_file", json!({"path": "a.txt"})),
        ("issue_view", json!({"number": 3})),
        ("issue_edit", json!({"number": 3, "old": "a", "new": "b"})),
        ("issue_state", json!({"number": 3, "state": "closed"})),
        ("label_events", json!({"number": 3})),
        ("comment", json!({"number": 3, "body": "hi"})),
        ("label", json!({"number": 3, "add": ["a"]})),
        ("pr_status", json!({"number": 3})),
        ("merge", json!({"number": 3})),
    ];
    let mut logged = Vec::new();
    for (verb, more) in cases {
        let numbered = more.get("number").is_some();
        let mut p = on_widgets(verb, more);
        p["repo"] = json!("evil/other");
        let r = ask(&f, p).await;
        assert_eq!(r["reason"], "bad_arg", "{verb}: {r}");
        assert_eq!(r["repo"], "evil/other", "{verb}: {r}");
        assert_eq!(
            r["error"],
            json!(format!(
                "team_github {verb}: `evil/other` is not in this connector's repos (acme/widgets)"
            ))
        );
        let target = if numbered {
            "evil/other#3"
        } else {
            "evil/other"
        };
        logged.push(json!({"verb": verb, "target": target, "result": "refused"}));
    }
    assert!(f.gh.received_requests().await.unwrap().is_empty());
    let rf = ask(&f, json!({"type": "reflect"})).await;
    assert_eq!(rf["recent_calls"], json!(logged));
}

#[tokio::test(flavor = "multi_thread")]
async fn read_file_refuses_a_path_that_is_not_plain_before_any_request() {
    let f = fx(json!({})).await;
    for p in ["/etc/hosts", "a//b", "a/", "a/../b"] {
        let r = ask(&f, on_widgets("read_file", json!({"path": p}))).await;
        assert_eq!(r["reason"], "bad_arg", "{p}: {r}");
        assert_eq!(r["path"], p, "{r}");
        assert!(
            r["error"].as_str().unwrap().contains("must be relative"),
            "{r}"
        );
    }
    assert!(f.gh.received_requests().await.unwrap().is_empty());
}

/// An answer that holds no text file is refused by what it is, never given as text.
#[tokio::test(flavor = "multi_thread")]
async fn read_file_refuses_an_answer_that_is_no_text_file() {
    let f = fx(json!({})).await;
    mock_app(&f.gh).await;
    let bytes = base64::engine::general_purpose::STANDARD.encode([0xff_u8, 0xfe]);
    for (name, body, want) in [
        (
            "broken",
            json!({"encoding": "base64", "content": "%%%"}),
            "is not valid base64",
        ),
        (
            "folder",
            json!([{"name": "a.txt"}]),
            "has no base64 content",
        ),
        (
            "large",
            json!({"encoding": "none", "content": ""}),
            "has no base64 content",
        ),
        (
            "picture",
            json!({"encoding": "base64", "content": bytes}),
            "is not UTF-8 text",
        ),
    ] {
        answer(&f.gh, "GET", &format!("{BASE}/contents/{name}"), 200, body).await;
        let r = ask(&f, on_widgets("read_file", json!({"path": name}))).await;
        assert_eq!(r["reason"], "bad_arg", "{name}: {r}");
        assert_eq!(r["path"], name, "{r}");
        assert!(r["error"].as_str().unwrap().contains(want), "{name}: {r}");
        assert!(r.get("text").is_none(), "{name}: {r}");
    }
}

/// `main` and `master` are refused unasked; the default branch, whatever its name, is
/// refused once GitHub has named it.
#[tokio::test(flavor = "multi_thread")]
async fn pr_create_from_a_base_branch_opens_nothing() {
    let f = fx(json!({})).await;
    healthy(&f.gh).await;
    for (branch, asked) in [("master", false), ("trunk", true)] {
        let r = ask(
            &f,
            on_widgets("pr_create", json!({"branch": branch, "title": "T"})),
        )
        .await;
        assert_eq!(r["reason"], "bad_arg", "{r}");
        assert_eq!(r["branch"], branch, "{r}");
        assert!(
            r["error"].as_str().unwrap().contains("is a base branch"),
            "{r}"
        );
        let seen = f.gh.received_requests().await.unwrap();
        assert_eq!(!seen.is_empty(), asked, "{branch}");
    }
    assert_eq!(sent(&f.gh, "POST", &format!("{BASE}/pulls")).await, 0);
}

/// GraphQL says no inside a 200: the draft was not made ready, so nothing is merged.
#[tokio::test(flavor = "multi_thread")]
async fn merge_stops_at_a_draft_that_could_not_be_made_ready() {
    let f = fx(json!({})).await;
    healthy(&f.gh).await;
    answer_first(
        &f.gh,
        "POST",
        "/graphql",
        200,
        json!({"errors": [{"message": "not yours"}]}),
    )
    .await;
    let r = ask(&f, on_widgets("merge", json!({"number": 7}))).await;
    let e = r["error"].as_str().unwrap();
    assert!(e.contains("#7 could not be marked ready"), "{r}");
    assert!(e.contains("not yours"), "{r}");
    assert_eq!(r["number"], 7, "{r}");
    assert_eq!(
        sent(&f.gh, "PUT", &format!("{BASE}/pulls/7/merge")).await,
        0
    );
}

/// A 200 that does not say `merged` is no merge.
#[tokio::test(flavor = "multi_thread")]
async fn merge_that_github_did_not_make_is_an_error_with_its_message() {
    for (body, want) in [
        (
            json!({"merged": false, "message": "Base branch was modified"}),
            "GitHub did not merge #7: Base branch was modified",
        ),
        (json!({}), "GitHub did not merge #7: no message"),
    ] {
        let f = fx(json!({})).await;
        healthy(&f.gh).await;
        answer_first(&f.gh, "PUT", &format!("{BASE}/pulls/7/merge"), 200, body).await;
        let r = ask(&f, on_widgets("merge", json!({"number": 7}))).await;
        assert!(r["error"].as_str().unwrap().contains(want), "{r}");
        assert!(r.get("merged").is_none(), "{r}");
    }
}

/// The issue stands and only the board refused it: the caller gets the issue's number, so
/// it does not open a second one.
#[tokio::test(flavor = "multi_thread")]
async fn issue_create_names_the_issue_a_board_refused() {
    let f = fx(json!({})).await;
    healthy(&f.gh).await;
    let plain = ask(
        &f,
        on_widgets("issue_create", json!({"title": "T", "body": "B"})),
    )
    .await;
    assert_eq!(plain["added_to_board"], false, "{plain}");
    assert_eq!(sent(&f.gh, "POST", "/graphql").await, 0, "no board asked");

    answer_first(
        &f.gh,
        "POST",
        "/graphql",
        200,
        json!({"errors": [{"message": "no such board"}]}),
    )
    .await;
    let r = ask(
        &f,
        on_widgets(
            "issue_create",
            json!({"title": "T", "body": "B", "project": "PVT_1"}),
        ),
    )
    .await;
    let e = r["error"].as_str().unwrap();
    assert!(
        e.contains("#8 was created but not added to the board"),
        "{r}"
    );
    assert!(e.contains("no such board"), "{r}");
    assert_eq!(r["project"], "PVT_1", "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn issue_state_refuses_a_pull_request() {
    let f = fx(json!({})).await;
    healthy(&f.gh).await;
    let p = format!("{BASE}/issues/3");
    answer_first(
        &f.gh,
        "GET",
        &p,
        200,
        json!({"number": 3, "labels": [], "pull_request": {}}),
    )
    .await;
    let r = ask(
        &f,
        on_widgets("issue_state", json!({"number": 3, "state": "closed"})),
    )
    .await;
    assert_eq!(r["reason"], "bad_arg", "{r}");
    assert!(
        r["error"]
            .as_str()
            .unwrap()
            .contains("#3 is a pull request, not an issue"),
        "{r}"
    );
    assert_eq!(sent(&f.gh, "PATCH", &p).await, 0);
}

/// Every conclusion of GitHub's that is no pass makes the summary `failure` and is named by
/// `merge`; `neutral` and `skipped` are passes.
#[tokio::test(flavor = "multi_thread")]
async fn each_conclusion_of_a_check_is_told_as_a_pass_or_a_failure() {
    let f = fx(json!({})).await;
    healthy(&f.gh).await;
    let bad = [
        "failure",
        "timed_out",
        "cancelled",
        "action_required",
        "startup_failure",
    ];
    let good = ["success", "neutral", "skipped"];
    let run = |c: &str| json!({"name": c, "status": "completed", "conclusion": c});
    let told = bad
        .iter()
        .map(|c| (*c, "failure"))
        .chain(good.iter().map(|c| (*c, "success")));
    for (n, (conclusion, want)) in told.enumerate() {
        let n = n + 20;
        answer(
            &f.gh,
            "GET",
            &format!("{BASE}/pulls/{n}"),
            200,
            json!({"state": "open", "head": {"sha": format!("s{n}")}}),
        )
        .await;
        answer(
            &f.gh,
            "GET",
            &format!("{BASE}/commits/s{n}/check-runs"),
            200,
            json!({"check_runs": [run(conclusion)]}),
        )
        .await;
        answer(
            &f.gh,
            "GET",
            &format!("{BASE}/pulls/{n}/reviews"),
            200,
            json!([{"user": {"login": "ann"}, "state": "COMMENTED"}]),
        )
        .await;
        let r = ask(&f, on_widgets("pr_status", json!({"number": n}))).await;
        assert_eq!(r["checks_summary"], want, "{conclusion}: {r}");
        assert_eq!(r["review_state"], "commented", "{r}");
    }
    answer_first(
        &f.gh,
        "GET",
        &format!("{BASE}/commits/abc/check-runs"),
        200,
        json!({"check_runs": bad.iter().chain(&good).map(|c| run(c)).collect::<Vec<_>>()}),
    )
    .await;
    let r = ask(&f, on_widgets("pr_status", json!({"number": 7}))).await;
    assert_eq!(r["review_state"], "none", "nobody reviewed it: {r}");
    let r = ask(&f, on_widgets("merge", json!({"number": 7}))).await;
    let named: Vec<String> = bad.iter().map(|c| format!("{c} ({c})")).collect();
    assert_eq!(r["not_passed"], json!(named), "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn staleness_mints_one_token_for_all_it_asks_of_a_repo() {
    let f = fx(json!({})).await;
    healthy(&f.gh).await;
    let main = json!({"repo": "acme/widgets", "branch": "main"});
    let r = ask(
        &f,
        json!({"type": "staleness", "versions": [main.clone(), main],
               "issue": {"repo": "acme/widgets", "number": 3, "source_version": "x"}}),
    )
    .await;
    assert_eq!(r["repos"].as_array().unwrap().len(), 2, "{r}");
    assert_eq!(r["issue"]["number"], 3, "{r}");
    assert_eq!(
        sent(&f.gh, "POST", "/app/installations/42/access_tokens").await,
        1
    );
}

#[test]
fn staleness_facts_left_out_by_github_count_as_a_change() {
    // no time to compare with the recorded one: it cannot be called unchanged
    let facts = issue_facts(&json!({"number": 7}), Some("2026-10-27T10:00:00Z"));
    assert_eq!(facts["changed"], true, "{facts}");
    assert_eq!(facts["updated_at"], Value::Null, "{facts}");
    // GitHub counts more commits than it lists
    let cmp = json!({"status": "ahead", "ahead_by": 3, "commits": [{"sha": "a"}], "files": []});
    let s = summarize_compare(&cmp, Some("old"), "head");
    assert_eq!(s["truncated"], true, "{s}");
    assert_eq!(s["commits"], json!([{"sha": "a", "subject": ""}]), "{s}");
}

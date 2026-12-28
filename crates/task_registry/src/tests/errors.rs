//! The refusals no other test reaches (#147): a store or a tracker that answers with an
//! error, a task that is not there, rows and issues that are none.

use super::*;

fantastic_kernel::stand_in_verbs!(odd_verbs {
    ReadV "read" { kinds: Option<Vec<String>>, order: Option<String>, limit: Option<u64> },
});

/// A store stand-in: every `read` gets the `answer` its record holds.
pub(super) struct OddStoreBundle;

#[async_trait]
impl Handler for OddStoreBundle {
    stand_in!("odd_store", odd_verbs);
    async fn handle(
        &self,
        agent_id: &AgentId,
        _call: Self::Call,
        kernel: &Arc<Kernel>,
    ) -> Result<Reply, BundleError> {
        let answer = kernel
            .resolve_target(agent_id.as_str())
            .and_then(|a| a.record().meta.get("answer").cloned());
        Ok(Some(answer.unwrap_or(Value::Null)))
    }
}

/// What `list` of a registry says whose store answers every read with `answer`.
async fn list_over(answer: Value) -> Value {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    create(
        &r.kernel,
        json!({"handler_module": "odd_store.tools", "id": "odd", "answer": answer}),
    )
    .await;
    create(
        &r.kernel,
        json!({"handler_module": HANDLER_MODULE, "id": "tr_odd", "task_store_id": "odd",
               "can": {"odd": {"call": ["read"]}}}),
    )
    .await;
    send(&r.kernel, "tr_odd", json!({"type": "list"})).await
}

/// One whole call of each verb that writes, on the task `t`.
fn writes() -> [Value; 5] {
    [
        json!({"type": "add", "id": "new", "source": "gh:o/r#1"}),
        json!({"type": "assign", "id": "t", "holder": "worker"}),
        json!({"type": "status", "id": "t", "status": "done"}),
        json!({"type": "report", "id": "t", "state": "done", "result": "ok"}),
        json!({"type": "pull"}),
    ]
}

#[tokio::test]
async fn a_change_of_a_task_that_is_not_there_is_refused_by_name() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    for payload in [
        json!({"type": "assign", "id": "ghost", "holder": "worker"}),
        json!({"type": "report", "id": "ghost", "state": "done"}),
    ] {
        let verb = payload["type"].as_str().unwrap().to_string();
        let out = r.call("lead", payload).await;
        assert_eq!(out["reason"], "not_found", "{out}");
        assert_eq!(
            out["error"],
            json!(format!("{verb}: task 'ghost' not found"))
        );
    }
    assert_eq!(task_rows(&r).await, 0, "no row was written");
}

/// A store that lets the registry read and not write: no write says it took, nobody is told
/// of a change, and the tasks are as they were.
#[tokio::test]
async fn a_write_the_store_refuses_is_refused_and_changes_nothing() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.make_tracker("gh_err", json!(["o/a"]), json!({"o/a": [{"number": 1}]}))
        .await;
    r.add("lead", "t", json!({})).await;
    let before = r.call("lead", json!({"type": "list"})).await;
    let mut rx = watcher(&r, "_t_view").await;
    fantastic_kernel::test_support::grant(&r.kernel, "tr", &r.store, json!({"call": ["read"]}));
    for payload in writes() {
        let out = r.call("lead", payload.clone()).await;
        assert_eq!(out["reason"], "store_refused", "{payload}: {out}");
        assert!(
            out["store_error"].as_str().is_some_and(|e| !e.is_empty()),
            "{payload}: {out}"
        );
        assert!(out.get("created").is_none(), "{payload}: {out}");
    }
    assert_eq!(changes(&mut rx), Vec::<Value>::new());
    assert_eq!(r.call("lead", json!({"type": "list"})).await, before);
}

/// Every verb reads before it answers or writes: a store that refuses the read stops each.
#[tokio::test]
async fn a_read_the_store_refuses_stops_every_verb() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.make_tracker("gh_shut", json!(["o/a"]), json!({"o/a": [{"number": 1}]}))
        .await;
    r.add("lead", "t", json!({})).await;
    assert!(fantastic_kernel::test_support::revoke(
        &r.kernel, "tr", &r.store
    ));
    let reads = [json!({"type": "list"}), json!({"type": "get", "id": "t"})];
    for payload in writes().into_iter().chain(reads) {
        let out = r.call("lead", payload.clone()).await;
        assert_eq!(out["reason"], "store_refused", "{payload}: {out}");
        assert_eq!(out["store_reason"], "unknown_agent", "{payload}: {out}");
    }
    assert_eq!(task_rows(&r).await, 1, "no row was written");
}

/// The store's own words and code reach the caller, an error that is no text too.
#[tokio::test]
async fn a_store_that_answers_with_an_error_is_told_in_its_own_words() {
    for (answer, words, code) in [
        (
            json!({"error": "disk full", "reason": "limit"}),
            "disk full",
            json!("limit"),
        ),
        (json!({"error": {"code": 5}}), "{\"code\":5}", Value::Null),
    ] {
        let out = list_over(answer).await;
        assert_eq!(out["reason"], "store_refused", "{out}");
        assert_eq!(
            out["error"],
            json!(format!("store 'odd' refused: {words}")),
            "{out}"
        );
        assert_eq!(out["store_error"], words, "{out}");
        assert_eq!(out["store_reason"], code, "{out}");
    }
}

/// A row without a task's id or without a task in it is passed over; of two rows without a
/// number of their own the later one is the task.
#[tokio::test]
async fn a_row_that_holds_no_task_is_passed_over() {
    let out = list_over(json!({"rows": [
        {"task_id": "t1", "content": {"id": "t1", "status": "waiting"}},
        {"task_id": "t2"},
        {"task_id": "t3", "content": "a text"},
        {"content": {"id": "t4"}},
        {"task_id": "t1", "content": {"id": "t1", "status": "done"}},
    ]}))
    .await;
    assert_eq!(
        out["tasks"],
        json!([{"id": "t1", "status": "done"}]),
        "{out}"
    );
    // an answer without rows holds no task
    let none = list_over(json!({"rows": null})).await;
    assert_eq!(none["tasks"], json!([]), "{none}");
}

/// The tracker does not answer the registry: `pull` says so and adds nothing.
#[tokio::test]
async fn a_pull_whose_tracker_does_not_answer_is_refused() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.make_tracker("gh_mute", json!(["o/a"]), json!({"o/a": [{"number": 1}]}))
        .await;
    assert!(fantastic_kernel::test_support::revoke(
        &r.kernel, "tr", "gh_mute"
    ));
    let out = r.call("lead", json!({"type": "pull"})).await;
    assert_eq!(out["reason"], "not_found", "{out}");
    assert!(
        out["error"]
            .as_str()
            .unwrap()
            .starts_with("pull: tracker 'gh_mute' did not reflect: "),
        "{out}"
    );
    assert_eq!(task_rows(&r).await, 0);
}

/// A repo the tracker names twice gives each issue once, an entry without a number none, and
/// a tracker whose `repos` is no list nothing.
#[tokio::test]
async fn a_pull_takes_each_numbered_issue_once() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.make_tracker(
        "gh_twice",
        json!(["o/a", "o/a"]),
        json!({"o/a": [{"title": "no number"}, {"number": 2}]}),
    )
    .await;
    let out = r.call("lead", json!({"type": "pull"})).await;
    assert_eq!(
        out,
        json!({"created": ["o/a#2"], "skipped": [["o/a#2", "already a task"]]})
    );
    r.make_tracker("gh_text", json!("o/a"), json!({"o/a": [{"number": 3}]}))
        .await;
    let out = r.call("lead", json!({"type": "pull"})).await;
    assert_eq!(out, json!({"created": [], "skipped": []}));
}

/// The first task a `pull` stores takes the older copies of every task with it, as an `add`
/// does.
#[tokio::test]
async fn a_pull_takes_the_older_copies_with_it() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.make_tracker("gh_copies", json!(["o/a"]), json!({"o/a": [{"number": 1}]}))
        .await;
    let t = r.add("lead", "t", json!({"holder": "worker"})).await;
    old_copies(&r, &t, 3).await;
    assert_eq!(task_rows(&r).await, 4);
    let out = r.call("lead", json!({"type": "pull"})).await;
    assert_eq!(out["created"], json!(["o/a#1"]), "{out}");
    assert_eq!(task_rows(&r).await, 2);
    let got = r.call("lead", json!({"type": "get", "id": "t"})).await;
    assert_eq!(got["holder"], "worker", "{got}");
}

/// The operator is above every agent: it reports for any of them, and for none when it names
/// none.
#[tokio::test]
async fn the_operator_reports_for_any_agent_or_for_none() {
    let tmp = TempDir::new().unwrap();
    let r = rig(&tmp).await;
    r.add("lead", "t", json!({})).await;
    let of_worker = r
        .op(json!({"type": "report", "id": "t", "from": "worker", "state": "running"}))
        .await;
    assert_eq!(of_worker["report"]["from"], "worker", "{of_worker}");
    let own = r
        .op(json!({"type": "report", "id": "t", "state": "done"}))
        .await;
    assert_eq!(own["report"]["from"], Value::Null, "{own}");
    assert_eq!(own["report"]["state"], "done", "{own}");
}

/// What the page mounts for a registry is its own view, whatever its record says.
#[test]
fn the_bundle_gives_the_page_its_own_view() {
    let module = Handler::renderer(&TaskRegistryBundle::default(), &Map::new())
        .expect("the registry is drawn");
    assert_eq!(module, team_agent_view::renderer(VIEW, VIEW_MODEL, &[]));
    assert!(!module.contains("{{"), "every placeholder is filled");
}

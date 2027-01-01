//! A new team in bundles mode: the fixed agents of `crates/team/blueprint.yaml`, written by
//! the first run with fantastic's `seed_dir_with` ([`crate::hydrate`]) and rehydrated from
//! disk after, as fantastic rehydrates its own. The ids are fixed because the bundle cards
//! name the tool agents by id in their grants (fantastic's import would give every agent a
//! fresh id: `github` becomes `github_1`).
//!
//! The ids: the main lead [`LEAD`]; under it (team #491) the bundles registry [`BUNDLES`], the
//! GitHub connector [`GITHUB`], the task registry [`TASKS`] (its tracker is the connector) and the
//! worker's tools [`WORKER_EXEC`] and [`WORKER_FILES`]. The cards (the
//! stock bundles, embedded meta bundles in [`crate::bundles`]) are the kernel's own: registered
//! in RAM, nothing written to the folder; the registry reads them from the kernel.
//!
//! There is no code here that creates, updates or grants an agent: the blueprint is the
//! one declaration.

use crate::tree::BUNDLES_ID;

/// The main lead: the agent the person chats with.
pub const LEAD: &str = "lead";
/// The bundles registry (`agentic_resources`, crates/agentic_resources).
pub const BUNDLES: &str = BUNDLES_ID;
/// The GitHub connector: the tracker of the tasks and the source control.
pub const GITHUB: &str = "github";
/// The task registry (`task_registry`, crates/task_registry): the team's one tasks agent.
pub const TASKS: &str = "tasks";
/// The worker's restricted exec.
pub const WORKER_EXEC: &str = "worker_exec";
/// The worker's file bridge on the work folder.
pub const WORKER_FILES: &str = "worker_files";

/// The stock AI store.
pub const MEMORY: &str = "memory";
/// The stock file bridge on the work folder.
pub const FILES: &str = "files";

/// What the lead may call on the bundles registry (`create`, and `reflect`: the cards it may
/// start). Who runs is base's `reflect {tree: "ids", handler_modules}`.
pub const LEAD_BUNDLES_VERBS: [&str; 2] = ["create", "reflect"];

/// What the lead may change on the stock `files`, the file list the page shows the person: the
/// folder it serves and what of it shows. The line includes every verb there, so also the ones
/// its `system_prompt_file` is read and followed with through its `file_bridge_id`.
pub const LEAD_FILES_FIELDS: [&str; 2] = ["root", "allow"];

/// What the lead may change on the stock `background`: the one the page draws (#587).
pub const LEAD_BACKGROUND_FIELDS: [&str; 1] = ["background"];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundles;
    use crate::test_boot::{as_caller, boot_at, Booted, Seed};
    use crate::tree::ROOT_ID;
    use fantastic_kernel::{AgentId, Item, Kernel};
    use serde_json::{json, Value};
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::sync::Arc;

    #[tokio::test(flavor = "multi_thread")]
    async fn the_stock_bundles_are_the_kernels_own_and_nothing_is_written() {
        let dir = tempfile::TempDir::new().unwrap();
        let booted = boot_at(dir.path(), Seed::Team, &[], None).await;
        let rows = booted.bundles.folder_rows();
        for (name, _) in bundles::ALL {
            let row = rows
                .iter()
                .find(|r| r["name"] == name)
                .unwrap_or_else(|| panic!("{name}: {rows:?}"));
            assert_eq!(row["source"], "embedded", "{row}");
            assert_eq!(
                row["base"],
                fantastic_ai_core::chat_bundle::HANDLER_MODULE,
                "{row}"
            );
        }
        assert!(
            !dir.path().join(".fantastic/bundles").exists(),
            "the first run writes no bundle"
        );
        booted.stop().await;
    }

    /// A bundle a person puts in the team's folder adds to the shipped ones, or stands in place
    /// of the shipped one of its name; the others stay the binary's own.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_bundle_in_the_teams_folder_adds_to_or_replaces_a_stock_one() {
        let dir = tempfile::TempDir::new().unwrap();
        crate::hydrate::seed(dir.path()).unwrap();
        for (name, directive) in [("worker", "the house rules"), ("scribe", "take notes")] {
            let at = dir.path().join(".fantastic/bundles").join(name);
            std::fs::create_dir_all(&at).unwrap();
            let text = format!(
                "base: ai_chat.tools\nsentence: A bundle of this team.\nrecord:\n  post_system_prompt: {directive}\n"
            );
            std::fs::write(at.join("bundle.yaml"), text).unwrap();
        }
        let booted = boot_at(dir.path(), Seed::Team, &[], None).await;
        let cards = team_agentic_resources::cards::of(&booted);
        let directive = |name: &str| {
            let of_name = cards.iter().filter(|c| c.name == name);
            of_name.map(|c| c.directive.trim()).collect::<Vec<_>>()
        };
        assert_eq!(directive("worker"), ["the house rules"]);
        assert_eq!(directive("scribe"), ["take notes"]);
        assert_eq!(cards.len(), bundles::ALL.len() + 1, "{cards:?}");
        for (name, text) in bundles::ALL.into_iter().filter(|(n, _)| *n != "worker") {
            let shipped = bundles::parse_card(text, name).unwrap().directive;
            assert_eq!(directive(name), [shipped.trim()], "{name}");
        }
        booted.stop().await;
    }

    /// An agent that stands for a lead or a worker (the real ones are backends that need a
    /// model): a test makes its calls AS IT ([`as_caller`]), so the gate and `create` see a
    /// real lead.
    struct CallerBundle;

    type SentLog = Arc<std::sync::Mutex<Vec<(String, Value)>>>;

    /// The `send`s the `caller.tools` agents of each folder received, by the kernel's
    /// work dir (an `Extra` is a plain fn and carries no state).
    static LOGS: std::sync::Mutex<BTreeMap<std::path::PathBuf, SentLog>> =
        std::sync::Mutex::new(BTreeMap::new());

    fn log_of(dir: &Path) -> SentLog {
        LOGS.lock()
            .unwrap()
            .entry(dir.to_path_buf())
            .or_default()
            .clone()
    }

    fn register_caller(reg: &mut fantastic_kernel::BundleRegistry) {
        reg.register("caller.tools", CallerBundle);
    }

    /// The stock bundles on the stand-in, so a created lead or worker makes its calls as
    /// itself (a real lead keeps them on the AI agent).
    fn bundles_on_the_caller(reg: &mut fantastic_kernel::BundleRegistry) {
        for (name, text) in bundles::ALL {
            reg.register_meta_yaml(
                name,
                &text.replace("base: ai_chat.tools", "base: caller.tools"),
            )
            .unwrap();
        }
    }

    fantastic_kernel::stand_in_verbs!(caller_verbs {
        SendV "send" { text: Option<String>, client_id: String },
        SubagentV "subagent" {
            id: Option<String>, fields: Option<serde_json::Map<String, serde_json::Value>>,
        },
    });

    #[async_trait::async_trait]
    impl fantastic_kernel::bundle::Handler for CallerBundle {
        stand_in_body!(caller_verbs);

        fn name(&self) -> &str {
            "caller"
        }

        async fn handle(
            &self,
            agent_id: &AgentId,
            call: Self::Call,
            kernel: &Arc<Kernel>,
        ) -> Result<fantastic_kernel::bundle::Reply, fantastic_kernel::bundle::BundleError>
        {
            let payload = &call.payload();
            match payload["type"].as_str() {
                // what a digest or a first message hands the agent
                Some("send") => {
                    log_of(&kernel.work_dir().unwrap())
                        .lock()
                        .unwrap()
                        .push((agent_id.as_str().to_string(), payload.clone()));
                    Ok(Some(json!({"ok": true})))
                }
                // a test stand-in for base's `subagent`: a child of this agent made as a
                // copy of its record (minus its own keys) with `fields` over it, for the asker
                Some("subagent") => {
                    let src = kernel.resolve_target(agent_id.as_str()).unwrap();
                    let mut meta = src.record().meta;
                    for k in [
                        "id",
                        "parent_id",
                        "handler_module",
                        "display_name",
                        "delete_lock",
                        "type",
                        "can",
                    ] {
                        meta.remove(k);
                    }
                    let mut hm = src.handler_module.clone().unwrap_or_default();
                    if let Some(Value::Object(f)) = payload.get("fields") {
                        for (k, v) in f {
                            match (k.as_str(), v.as_str()) {
                                ("handler_module", Some(h)) => hm = h.to_string(),
                                _ => {
                                    meta.insert(k.clone(), v.clone());
                                }
                            }
                        }
                    }
                    if let Some(id) = payload.get("id").and_then(Value::as_str) {
                        meta.insert("id".into(), json!(id));
                    }
                    meta.insert("type".into(), json!("create_agent"));
                    meta.insert("handler_module".into(), json!(hm));
                    meta.insert("parent_id".into(), json!(agent_id.as_str()));
                    let d = kernel.defer().unwrap();
                    let k = Arc::clone(kernel);
                    let asker = fantastic_kernel::Asker::current().unwrap();
                    kernel
                        .call_for_then(
                            &asker,
                            Item::new("kernel", Value::Object(meta)),
                            move |out| async move {
                                let reply = match out.result.get("id") {
                                    Some(id) => json!({"id": id}),
                                    None => out.result,
                                };
                                k.settle_deferred(
                                    d.pid(),
                                    fantastic_kernel::Outcome::of_reply(Some(d.pid()), reply),
                                );
                            },
                        )
                        .await;
                    Ok(None)
                }
                _ => Ok(None),
            }
        }
    }

    /// The shipped provider the lead names (the stand-ins never call it).
    const PROV: &str = "provider";

    /// ai_core keeps process-wide state keyed by agent id (the in-flight passes, the
    /// backends, the prompt files), and every real lead is `lead`: the tests that run one
    /// take turns, as two apps in one process never would share an id.
    static REAL_LEAD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    /// The agent `id` of a blueprint document, wherever it sits.
    fn entry_mut<'a>(list: &'a mut Value, id: &str) -> Option<&'a mut Value> {
        for e in list.as_array_mut()? {
            if e["id"] == id {
                return Some(e);
            }
            if let Some(found) = e.get_mut("agents").and_then(|kids| entry_mut(kids, id)) {
                return Some(found);
            }
        }
        None
    }

    /// The blueprint these tests seed: the team's own, with the lead and the shipped provider
    /// on `caller.tools`, or the shipped provider filled in for `real_lead`'s endpoint with a
    /// file key store under it, as a person fills it in before start.
    fn test_blueprint(dir: &Path, real_lead: Option<&str>) -> String {
        let mut doc: Value =
            serde_yaml::from_str(&crate::hydrate::blueprint_text(dir).unwrap()).unwrap();
        let list = &mut doc["agents"];
        // a team set up by its records: the lead names the shipped provider
        entry_mut(list, LEAD).unwrap()["provider_id"] = json!(PROV);
        let reg = entry_mut(list, BUNDLES).unwrap();
        let lead_rules = reg["rules"]["create"]["lead"].clone();
        match real_lead {
            None => {
                // the lead on the stand-in starts what the lead bundle starts
                reg["rules"]["create"]["caller.tools"] = lead_rules;
                let lead = entry_mut(list, LEAD).unwrap();
                lead["handler_module"] = json!("caller.tools");
                entry_mut(list, PROV).unwrap()["handler_module"] = json!("caller.tools");
            }
            Some(endpoint) => {
                let host = endpoint
                    .trim_start_matches("http://")
                    .split('/')
                    .next()
                    .unwrap()
                    .to_string();
                // the sub-lead stand-in's bundle (made below) is one the lead may start: the
                // registry's rules name it, with the lead's lines
                reg["rules"]["create"]["lead"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!("lead_stand_in"));
                reg["rules"]["lines"]["lead_stand_in"] = reg["rules"]["lines"]["lead"].clone();
                let lead = entry_mut(list, LEAD).unwrap();
                // the user's choice for this chat
                lead["model"] = json!("claude-test-5");
                // the shipped provider filled in, its key store under it (reached by position);
                // the request knobs are the provider's (fantastic#632), `max_tokens` among them
                let prov = entry_mut(list, PROV).unwrap();
                prov["endpoint"] = json!(endpoint);
                prov["max_tokens"] = json!(1000);
                prov["credentials"] = json!({"store": "plugcreds", "ref": "plug"});
                prov["context_window"] = json!(200000);
                prov["agents"].as_array_mut().unwrap().push(json!({
                    "id": "plugcreds", "handler_module": "credential_store.tools", "backend": "file",
                    "file": dir.join("creds.yaml").to_string_lossy(), "refs": {"plug": {"host": host}}}));
            }
        }
        serde_yaml::to_string(&doc).unwrap()
    }

    /// The home and the team, with the log of the `send`s its `caller.tools` agents
    /// received. With `Some(endpoint)` the lead stays the real backend the app makes, pointed
    /// at `endpoint` (a scripted model on 127.0.0.1) with a key from a file credential store.
    async fn build(real_lead: Option<&str>) -> (tempfile::TempDir, Booted, SentLog) {
        let dir = tempfile::TempDir::new().unwrap();
        let seed = Seed::Text(test_blueprint(dir.path(), real_lead));
        let extras: &[fantastic_tui::Extra] = match real_lead {
            None => &[register_caller, bundles_on_the_caller],
            Some(_) => &[register_caller],
        };
        let kernel = boot_at(dir.path(), seed, extras, None).await;
        if real_lead.is_some() {
            let o = ask(
                &kernel,
                "plugcreds",
                json!({"type": "set", "ref": "plug", "fields": {"api_key": "sk-plug"}}),
            )
            .await;
            assert_eq!(o["stored"], json!(true), "{o}");
        }
        let log = log_of(dir.path());
        (dir, kernel, log)
    }

    async fn team() -> (tempfile::TempDir, Booted) {
        let (dir, kernel, _) = build(None).await;
        (dir, kernel)
    }

    fn meta(kernel: &Arc<Kernel>, id: &str) -> Value {
        kernel
            .resolve_target(id)
            .map(|a| Value::Object(a.record().meta))
            .unwrap_or_else(|| panic!("no agent {id}"))
    }

    async fn ask(kernel: &Arc<Kernel>, target: &str, p: Value) -> Value {
        fantastic_kernel::test_support::send_settled(kernel, vec![Item::new(target, p)])
            .await
            .remove(0)
            .result
    }

    /// A registry `create` (`ask` sends it) and its END: the registry answers `running` at
    /// once and publishes the end as `agent_done`, whose result this returns; a refusal at
    /// the start is the answer.
    async fn create_done(
        kernel: &Arc<Kernel>,
        ask: impl std::future::Future<Output = Value>,
    ) -> Value {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let w = AgentId::from(format!(
            "_t_ends_{}",
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let mut rx = kernel.ensure_inbox(&w);
        let watched =
            fantastic_kernel::send::as_operator(kernel.watch(&AgentId::from(BUNDLES), w)).await;
        assert!(watched.is_none(), "{watched:?}");
        let ack = ask.await;
        if ack["status"] != "running" {
            return ack;
        }
        loop {
            let item = tokio::time::timeout(std::time::Duration::from_secs(10), rx.recv())
                .await
                .unwrap_or_else(|_| panic!("no agent_done for {ack}"))
                .expect("inbox open");
            if item.payload["type"] == team_agentic_resources::AGENT_DONE
                && (item.payload["result"]["id"] == ack["id"]
                    || ack["id"].is_null()
                    // a refused make names no agent
                    || item.payload["status"] == "error")
            {
                return item.payload["result"].clone();
            }
        }
    }

    /// The scripted model's answer: a text with no call, which ends the chain.
    fn answer(text: &str) -> String {
        [
            json!({"type": "message_start", "message": {"usage": {"input_tokens": 10}}}),
            json!({"type": "content_block_delta", "index": 0,
                   "delta": {"type": "text_delta", "text": text}}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 1}}),
            json!({"type": "message_stop"}),
        ]
        .iter()
        .map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap()))
        .collect()
    }

    /// The model calls (`POST /v1/messages`) the scripted server got; the provider's
    /// model lookup (`GET /v1/models/{id}`) is no model call.
    async fn chats(srv: &wiremock::MockServer) -> Vec<wiremock::Request> {
        let all = srv.received_requests().await.unwrap_or_default();
        all.into_iter()
            .filter(|q| q.method == wiremock::http::Method::POST && q.url.path() == "/v1/messages")
            .collect()
    }

    /// Wait (event-driven poll with a hang guard) until the scripted model got `n` requests.
    async fn requests(srv: &wiremock::MockServer, n: usize) -> Vec<wiremock::Request> {
        for _ in 0..200 {
            let seen = chats(srv).await;
            if seen.len() >= n {
                return seen;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        chats(srv).await
    }

    /// The app's lead takes its first pass: what the model is sent is the card's text.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_leads_first_pass_carries_its_bundles_directive() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let srv = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .respond_with(
                ResponseTemplate::new(200).set_body_raw(answer("ready"), "text/event-stream"),
            )
            .mount(&srv)
            .await;
        let _turn = REAL_LEAD.lock().await;
        let (_dir, kernel, _) = build(Some(&format!("{}/v1/messages", srv.uri()))).await;
        let r = ask(
            &kernel,
            LEAD,
            json!({"type": "send", "client_id": "cli", "text": "go"}),
        )
        .await;
        assert!(r.get("error").is_none(), "{r}");
        let seen = requests(&srv, 1).await;
        assert_eq!(seen.len(), 1, "the model got no request: {r}");
        let directive = crate::bundles::parse_card(crate::bundles::LEAD, "lead")
            .unwrap()
            .directive;
        let sent: Value = serde_json::from_slice(&seen[0].body).unwrap();
        assert!(
            sent["system"]
                .to_string()
                .contains(directive.lines().nth(2).unwrap()),
            "the system block holds the lead bundle's directive: {}",
            sent["system"]
        );
        kernel.stop().await;
    }

    /// The lead retries a dropped link, and so does every chat it starts (#517). A child on the
    /// lead's model keeps its context window; one on another model runs on that model's own (#516).
    #[tokio::test(flavor = "multi_thread")]
    async fn the_leads_children_retry_and_keep_its_window_on_its_model_only() {
        let _turn = REAL_LEAD.lock().await;
        // no pass runs: nothing answers at the endpoint
        let (_dir, kernel, _) = build(Some("http://127.0.0.1:9/v1/messages")).await;
        let lead = meta(&kernel, LEAD);
        let start = |model: &str| {
            let p = json!({"type": "create", "bundle": "worker", "model": model});
            create_done(
                &kernel,
                fantastic_kernel::test_support::as_agent(LEAD, ask(&kernel, BUNDLES, p)),
            )
        };
        let same = start("claude-test-5").await;
        let other = start("claude-other-5").await;
        let of = |made: &Value| {
            let id = made["id"].as_str().unwrap_or_else(|| panic!("{made}"));
            meta(&kernel, id)
        };
        let (same, other) = (of(&same), of(&other));
        for (who, m) in [("lead", &lead), ("same", &same), ("other", &other)] {
            assert_eq!(m["transport_retries"], json!(3), "{who}");
        }
        assert_eq!(same["context_window"], lead["context_window"]);
        assert_eq!(other["context_window"], Value::Null, "{other}");
        // a lead that names no model runs its provider's: a child naming that one keeps the window
        for p in [
            json!({"type": "update_agent", "id": PROV, "model": "claude-test-5"}),
            json!({"type": "update_agent", "id": LEAD, "model": null}),
        ] {
            let up = ask(&kernel, ROOT_ID, p).await;
            assert!(up.get("error").is_none(), "{up}");
        }
        let named = of(&start("claude-test-5").await);
        assert_eq!(named["context_window"], lead["context_window"], "{named}");
        kernel.stop().await;
    }

    /// A COPY OF AN AGENT WITH ITS CONVERSATION (`create` with `from`) on the shipped team (#521):
    /// the registry holds no `copy` on the store, so where there are rows to copy it is refused,
    /// and no agent is left behind.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_copy_with_rows_is_refused_and_leaves_no_agent() {
        let _turn = REAL_LEAD.lock().await;
        // no pass runs: nothing answers at the endpoint
        let (_dir, kernel, _) = build(Some("http://127.0.0.1:9/v1/messages")).await;
        let as_lead = |p: Value| {
            create_done(
                &kernel,
                fantastic_kernel::test_support::as_agent(LEAD, ask(&kernel, BUNDLES, p)),
            )
        };
        let made = as_lead(json!({"type": "create", "bundle": "worker"})).await;
        let src = made["id"].as_str().unwrap_or_else(|| panic!("{made}"));
        let rows = json!({"type": "append", "rows": [
            {"role": "user", "content": "one"}, {"role": "assistant", "content": "two"}]});
        let kept = fantastic_kernel::test_support::as_agent(src, ask(&kernel, MEMORY, rows)).await;
        assert!(kept.get("error").is_none(), "{kept}");
        let at = kept["ids"][1].as_i64().unwrap_or_else(|| panic!("{kept}"));
        let before = kernel.agent_ids().len();
        let r = as_lead(json!({"type": "create", "from": {"agent": src, "at": at}})).await;
        assert!(r.get("error").is_some(), "{r}");
        assert_eq!(kernel.agent_ids().len(), before, "an agent is left: {r}");
        kernel.stop().await;
    }

    /// THE TEAM NOTICE on the shipped team (team #539): a lead that makes a worker through the
    /// registry and deletes it is told nothing; the worker gets its own notice; a worker made or
    /// deleted under the lead by somebody else is named to the lead.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_lead_is_told_what_others_changed_in_its_team_and_not_what_it_did() {
        let _turn = REAL_LEAD.lock().await;
        // no pass runs: nothing answers at the endpoint
        let (_dir, kernel, _) = build(Some("http://127.0.0.1:9/v1/messages")).await;
        let mut heard = crate::team_notice::tests::Heard::listen(&kernel);
        let made = create_done(
            &kernel,
            fantastic_kernel::test_support::as_agent(
                LEAD,
                ask(
                    &kernel,
                    BUNDLES,
                    json!({"type": "create", "bundle": "worker"}),
                ),
            ),
        )
        .await;
        let own = made["id"]
            .as_str()
            .unwrap_or_else(|| panic!("{made}"))
            .to_string();
        heard.until(|h| h.told(&own)).await;
        let text = heard.texts(&own).concat();
        assert!(text.contains("Report to your parent"), "{text}");
        let rm = json!({"type": "delete_agent", "id": own});
        let gone = fantastic_kernel::test_support::as_agent(LEAD, ask(&kernel, ROOT_ID, rm)).await;
        assert!(gone.get("error").is_none(), "{gone}");
        // somebody else's change comes after both: a notice of the lead's own two would be there
        // by the time this one is
        let mk = json!({"type": "create_agent", "id": "theirs", "parent_id": LEAD, "handler_module": "worker", "provider_id": PROV});
        let made = ask(&kernel, ROOT_ID, mk).await;
        assert!(made.get("error").is_none(), "{made}");
        heard
            .until(|h| h.texts(LEAD).iter().any(|t| t.contains("theirs")))
            .await;
        let told = heard.texts(LEAD);
        assert!(told.iter().all(|t| !t.contains(&own)), "{own}: {told:?}");
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains("Added: `theirs` (worker)."), "{told:?}");
        assert!(!told[0].contains("Report to your parent"), "{told:?}");
        let rm = json!({"type": "delete_agent", "id": "theirs"});
        let gone = ask(&kernel, ROOT_ID, rm).await;
        assert!(gone.get("error").is_none(), "{gone}");
        heard.until(|h| h.texts(LEAD).len() > 1).await;
        let told = heard.texts(LEAD);
        assert_eq!(told.len(), 2, "{told:?}");
        assert!(told[1].contains("Removed: `theirs` (worker)."), "{told:?}");
        kernel.stop().await;
    }

    /// A created child tells its parent with a plain `send` (team#247): its `can` holds
    /// `$parent: {call: [send]}`, the gate admits it, and the message starts the AI parent's
    /// pass (the app's real lead, its model scripted on 127.0.0.1). The create is the lead's
    /// own call; the child is a sub-lead on the stand-in.
    /// A sub-lead the registry made, on the lead's lines, reads the kernel's verbs (its
    /// `reflect` line) and deletes the worker it made through the kernel, by position.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_sub_lead_deletes_its_worker_through_the_kernel_by_position() {
        let (_dir, kernel) = team().await;
        kernel
            .bundles
            .register_meta_yaml(
                "lead_stand_in",
                &crate::bundles::LEAD.replace("base: ai_chat.tools", "base: caller.tools"),
            )
            .unwrap();
        let mut rules = meta(&kernel, BUNDLES)["rules"].clone();
        rules["create"]["caller.tools"]
            .as_array_mut()
            .unwrap()
            .push(json!("lead_stand_in"));
        rules["create"]["lead_stand_in"] = rules["create"]["lead"].clone();
        rules["lines"]["lead_stand_in"] = rules["lines"]["lead"].clone();
        let up = ask(
            &kernel,
            ROOT_ID,
            json!({"type": "update_agent", "id": BUNDLES, "rules": rules}),
        )
        .await;
        assert!(up.get("error").is_none(), "{up}");
        let sub = create_as(&kernel, LEAD, "lead_stand_in").await;
        let w = create_as(&kernel, &sub, "worker").await;
        let seen = as_caller(&kernel, &sub, ROOT_ID, json!({"type": "reflect"})).await;
        assert!(
            seen.get("error").is_none(),
            "the lead's lines reflect the kernel: {seen}"
        );
        let gone = as_caller(
            &kernel,
            &sub,
            ROOT_ID,
            json!({"type": "delete_agent", "id": w}),
        )
        .await;
        assert!(gone.get("error").is_none(), "{gone}");
        assert!(!kernel.exists(&w));
        kernel.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_created_childs_send_starts_its_ai_parents_pass() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let srv = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .respond_with(
                ResponseTemplate::new(200).set_body_raw(answer("noted "), "text/event-stream"),
            )
            .mount(&srv)
            .await;
        let _turn = REAL_LEAD.lock().await;
        let (_dir, kernel, _) = build(Some(&format!("{}/v1/messages", srv.uri()))).await;
        // a sub-lead that makes its calls as itself: the lead bundle on the stand-in
        kernel
            .bundles
            .register_meta_yaml(
                "lead_stand_in",
                &crate::bundles::LEAD.replace("base: ai_chat.tools", "base: caller.tools"),
            )
            .unwrap();
        let made = create_done(&kernel, async {
            fantastic_kernel::test_support::as_agent(
                LEAD,
                fantastic_kernel::test_support::settled(
                    &kernel,
                    vec![Item::new(
                        BUNDLES,
                        json!({"type": "create", "bundle": "lead_stand_in"}),
                    )],
                ),
            )
            .await
            .remove(0)
            .result
        })
        .await;
        let sub = made["id"]
            .as_str()
            .unwrap_or_else(|| panic!("create: {made}"))
            .to_string();
        assert_eq!(
            kernel.resolve_target(&sub).unwrap().parent_id,
            Some(AgentId::from(LEAD)),
            "the sub-lead is the lead's child"
        );
        assert_eq!(
            meta(&kernel, &sub)["can"]["$parent"],
            json!({"call": ["send"]}),
            "{sub} may send its parent"
        );
        let text = format!("{sub}: my branch is done, the test passes");
        let out = as_caller(
            &kernel,
            &sub,
            LEAD,
            json!({"type": "send", "client_id": sub, "text": text}),
        )
        .await;
        assert!(out.get("error").is_none(), "the send is admitted: {out}");
        // the message starts a lead pass that carries it (the child's create told the lead
        // too, a pass of its own)
        let mut carried = false;
        for _ in 0..200 {
            let seen = srv.received_requests().await.unwrap_or_default();
            carried = seen
                .iter()
                .any(|r| String::from_utf8_lossy(&r.body).contains(&text));
            if carried {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert!(carried, "a lead pass carries the child's message: {out}");
        kernel.stop().await;
    }

    /// Bundles mode: the lead holds the registry's verbs and no create line (the registry holds
    /// the team's one, and the root says position creates nothing), the registry reads the
    /// cards, and the tasks agent's lines reach the stock store and the connector.
    #[tokio::test(flavor = "multi_thread")]
    async fn bundles_mode_the_lead_holds_the_registry_and_no_create_line() {
        let (_dir, kernel) = team().await;
        for id in [LEAD, GITHUB, BUNDLES, TASKS, WORKER_EXEC, WORKER_FILES] {
            assert!(kernel.exists(id), "{id}");
        }
        let tasks = meta(&kernel, TASKS);
        assert_eq!(tasks["task_store_id"], MEMORY);
        assert_eq!(tasks["task_tracker_id"], GITHUB);
        assert_eq!(tasks["can"][GITHUB], json!({"call": ["reflect", "issues"]}));
        let refl = as_caller(&kernel, LEAD, TASKS, json!({"type": "reflect"})).await;
        assert_eq!(refl["enabled"], true, "{refl}");
        assert_eq!(refl["tracker"], GITHUB, "{refl}");
        let lead = meta(&kernel, LEAD);
        assert_eq!(lead["memory_store_id"], "memory");
        assert!(
            lead.get("credentials").is_none() && lead.get("model").is_none(),
            "the lead is a chat: {lead:?}"
        );
        // the compiled blueprint's lead names no provider, so its setup backend speaks first; the
        // shipped one, which names no endpoint, key or model, is for a team set up by its records
        let mut shipped: Value =
            serde_yaml::from_str(&crate::hydrate::blueprint_text(Path::new("/team")).unwrap())
                .unwrap();
        let shipped_lead = entry_mut(&mut shipped["agents"], LEAD).unwrap().clone();
        assert!(shipped_lead.get("provider_id").is_none(), "{shipped_lead}");
        assert_eq!(shipped_lead["setup_aibackend_id"], "setup");
        assert_eq!(
            shipped_lead["can"][PROV],
            json!({"call": ["complete", "watch", "models"]})
        );
        let shipped_prov = entry_mut(&mut shipped["agents"], PROV).unwrap().clone();
        for f in ["endpoint", "credentials", "model", "models"] {
            assert!(
                shipped_prov.get(f).is_none(),
                "{f} is the person's: {shipped_prov}"
            );
        }
        // the root: no agent creates by position
        assert_eq!(shipped["root"]["position_creates"], json!(false));
        assert_eq!(lead["can"]["bundles"], json!({"call": LEAD_BUNDLES_VERBS}));
        assert_eq!(lead["can"]["files"], json!({"update": LEAD_FILES_FIELDS}));
        assert_eq!(
            lead["can"]["background"],
            json!({"update": LEAD_BACKGROUND_FIELDS})
        );
        let creates = |m: &Value| {
            m["can"]
                .as_object()
                .is_some_and(|c| c.values().any(|l| l.get("create").is_some()))
        };
        // the lead's one create line names the github connector only: no AI agent
        assert_eq!(
            lead["can"][ROOT_ID]["create"]["what"],
            json!({"team_github.tools": {"*": "*"}}),
            "{lead:?}"
        );
        assert!(
            creates(&meta(&kernel, BUNDLES)),
            "the registry holds the team's create line"
        );
        // a plain `create_agent` by the lead is refused, even under itself
        let own = as_caller(
            &kernel,
            LEAD,
            "kernel",
            json!({"type": "create_agent", "parent_id": LEAD,
            "handler_module": "worker", "id": "w_by_hand"}),
        )
        .await;
        assert!(own.get("error").is_some(), "{own}");
        assert!(!kernel.exists("w_by_hand"));
        // the lead lists the bundles it may start from the registry's `reflect`: the cards its
        // rules name, each with its purpose
        let all = as_caller(&kernel, LEAD, BUNDLES, json!({"type": "reflect"})).await;
        let names: Vec<&str> = all["bundles"]
            .as_array()
            .unwrap_or_else(|| panic!("{all}"))
            .iter()
            .filter_map(|b| b["name"].as_str())
            .collect();
        for (name, _) in bundles::ALL {
            assert!(names.contains(&name), "{name}: {all}");
        }
        assert!(
            all["bundles"][0]["purpose"]
                .as_str()
                .is_some_and(|d| !d.is_empty()),
            "{all}"
        );
        kernel.stop().await;
    }

    /// Who runs on the team's cards: the root's `reflect` naming them, sorted.
    async fn running(kernel: &Arc<Kernel>) -> Vec<String> {
        let names: Vec<&str> = bundles::ALL.iter().map(|(n, _)| *n).collect();
        let root = kernel.root().expect("a root").id.as_str().to_string();
        let r = ask(
            kernel,
            &root,
            json!({"type": "reflect", "tree": "ids", "handler_modules": names}),
        )
        .await;
        let mut ids: Vec<String> = r["tree"]
            .as_array()
            .unwrap_or_else(|| panic!("{r}"))
            .iter()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect();
        ids.sort();
        ids
    }

    async fn create_as(kernel: &Arc<Kernel>, caller: &str, bundle: &str) -> String {
        let r = create_done(
            kernel,
            as_caller(
                kernel,
                caller,
                BUNDLES,
                json!({"type": "create", "bundle": bundle}),
            ),
        )
        .await;
        assert!(r.get("error").is_none(), "{caller} creates {bundle}: {r}");
        r["id"]
            .as_str()
            .unwrap_or_else(|| panic!("{caller} creates {bundle}: {r}"))
            .to_string()
    }

    /// The lead creates through the registry as its card says: a worker with the card's lines
    /// on the tools under their fixed ids, its line on the store and the provider, and a
    /// project_lead (whose card holds the connector).
    #[tokio::test(flavor = "multi_thread")]
    async fn the_lead_creates_a_worker_and_a_project_lead_through_the_registry() {
        let (_dir, kernel) = team().await;
        let create = |bundle: &'static str| json!({"type": "create", "bundle": bundle, "model": "claude-haiku-5-5"});
        let w = create_done(&kernel, as_caller(&kernel, LEAD, BUNDLES, create("worker"))).await;
        let worker = w["id"]
            .as_str()
            .unwrap_or_else(|| panic!("worker: {w}"))
            .to_string();
        assert_eq!(
            w["model"], "claude-haiku-5-5",
            "the model the create named: {w}"
        );
        let wm = meta(&kernel, &worker);
        assert_eq!(wm["model"], "claude-haiku-5-5");
        assert_eq!(wm["memory_store_id"], "memory");
        assert_eq!(
            wm["can"][WORKER_EXEC],
            json!({"call": ["run", "start", "status", "tail", "grep", "output", "write", "resize", "interrupt", "stop"]})
        );
        assert_eq!(wm["can"][WORKER_FILES], json!({"call": ["read", "write"]}));
        // the lead's line on the stock file bridge is not the team's: the registry holds none
        assert!(wm["can"].get(FILES).is_none(), "{wm:?}");
        assert_eq!(
            wm["can"][MEMORY],
            json!({"call": ["append", "read", "search"]})
        );
        assert_eq!(
            wm["can"][PROV],
            json!({"call": ["complete", "watch", "models"]})
        );
        assert_eq!(wm["can"]["$parent"], json!({"call": ["send"]}));
        let pl = create_as(&kernel, LEAD, "project_lead").await;
        let pm = meta(&kernel, &pl);
        // each has the robot of its own bundle, not its asker's; a person may open the setup in
        // each, which changes its provider and nothing of its work
        let may = |who: &str, verb: &str, target: &str| {
            kernel.may_call(&AgentId::from(who), verb, &AgentId::from(target))
        };
        for (m, id, robot) in [(&wm, &worker, "worker"), (&pm, &pl, "lead")] {
            assert_eq!(m["ui"], json!({"robot": robot}), "{id}");
            assert_eq!(m["repeat_check"], bundles::guard(), "{id}");
            assert_eq!(m["setup_aibackend_id"], "setup", "{id}");
            assert!(may(id, "complete", "setup"), "{id}");
            assert!(may("canvas_ws", "setup", id), "{id}");
            let set = |field: &'static str| {
                let call = json!({"type": "update_agent", "id": id, field: "x"});
                as_caller(&kernel, "setup", "kernel_state", call)
            };
            assert!(set("can").await.get("error").is_some(), "{id}");
            let model = set("model").await;
            assert!(model.get("error").is_none(), "{id}: {model}");
        }
        for tool in [GITHUB, TASKS, BUNDLES] {
            assert!(pm["can"].get(tool).is_some(), "{tool}: {pm:?}");
        }
        // who runs is the tree: the worker and the project_lead
        let mut want = vec![worker.clone(), pl.clone()];
        want.sort();
        assert_eq!(running(&kernel).await, want);
        kernel.stop().await;
    }

    /// The verbs that drive a terminal's shell.
    const TERMINAL_VERBS: [&str; 6] = ["start", "write", "output", "tail", "interrupt", "stop"];

    /// Team #540: the main lead, a sub-lead and a project lead each make a terminal through the
    /// registry with the very call its card shows. It starts in the work folder, inherits the whole
    /// environment, runs the login shell and no command line, and the rules give it no line. Its
    /// maker drives its shell and deletes it; a worker and another sub-lead reach none of its verbs.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_lead_makes_a_terminal_and_drives_its_shell() {
        let (dir, kernel) = team().await;
        let sub = create_as(&kernel, LEAD, "lead").await;
        let pl = create_as(&kernel, LEAD, "project_lead").await;
        let worker = create_as(&kernel, LEAD, "worker").await;
        let work = crate::worker_exec::work_dir(dir.path());
        // a team's first run makes it (`hydrate::seed_at`)
        std::fs::create_dir_all(&work).unwrap();
        let made = |who: String, p: Value| {
            let kernel = &kernel;
            async move { create_done(kernel, as_caller(kernel, &who, BUNDLES, p)).await }
        };
        let mut terminals = Vec::new();
        for who in [LEAD, &sub, &pl] {
            let card = if who == pl { "project_lead" } else { "lead" };
            let (_, text) = bundles::ALL.iter().find(|(n, _)| *n == card).unwrap();
            let directive = bundles::parse_card(text, card).unwrap().directive;
            let (to, ask_for) = bundles::sends(&directive)
                .into_iter()
                .find(|(_, p)| p["bundle"] == "exec_bridge.tools")
                .unwrap_or_else(|| panic!("{card} shows no create of a terminal"));
            assert_eq!(to, BUNDLES);
            let r = made(who.to_string(), ask_for).await;
            let id = r["id"].as_str().unwrap_or_else(|| panic!("{who}: {r}"));
            let m = meta(&kernel, id);
            assert_eq!(m["cwd"], "work", "{who}: {m}");
            assert_eq!(m["inherit_env"], json!(["*"]), "{who}: {m}");
            assert_eq!(m["shell"], "login", "{who}: {m}");
            assert!(m.get("allowed").is_none(), "no command line: {m}");
            let lines = m.get("can").and_then(Value::as_object);
            assert!(
                lines.is_none_or(serde_json::Map::is_empty),
                "it calls nothing: {m}"
            );
            let parent = kernel.resolve_target(id).unwrap().parent_id.clone();
            assert_eq!(parent.unwrap().as_str(), who);
            terminals.push((who.to_string(), id.to_string()));
        }

        let may = |who: &str, verb: &str, id: &str| {
            kernel.may_call(&AgentId::from(who), verb, &AgentId::from(id))
        };
        for (owner, id) in &terminals {
            for verb in TERMINAL_VERBS {
                assert!(may(owner, verb, id), "{owner} -> {id} {verb}");
                assert!(may(LEAD, verb, id), "the main lead's tree: {id} {verb}");
                for other in [&sub, &pl, &worker].into_iter().filter(|o| *o != owner) {
                    assert!(!may(other, verb, id), "{other} -> {id} {verb}");
                }
            }
        }
        // each maker drives its own shell; the test names a plain one, not the machine's
        for (owner, id) in &terminals {
            let plain = json!({"type": "update_agent", "id": id, "env": {"SHELL": "/bin/sh"}});
            let set = ask(&kernel, ROOT_ID, plain).await;
            assert!(set.get("error").is_none(), "{set}");
            let call = |p: Value| as_caller(&kernel, owner, id, p);
            let refused = call(json!({"type": "start", "command": "ls"})).await;
            assert!(refused.get("error").is_some(), "no command line: {refused}");
            let on = call(json!({"type": "start", "pty": {"cols": 200, "rows": 24}})).await;
            let job = on["job_id"].clone();
            assert!(job.is_number(), "{owner}: {on}");
            // cargo sets the variable for a test's process: the shell has it by inheritance
            let line = "echo \"IN=$PWD ENV=$CARGO_PKG_NAME\"\n";
            let typed = call(json!({"type": "write", "job_id": job, "data": line})).await;
            assert!(typed.get("error").is_none(), "{typed}");
            let folder = work.canonicalize().unwrap();
            let want = format!("IN={} ENV={}", folder.display(), env!("CARGO_PKG_NAME"));
            let mut screen = Value::Null;
            for _ in 0..200 {
                screen = call(json!({"type": "output", "job_id": job})).await;
                if screen["output"].as_str().is_some_and(|s| s.contains(&want)) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            let shown = screen["output"].as_str().unwrap_or_default();
            assert!(shown.contains(&want), "{want}: {screen}");
            let stopped = call(json!({"type": "stop", "job_id": job})).await;
            assert!(stopped.get("error").is_none(), "{stopped}");
            let gone = json!({"type": "delete_agent", "id": id});
            let gone = as_caller(&kernel, owner, ROOT_ID, gone).await;
            assert!(gone.get("error").is_none(), "{gone}");
            assert!(!kernel.exists(id), "{id}");
        }
        kernel.stop().await;
    }

    /// Team #540: only a lead and a project lead start a terminal. A worker is refused and told
    /// of the exec it has; every other bundle of the team, which has none, is told whom to ask.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_worker_is_refused_a_terminal_and_told_of_its_exec() {
        let (_dir, kernel) = team().await;
        for (name, _) in bundles::ALL {
            if ["lead", "project_lead"].contains(&name) {
                continue;
            }
            let who = create_as(&kernel, LEAD, name).await;
            // the rules give these no line on the registry; one here, so its refusal is read
            let mut can = meta(&kernel, &who)["can"].clone();
            can[BUNDLES] = json!({"call": ["create"]});
            let line = json!({"type": "update_agent", "id": who, "can": can});
            let set = ask(&kernel, ROOT_ID, line).await;
            assert!(set.get("error").is_none(), "{set}");
            let p = json!({"type": "create", "bundle": "exec_bridge.tools"});
            let r = as_caller(&kernel, &who, BUNDLES, p).await;
            assert_eq!(r["reason"], "not_allowed", "{name}: {r}");
            let way = match name {
                "worker" => format!("a line on `{WORKER_EXEC}`"),
                _ => "ask your parent".to_string(),
            };
            let hint = r["hint"].as_str().unwrap_or_default();
            assert!(hint.contains(&way), "{name}: {r}");
        }
        kernel.stop().await;
    }

    /// Team #508: every id a card names is one its agent's `can` holds: a worker the lead
    /// starts reaches `worker_exec` and `worker_files`, a sub-lead every tool its card names
    /// (the cards name them, `bundles::tests::every_card_carries_the_how_the_system_works_brief`).
    #[tokio::test(flavor = "multi_thread")]
    async fn a_created_agent_holds_every_id_its_card_names() {
        let (_dir, kernel) = team().await;
        let root = kernel.root().expect("a root").id.as_str().to_string();
        for (bundle, ids) in [
            ("worker", vec![WORKER_EXEC, WORKER_FILES]),
            (
                "lead",
                vec![
                    BUNDLES,
                    TASKS,
                    GITHUB,
                    WORKER_EXEC,
                    WORKER_FILES,
                    root.as_str(),
                ],
            ),
        ] {
            let a = create_as(&kernel, LEAD, bundle).await;
            let can = meta(&kernel, &a)["can"].clone();
            for id in ids {
                assert!(
                    can.get(id).is_some(),
                    "{a} ({bundle}): no line on {id}: {can}"
                );
            }
        }
        kernel.stop().await;
    }

    /// The team's own cards: the main lead creates a sub-lead (the `lead` card) and that
    /// sub-lead creates a worker; the main lead creates a project_lead and that project_lead
    /// creates a worker. A card holds only what its asker holds (the kernel checks).
    #[tokio::test(flavor = "multi_thread")]
    async fn leads_and_project_leads_create_workers_with_the_team_cards() {
        let (_dir, kernel) = team().await;
        let sub = create_as(&kernel, LEAD, "lead").await;
        let w1 = create_as(&kernel, &sub, "worker").await;
        let pl = create_as(&kernel, LEAD, "project_lead").await;
        let w2 = create_as(&kernel, &pl, "worker").await;
        for w in [&w1, &w2] {
            assert_eq!(
                meta(&kernel, w)["can"][WORKER_EXEC],
                json!({"call": ["run", "start", "status", "tail", "grep", "output", "write", "resize", "interrupt", "stop"]})
            );
            assert_eq!(
                meta(&kernel, w)["can"][WORKER_FILES],
                json!({"call": ["read", "write"]})
            );
        }
        assert_eq!(
            kernel.resolve_target(&w1).unwrap().parent_id,
            Some(AgentId::from(sub.as_str()))
        );
        let mut want = vec![sub.clone(), w1.clone(), pl.clone(), w2.clone()];
        want.sort();
        assert_eq!(running(&kernel).await, want);
        // each makes a spec_reviewer (#441), which reads files and holds no line on the lead's tree
        for asker in [&sub, &pl] {
            let r = create_as(&kernel, asker, "spec_reviewer").await;
            let can = &meta(&kernel, &r)["can"];
            assert_eq!(can[WORKER_FILES], json!({"call": ["read"]}));
            assert!(can.get(LEAD).is_none(), "{can}");
        }
        kernel.stop().await;
    }

    /// An agent whose bundle's lines hold no exec gets one from the lead that started it: its call
    /// is refused before and reaches the exec after, on the lead's word alone (`update_agent` with
    /// the whole `can`), whether that lead is the main one or one it started. A lead hands out
    /// only what its own lines hold.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_lead_gives_an_agent_it_started_a_line_of_its_own() {
        let (_dir, kernel) = team().await;
        let sub = create_as(&kernel, LEAD, "lead").await;
        for lead in [LEAD, sub.as_str()] {
            let a = create_as(&kernel, lead, "issue_writer").await;
            let status = json!({"type": "status"});
            let before = as_caller(&kernel, &a, WORKER_EXEC, status.clone()).await;
            assert!(
                ["not_allowed", "unknown_agent"].contains(&before["reason"].as_str().unwrap_or("")),
                "{lead}: {before}"
            );
            let mut can = meta(&kernel, &a)["can"].clone();
            can[WORKER_EXEC] = json!({"call": ["run", "status"]});
            let give = |can: &Value| json!({"type": "update_agent", "id": a, "can": can});
            let given = as_caller(&kernel, lead, ROOT_ID, give(&can)).await;
            assert_eq!(given["updated"], json!(true), "{lead}: {given}");
            assert_eq!(
                meta(&kernel, &a)["can"],
                can,
                "every line it had, and the new one"
            );
            let after = as_caller(&kernel, &a, WORKER_EXEC, status).await;
            assert!(after["jobs"].is_array(), "{lead}: {after}");
            can[GITHUB] = json!({"call": ["merge"]});
            let wider = as_caller(&kernel, &sub, ROOT_ID, give(&can)).await;
            assert!(
                wider["error"].is_string(),
                "the sub-lead holds no merge: {wider}"
            );
        }
        kernel.stop().await;
    }

    /// The main lead sets what the page's file list shows (`files`: its `root`, its `allow`); a
    /// folder outside the work folder is refused at the write. No agent it starts gets a line there.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_main_lead_sets_what_the_file_list_shows() {
        let (dir, kernel) = team().await;
        std::fs::create_dir_all(dir.path().join("docs")).unwrap();
        std::fs::write(dir.path().join("docs/plan.md"), "x").unwrap();
        let set = |fields: Value| {
            let mut p = json!({"type": "update_agent", "id": FILES});
            for (k, v) in fields.as_object().unwrap() {
                p[k] = v.clone();
            }
            p
        };
        let moved = as_caller(&kernel, LEAD, ROOT_ID, set(json!({"root": "docs"}))).await;
        assert_eq!(moved["updated"], json!(true), "{moved}");
        let listed = as_caller(&kernel, LEAD, FILES, json!({"type": "list"})).await;
        assert!(listed.to_string().contains("plan.md"), "{listed}");
        let out = as_caller(&kernel, LEAD, ROOT_ID, set(json!({"root": "/"}))).await;
        assert_eq!(out["reason"], "invalid_meta", "{out}");
        assert_eq!(meta(&kernel, FILES)["root"], "docs");
        let sub = create_as(&kernel, LEAD, "lead").await;
        assert!(meta(&kernel, &sub)["can"].get(FILES).is_none());
        let no = as_caller(&kernel, &sub, ROOT_ID, set(json!({"root": "."}))).await;
        assert!(
            no["error"].is_string(),
            "a sub-lead holds no line on it: {no}"
        );
        kernel.stop().await;
    }

    /// #587: the main lead changes the page's background as its card says, and back to the stock one, the first
    /// of the agent's own list; a name the list lacks is refused, and no agent it starts may do it.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_main_lead_changes_the_background_and_puts_the_stock_one_back() {
        let (_dir, kernel) = team().await;
        let card = bundles::parse_card(bundles::LEAD, "lead").unwrap();
        let (to, call) = bundles::sends(&card.directive)
            .into_iter()
            .find(|(_, p)| p["id"] == "background")
            .expect("the card's call");
        assert_eq!(to, ROOT_ID);
        let pick = |name: &str| {
            let mut p = call.clone();
            p["background"] = json!(name);
            p
        };
        let told = as_caller(&kernel, LEAD, "background", json!({"type": "reflect"})).await;
        let names: Vec<&str> = (told["list"].as_array().expect("a list").iter())
            .filter_map(|b| b["name"].as_str())
            .collect();
        let (stock, other) = (names[0], names[1]);
        assert!(meta(&kernel, "background").get("background").is_none());
        for name in [other, stock] {
            let set = as_caller(&kernel, LEAD, ROOT_ID, pick(name)).await;
            assert_eq!(set["updated"], json!(true), "{set}");
            assert_eq!(meta(&kernel, "background")["background"], name);
        }
        let none = as_caller(&kernel, LEAD, ROOT_ID, pick("no such one")).await;
        assert!(none["error"].is_string(), "{none}");
        let sub = create_as(&kernel, LEAD, "lead").await;
        let no = as_caller(&kernel, &sub, ROOT_ID, pick(other)).await;
        assert!(no["error"].is_string(), "{no}");
        assert_eq!(meta(&kernel, "background")["background"], stock);
        kernel.stop().await;
    }

    /// #586: the cards' way to the scheduler a lead has: its own tree names it, so the next task makes none.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_lead_finds_the_scheduler_it_has_as_its_card_says() {
        let _turn = REAL_LEAD.lock().await;
        // no pass runs: nothing answers at the endpoint
        let (_dir, kernel, _) = build(Some("http://127.0.0.1:9/v1/messages")).await;
        let look =
            json!({"type": "reflect", "tree": "ids", "handler_modules": ["scheduler.tools"]});
        let none = as_caller(&kernel, LEAD, LEAD, look.clone()).await;
        assert_eq!(none["tree"], json!([]), "{none}");
        let sched = create_as(&kernel, LEAD, "scheduler.tools").await;
        let has = as_caller(&kernel, LEAD, LEAD, look).await;
        assert_eq!(has["tree"], json!([sched]), "{has}");
        let it = as_caller(&kernel, LEAD, &sched, json!({"type": "reflect"})).await;
        assert_eq!(it["parent_id"], LEAD, "{it}");
        // it holds the check-in and a job beside it
        for text in ["[check-in agents] look", "[check-in build] look"] {
            let call = json!({"type": "schedule", "target": LEAD, "interval_seconds": 3600,
                "payload": {"type": "send", "text": text, "client_id": LEAD}});
            let r = as_caller(&kernel, LEAD, &sched, call).await;
            assert!(r["schedule_id"].is_string(), "{r}");
        }
        let held = as_caller(&kernel, LEAD, &sched, json!({"type": "list"})).await;
        assert_eq!(
            held["schedules"].as_array().map(Vec::len),
            Some(2),
            "{held}"
        );
        kernel.stop().await;
    }

    /// #482: the check-in the lead's card schedules, on the scheduler the registry makes it,
    /// reaches the lead while `tasks` lists a running task, and not while none runs.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_cards_check_in_comes_only_while_a_task_runs() {
        let (_dir, kernel, log) = build(None).await;
        let sched = create_as(&kernel, LEAD, "scheduler.tools").await;
        let card = bundles::parse_card(bundles::LEAD, "lead").unwrap();
        let (_, mut call) = bundles::sends(&card.directive)
            .into_iter()
            .find(|(target, _)| target == "SCHEDULER")
            .expect("the card's check-in call");
        call["target"] = json!(LEAD);
        call["payload"]["client_id"] = json!(LEAD);
        call["interval_seconds"] = json!(1);
        let w = AgentId::from("_t_check_ins");
        let mut rx = kernel.ensure_inbox(&w);
        let watched =
            fantastic_kernel::send::as_operator(kernel.watch(&AgentId::from(sched.as_str()), w))
                .await;
        assert!(watched.is_none(), "{watched:?}");
        let r = as_caller(&kernel, LEAD, &sched, call).await;
        assert!(r.get("error").is_none(), "{r}");
        let fired = |item: &Value| item["type"] == "schedule_fired";
        // two ticks with no running task: none fires
        let end = tokio::time::Instant::now() + std::time::Duration::from_millis(2500);
        while let Ok(item) = tokio::time::timeout_at(end, rx.recv()).await {
            let item = item.expect("inbox open");
            assert!(!fired(&item.payload), "no task runs: {}", item.payload);
        }
        let added = ask(
            &kernel,
            TASKS,
            json!({"type": "add", "id": "t1", "source": "chat", "holder": LEAD, "status": "running"}),
        )
        .await;
        assert!(added.get("error").is_none(), "{added}");
        let guard = std::time::Duration::from_secs(10);
        tokio::time::timeout(guard, async {
            while !fired(&rx.recv().await.expect("inbox open").payload) {}
        })
        .await
        .expect("a running task lets the check-in through");
        assert!(
            log.lock()
                .unwrap()
                .iter()
                .any(|m| m.1.to_string().contains("[check-in agents]")),
            "the lead got it"
        );
        kernel.stop().await;
    }

    /// Team #447: a scheduled job set up from the command line as the README says: its scheduler
    /// under the lead with its two lines, its task, its schedule behind a command. The lead gets
    /// the job's message only when the command prints; while the lead holds the job paused (by
    /// position, the first call of a run) nothing comes, and its resume lets the next one through.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_scheduled_job_reaches_the_lead_only_when_its_command_prints_and_not_while_paused() {
        const JOB: &str = "scheduler_coverage";
        let (dir, kernel, log) = build(None).await;
        // the worker tools' folder, which a first run makes (`seed_at`)
        let work = crate::worker_exec::work_dir(dir.path());
        std::fs::create_dir_all(&work).unwrap();
        let cli = |target: &'static str, p: Value| as_caller(&kernel, "mcp", target, p);
        let made = cli(
            ROOT_ID,
            json!({"type": "create_agent", "id": JOB, "parent_id": LEAD,
                "handler_module": "scheduler.tools",
                "can": {(LEAD): {"call": ["send"]}, (WORKER_EXEC): {"call": ["run"]}}}),
        )
        .await;
        assert_eq!(made["id"], JOB, "{made}");
        let added = cli(
            TASKS,
            json!({"type": "add", "id": JOB, "source": "schedule:scheduler_coverage",
                "holder": LEAD, "status": "done"}),
        )
        .await;
        assert!(added.get("error").is_none(), "{added}");
        // the check: a command that prints one line only when the file `flag` is in the work folder
        let check = json!({"target": WORKER_EXEC, "payload": {"type": "run", "command": "/bin/sh",
            "args": ["-c", "test -f flag && echo below; true"]}});
        let r = cli(
            JOB,
            json!({"type": "schedule", "target": LEAD, "interval_seconds": 1, "only_if": check,
                "payload": {"type": "send", "text": "[job coverage] go", "client_id": JOB}}),
        )
        .await;
        assert!(r["schedule_id"].is_string(), "{r}");
        let got = || {
            let sent = log.lock().unwrap();
            sent.iter()
                .filter(|m| m.1.to_string().contains("[job coverage]"))
                .count()
        };
        let until = |what: &'static str, mut done: Box<dyn FnMut(u64) -> bool + Send>| {
            let kernel = &kernel;
            async move {
                for _ in 0..100 {
                    let listed = ask(kernel, JOB, json!({"type": "list"})).await;
                    if done(listed["schedules"][0]["run_count"].as_u64().unwrap_or(0)) {
                        return;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
                panic!("{what}");
            }
        };
        // the command prints nothing: the job ticks and the lead gets no message
        until("two ticks", Box::new(|ticks| ticks >= 2)).await;
        assert_eq!(got(), 0, "nothing printed, nothing sent");
        assert_eq!(
            ask(&kernel, JOB, json!({"type": "history"})).await["count"],
            json!(0),
            "the check ran and said no: no fire, no failed check"
        );
        std::fs::write(work.join("flag"), "").unwrap();
        let seen = log.clone();
        let count = move || {
            let sent = seen.lock().unwrap();
            sent.iter()
                .filter(|m| m.1.to_string().contains("[job coverage]"))
                .count()
        };
        let first = count.clone();
        until(
            "the command printed: a message",
            Box::new(move |_| first() >= 1),
        )
        .await;
        // the run's lock: the lead pauses the job's scheduler, and resumes it at the end
        let paused = as_caller(&kernel, LEAD, JOB, json!({"type": "pause"})).await;
        assert_eq!(paused["paused"], json!(true), "{paused}");
        // a fire already on its way when the pause landed may still arrive; then none does
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        let held = got();
        tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
        assert_eq!(
            got(),
            held,
            "paused: the command still prints, nothing is sent"
        );
        let resumed = as_caller(&kernel, LEAD, JOB, json!({"type": "resume"})).await;
        assert_eq!(resumed["resumed"], json!(true), "{resumed}");
        until(
            "resumed: a message again",
            Box::new(move |_| count() > held),
        )
        .await;
        // the whole job goes by the command line too
        let gone = cli(ROOT_ID, json!({"type": "delete_agent", "id": JOB})).await;
        assert!(gone.get("error").is_none(), "{gone}");
        assert!(!kernel.exists(JOB));
        kernel.stop().await;
    }

    /// Every card in `bundles/` can be created by the main lead, so a card cannot grow past
    /// the lead's lines without this test saying so.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_main_lead_can_create_every_card() {
        let (_dir, kernel) = team().await;
        for (name, _) in bundles::ALL {
            let r = create_done(
                &kernel,
                as_caller(
                    &kernel,
                    LEAD,
                    BUNDLES,
                    json!({"type": "create", "bundle": name}),
                ),
            )
            .await;
            assert!(r["id"].is_string(), "{name}: {r}");
        }
        kernel.stop().await;
    }

    /// Git by the test itself, as a person's shell runs it.
    fn git(at: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .current_dir(at)
            .args(["-c", "user.name=t", "-c", "user.email=t@t.test"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// `line` as the lead runs it: the `command` of a `run` on `worker_exec`.
    async fn lead_runs(kernel: &Arc<Kernel>, line: &str) -> Value {
        let call = json!({"type": "run", "command": line});
        as_caller(kernel, LEAD, WORKER_EXEC, call).await
    }

    fn lead_card() -> String {
        bundles::parse_card(bundles::LEAD, "lead")
            .unwrap()
            .directive
    }

    /// The command of the card's `text` that starts with `head`, its names in capitals filled
    /// in by `names`, in their order.
    fn command(text: &str, head: &str, names: &[(&str, &str)]) -> String {
        let at = text
            .find(&format!("`{head}"))
            .unwrap_or_else(|| panic!("the card shows no `{head}`"));
        let shown = text[at + 1..].split('`').next().unwrap().to_string();
        names
            .iter()
            .fold(shown, |line, (name, value)| line.replace(name, value))
    }

    /// team#441: a spec_reviewer the lead creates holds read-only lines on the worktree it is
    /// given: it reads a file there and the file the lead wrote, as its card says, with the
    /// worktree's status and its whole diff (`worker_files`); it is refused every write (a file,
    /// a commit, a command).
    #[tokio::test(flavor = "multi_thread")]
    async fn a_spec_reviewer_reads_its_worktree_and_is_refused_a_write() {
        let (dir, kernel) = team().await;
        let work = crate::worker_exec::work_dir(dir.path());
        let repo = work.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-b", "main"]);
        std::fs::write(repo.join("README"), "one\n").unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-m", "init"]);
        let t1 = work.join("wt/t1");
        git(
            &repo,
            &["worktree", "add", "-b", "team/t1", t1.to_str().unwrap()],
        );
        // the finished work, committed on its branch, and a file left uncommitted
        std::fs::write(t1.join("README"), "uno\n").unwrap();
        git(&t1, &["commit", "-am", "work"]);
        std::fs::write(t1.join("LEFT"), "x\n").unwrap();
        let card = lead_card();
        let names = [("PATH", "wt/t1"), ("BASE", "main"), ("FILE", "wt/t1.diff")];
        let r = lead_runs(&kernel, &command(&card, "(git -C PATH status", &names)).await;
        assert_eq!(r["exit_code"], 0, "{r}");
        let rev = create_as(&kernel, LEAD, "spec_reviewer").await;
        let read = |path: &'static str| {
            let call = json!({"type": "read", "path": path});
            as_caller(&kernel, &rev, WORKER_FILES, call)
        };
        let patch = read("wt/t1.diff").await.to_string();
        for want in ["## team/t1", "?? LEFT", "README | 2 +-", "-one", "+uno"] {
            assert!(patch.contains(want), "{rev} reads `{want}`: {patch}");
        }
        let file = read("wt/t1/README").await;
        assert!(
            file.to_string().contains("uno"),
            "{rev} reads a file: {file}"
        );
        for (target, p) in [
            (
                WORKER_FILES,
                json!({"type": "write", "path": "wt/t1/README", "bytes": "x"}),
            ),
            (
                WORKER_EXEC,
                json!({"type": "run", "command": "git -C wt/t1 commit --allow-empty -m x"}),
            ),
            (
                WORKER_EXEC,
                json!({"type": "run", "command": "sh", "args": ["-c", "echo x > wt/t1/README"]}),
            ),
            (
                GITHUB,
                json!({"type": "push", "path": "work/wt/t1", "branch": "team/t1"}),
            ),
        ] {
            let r = as_caller(&kernel, &rev, target, p.clone()).await;
            assert!(
                r["error"].as_str().is_some_and(|e| e.contains(&rev)),
                "{rev} is refused {p}: {r}"
            );
        }
        assert_eq!(std::fs::read_to_string(t1.join("README")).unwrap(), "uno\n");
        kernel.stop().await;
    }

    /// team#414: one github connector per repo, made by the lead itself with its create line and
    /// the one call its card shows: a second repo is a second connector, and neither pushes or
    /// fetches for the other's clone.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_lead_makes_one_github_connector_per_repo() {
        let (dir, kernel) = team().await;
        let work = crate::worker_exec::work_dir(dir.path());
        let card = lead_card();
        let shown = card
            .lines()
            .find(|l| l.contains("\"create_agent\"") && l.contains("team_github.tools"))
            .expect("the card shows the create");
        for name in ["alpha", "beta"] {
            let clone = work.join(name);
            std::fs::create_dir_all(&clone).unwrap();
            git(&clone, &["init", "-b", "main"]);
            git(&clone, &["commit", "--allow-empty", "-m", "init"]);
            let url = format!("https://github.com/owner/{name}.git");
            git(&clone, &["remote", "add", "origin", &url]);
            let line = shown
                .replace("OWNER/NAME", &format!("owner/{name}"))
                .replace("NAME", name)
                .replace("YOU", LEAD);
            let mut call: Value = serde_json::from_str(line.trim()).unwrap();
            let mut call = call["arguments"].take();
            call.as_object_mut().unwrap().remove("routing");
            let made = as_caller(&kernel, LEAD, ROOT_ID, call).await;
            assert_eq!(made["id"], format!("github_{name}"), "{made}");
            // the key store sits in the lead's tree (team #491): the lead reaches it by
            // position, so it hands the connector it makes the line on its key
            assert_eq!(
                meta(&kernel, &format!("github_{name}"))["can"]["github_credentials"],
                json!({"call": ["get"]})
            );
        }
        for (name, other) in [("alpha", "beta"), ("beta", "alpha")] {
            let id = format!("github_{name}");
            let gh = as_caller(&kernel, LEAD, &id, json!({"type": "reflect"})).await;
            assert_eq!(gh["repos"], json!([format!("owner/{name}")]), "{gh}");
            let path = work.join(other).to_string_lossy().into_owned();
            for call in [
                json!({"type": "push", "path": path, "branch": "team/t1"}),
                json!({"type": "fetch", "path": path}),
            ] {
                let r = as_caller(&kernel, LEAD, &id, call).await;
                assert_eq!(r["repo"], format!("owner/{other}"), "{r}");
                assert_eq!(r["reason"], "bad_arg", "{r}");
            }
        }
        kernel.stop().await;
    }

    /// The lead opens a task's worktree with the calls its card names, in their order, after the
    /// remote moved on: the branch starts from the remote's newest commit, not from where the
    /// clone was made, and a commit made there carries the author, which the clone's own folder
    /// does not get.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_worktree_opened_as_the_lead_card_says_starts_from_the_remotes_newest_commit() {
        let (dir, kernel) = team().await;
        let work = crate::worker_exec::work_dir(dir.path());
        std::fs::create_dir_all(&work).unwrap();
        let origin = dir.path().join("origin");
        std::fs::create_dir_all(&origin).unwrap();
        git(&origin, &["init", "-b", "main"]);
        git(&origin, &["commit", "--allow-empty", "-m", "init"]);
        git(&work, &["clone", &origin.to_string_lossy(), "alpha"]);
        std::fs::write(origin.join("MERGED"), "later\n").unwrap();
        git(&origin, &["add", "-A"]);
        git(&origin, &["commit", "-m", "a merged pull request"]);
        git(&origin, &["update-server-info"]);
        // a forge that serves the repository as plain files
        let forge = wiremock::MockServer::start().await;
        let files = origin.join(".git");
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .respond_with(move |q: &wiremock::Request| {
                let path = q.url.path().trim_start_matches("/owner/alpha.git/");
                match std::fs::read(files.join(path)) {
                    Ok(b) => wiremock::ResponseTemplate::new(200)
                        .set_body_raw(b, "application/octet-stream"),
                    Err(_) => wiremock::ResponseTemplate::new(404),
                }
            })
            .mount(&forge)
            .await;
        let url = format!("{}/owner/alpha.git", forge.uri());
        git(&work.join("alpha"), &["remote", "set-url", "origin", &url]);
        for p in [
            json!({"type": "update_agent", "id": GITHUB, "api_url": forge.uri(),
                "repos": ["owner/alpha"]}),
            json!({"type": "update_agent", "id": "github_credentials", "backend": "file",
                "file": dir.path().join("keys.yaml").to_string_lossy(),
                "refs": {"github": {"host": forge.uri()}}}),
        ] {
            let r = ask(&kernel, ROOT_ID, p).await;
            assert!(r.get("error").is_none(), "{r}");
        }
        let set = json!({"type": "set", "ref": "github", "fields": {"token": "t1"}});
        let r = ask(&kernel, "github_credentials", set).await;
        assert_eq!(r["stored"], true, "{r}");

        let card = lead_card();
        let open = card
            .lines()
            .find(|l| l.contains("**Open.**"))
            .expect("the card says how a worktree is opened");
        let root = work.to_string_lossy();
        let names = [
            ("PATH", "WORK/wt/NAME/TASK"),
            ("BRANCH", "team/TASK"),
            ("WORK", &*root),
            ("NAME", "alpha"),
            ("TASK", "t1"),
            ("MAIN", "main"),
            ("AUTHOR", "Team Bot"),
            ("EMAIL", "bot@team.test"),
        ];
        let once = command(&card, "git -C NAME config extensions", &names);
        let r = lead_runs(&kernel, &once).await;
        assert_eq!(r["exit_code"], 0, "{once}: {r}");
        let path = command(open, "WORK/NAME", &names);
        let r = as_caller(
            &kernel,
            LEAD,
            GITHUB,
            json!({"type": "fetch", "path": path}),
        )
        .await;
        assert_eq!(r["fetched"], true, "{r}");
        let add = command(open, "git -C WORK/NAME worktree add --no-track", &names);
        let r = lead_runs(&kernel, &add).await;
        assert_eq!(r["exit_code"], 0, "{add}: {r}");
        let t1 = work.join("wt/alpha/t1");
        assert!(
            t1.join("MERGED").is_file(),
            "the worktree lacks what was merged after the clone"
        );
        // left work is committed as the card says, by the author the person named
        std::fs::write(t1.join("NEW"), "x\n").unwrap();
        let names = [("PATH", "wt/alpha/t1"), ("MESSAGE", "work")];
        let commit = command(&card, "git -C PATH add -A && git -C PATH commit", &names);
        let r = lead_runs(&kernel, &commit).await;
        assert_eq!(r["exit_code"], 0, "{commit}: {r}");
        let log = "git -C wt/alpha/t1 log -1 --format='%an <%ae> %B'";
        let r = lead_runs(&kernel, log).await;
        let told = r.to_string();
        assert!(
            told.contains("Team Bot <bot@team.test> work")
                && told.contains("Signed-off-by: Team Bot <bot@team.test>"),
            "{r}"
        );
        let r = lead_runs(&kernel, "git -C alpha config user.name").await;
        assert_ne!(r["exit_code"], 0, "the clone itself got an author: {r}");
        // and it goes as the card says: refused while work is left in it, then removed
        let names = [
            ("PATH", "WORK/wt/NAME/TASK"),
            ("WORK", &*root),
            ("NAME", "alpha"),
            ("TASK", "t1"),
        ];
        let remove = command(&card, "git -C WORK/NAME worktree remove PATH", &names);
        std::fs::write(t1.join("LEFT"), "x\n").unwrap();
        assert_ne!(lead_runs(&kernel, &remove).await["exit_code"], 0);
        std::fs::remove_file(t1.join("LEFT")).unwrap();
        let r = lead_runs(&kernel, &remove).await;
        assert_eq!(r["exit_code"], 0, "{remove}: {r}");
        assert!(!t1.exists());
        kernel.stop().await;
    }

    /// A lead below the main one starts what the rules offer its bundle. One exception, said in
    /// the card: a `project_lead`, which the main lead (on the same bundle) starts, holds more on
    /// `github` than a sub-lead does.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_sub_lead_starts_what_the_rules_offer_it() {
        let (_dir, kernel) = team().await;
        let rules = meta(&kernel, BUNDLES)["rules"]["create"].clone();
        for (card, refused) in [("lead", vec!["project_lead"]), ("project_lead", vec![])] {
            let sub = create_as(&kernel, LEAD, card).await;
            let mut got = Vec::new();
            for b in rules[card].as_array().expect("the rules name the bundle") {
                let ask_it = as_caller(
                    &kernel,
                    &sub,
                    BUNDLES,
                    json!({"type": "create", "bundle": b}),
                );
                let r = create_done(&kernel, ask_it).await;
                if r["reason"] == "not_allowed" {
                    got.push(b.as_str().unwrap().to_string());
                }
            }
            assert_eq!(got, refused, "{card}");
        }
        assert!(bundles::LEAD.contains("only the main lead or a project lead starts one"));
        kernel.stop().await;
    }

    /// The program agent call of a card, as its text has it, with WORK and NAME filled in.
    fn program_call(card: &str, work: &str, name: &str) -> Value {
        let line = card
            .lines()
            .find(|l| l.contains(r#""starter":"python_agent""#) && l.trim().starts_with("{"))
            .expect("the card shows the call");
        let line = line.replace("WORK", work).replace("NAME", name);
        let call: Value = serde_json::from_str(line.trim()).expect("the call is JSON");
        let mut args = call["arguments"].clone();
        args.as_object_mut().unwrap().remove("routing");
        args
    }

    /// A lead and a project lead make a program agent with its exec agent and its file agent by
    /// the call their cards show (fantastic #1325): the two sit below the program, the exec
    /// agent's one line is on the program, and no other agent gets a line.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_lead_makes_a_program_agent_with_its_two_agents_as_its_card_shows() {
        let (_dir, kernel) = team().await;
        let work = meta(&kernel, WORKER_FILES)["root"]
            .as_str()
            .unwrap()
            .to_string();
        let pl = create_as(&kernel, LEAD, "project_lead").await;
        for (who, card, name) in [
            (LEAD, bundles::LEAD, "prog_a"),
            (pl.as_str(), bundles::PROJECT_LEAD, "prog_b"),
        ] {
            let call = program_call(card, &work, name);
            let r = create_done(&kernel, as_caller(&kernel, who, BUNDLES, call)).await;
            assert_eq!(r["id"], name, "{who}: {r}");
            let (exec, files) = (format!("{name}_exec"), format!("{name}_files"));
            for (id, parent, can) in [
                (name, who, json!({})),
                (&exec, name, json!({name: {"call": ["result"]}})),
                (&files, name, json!({})),
            ] {
                let a = kernel.resolve_target(id).unwrap_or_else(|| panic!("{id}"));
                assert_eq!(a.parent_id.as_ref().map(|p| p.as_str()), Some(parent));
                assert_eq!(meta(&kernel, id)["can"], can, "{id}");
            }
        }
        kernel.stop().await;
    }

    /// Each agent of `agents` is judged as a create of its own: a bundle the asker may not start,
    /// a chat, a nested list, an entry with no id, or a line on an agent outside the call is
    /// refused, and nothing is made.
    #[tokio::test(flavor = "multi_thread")]
    async fn agents_made_with_a_program_agent_are_judged_one_by_one() {
        let (_dir, kernel) = team().await;
        let good = program_call(bundles::LEAD, "@work", "prog");
        for (at, key, value, reason, says) in [
            (
                0,
                "handler_module",
                json!("web.tools"),
                "not_allowed",
                "web.tools",
            ),
            (0, "handler_module", json!("worker"), "bad_arg", "no card"),
            (0, "agents", json!([]), "bad_arg", "no `agents`"),
            (1, "id", Value::Null, "bad_arg", "no card"),
            (
                0,
                "can",
                json!({"memory": {"call": ["read"]}}),
                "bad_arg",
                "memory",
            ),
            (
                0,
                "can",
                json!({"@root": {"call": ["*"]}}),
                "bad_arg",
                "@root",
            ),
            (
                0,
                "can",
                json!({"$parent": {"call": ["*"]}}),
                "bad_arg",
                "$parent",
            ),
            (1, "can", json!({"*": {"call": ["*"]}}), "bad_arg", "`*`"),
        ] {
            let mut call = good.clone();
            call["fields"]["agents"][at][key] = value.clone();
            let r = create_done(&kernel, as_caller(&kernel, LEAD, BUNDLES, call)).await;
            assert_eq!(r["reason"], reason, "{key} {value}: {r}");
            let said = r["error"].as_str().unwrap_or_default();
            assert!(said.contains(says.trim_matches('`')), "{key} {value}: {r}");
            for id in ["prog", "prog_exec", "prog_files"] {
                assert!(!kernel.exists(id), "{key} {value}: {id} was made");
            }
        }
        kernel.stop().await;
    }

    /// The cadencer the blueprint seeds under the lead (its scope the team, team #491), with its
    /// lines: a beat reaches a created project_lead through the real gate. A digest goes to
    /// an agent with an AI, so the leads here are the real AI chats, their model scripted on
    /// 127.0.0.1: the digest about the worker is in the project_lead's request.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_seeded_cadencer_delivers_a_digest() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let srv = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .respond_with(
                ResponseTemplate::new(200).set_body_raw(answer("ready"), "text/event-stream"),
            )
            .mount(&srv)
            .await;
        let _turn = REAL_LEAD.lock().await;
        let (_dir, kernel, _) = build(Some(&format!("{}/v1/messages", srv.uri()))).await;
        let st = ask(&kernel, "cadencer", json!({"type": "status"})).await;
        assert_eq!(st["settings"]["enabled"], true, "{st}");
        // a project_lead the main lead creates, and the worker it creates (each its own call on
        // the registry): a beat digests the branch
        let made_by = |caller: String, bundle: &'static str| {
            let k = Arc::clone(&kernel);
            async move {
                let ask_it = fantastic_kernel::test_support::as_agent(
                    caller.as_str(),
                    ask(&k, BUNDLES, json!({"type": "create", "bundle": bundle})),
                );
                let r = create_done(&k, ask_it).await;
                r["id"]
                    .as_str()
                    .unwrap_or_else(|| panic!("{caller} creates {bundle}: {r}"))
                    .to_string()
            }
        };
        let pl = made_by(LEAD.to_string(), "project_lead").await;
        let w = made_by(pl.clone(), "worker").await;
        let set = ask(&kernel, "cadencer", json!({"type": "set", "cadence": 1})).await;
        assert!(set.get("error").is_none(), "{set}");
        // the project_lead's digest names its worker and carries the load line; the lead's
        // rolls the branch up under the project_lead's id, and the registry's end of the create
        // (which names `w` too) carries no load line
        let mut got = false;
        for _ in 0..40 {
            got = chats(&srv).await.iter().any(|q| {
                let body = String::from_utf8_lossy(&q.body);
                body.contains(w.as_str()) && body.contains("load: ")
            });
            if got {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        let st = ask(&kernel, "cadencer", json!({"type": "status"})).await;
        assert!(got, "no digest about {w} reached {pl}: {st}");
        assert!(st["digests_sent"].as_u64().unwrap_or(0) >= 1, "{st}");
        kernel.stop().await;
    }

    /// Team #499: work that came with no issue is a task the lead adds itself, with a free
    /// `source`, itself as holder and `running`, and its parts under it; the cadencer the
    /// blueprint seeds then sees the lead and its worker busy with them. A beat tells the idle
    /// lead what its worker holds and asks the check. A cadencer the lead switched off stays
    /// off over a restart; the lead reads its `status` and switches it on, as its card says,
    /// and the first beat after the restart wakes each idle holder, the lead in the same
    /// message as its check. Once both are `done` the lead's row
    /// is `done` and the check still comes. The leads here are the real AI chats, their model
    /// scripted on 127.0.0.1: what the cadencer sent is in their requests.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_lead_records_work_with_no_issue_and_its_cadencer_sees_it() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        const CADENCER: &str = crate::tree::CADENCER_ID;
        const CHECK: &str =
            "Check: is everything that was pending completed, by you and by your workers?";
        let srv = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .respond_with(
                ResponseTemplate::new(200).set_body_raw(answer("ready"), "text/event-stream"),
            )
            .mount(&srv)
            .await;
        let _turn = REAL_LEAD.lock().await;
        let (_dir, kernel, _) = build(Some(&format!("{}/v1/messages", srv.uri()))).await;
        let source = "folder notes: review and improve it; name a source for each claim";
        let whole = as_caller(
            &kernel,
            LEAD,
            TASKS,
            json!({"type": "add", "id": "notes-review", "source": source, "holder": LEAD, "status": "running"}),
        )
        .await;
        assert!(whole.get("error").is_none(), "{whole}");
        let taken = as_caller(
            &kernel,
            LEAD,
            TASKS,
            json!({"type": "add", "id": "notes-review", "source": "again"}),
        )
        .await;
        assert_eq!(taken["reason"], "exists", "{taken}");
        let w = create_as(&kernel, LEAD, "worker").await;
        let part = as_caller(
            &kernel,
            LEAD,
            TASKS,
            json!({"type": "add", "id": "notes-review/a", "source": "notes/a.md", "parent": "notes-review", "holder": w, "status": "running"}),
        )
        .await;
        assert!(part.get("error").is_none(), "{part}");
        let got = as_caller(
            &kernel,
            LEAD,
            TASKS,
            json!({"type": "get", "id": "notes-review"}),
        )
        .await;
        assert_eq!(got["source"], source, "{got}");
        assert_eq!(got["status"], "running", "{got}");
        assert!(
            got["children"].to_string().contains("notes-review/a"),
            "{got}"
        );
        // the cadencer's own read of its scope: who is busy with what
        let rows = |k: Arc<Kernel>| async move {
            let peers: Arc<dyn crate::peers::Peers> = Arc::new(crate::peers::KernelPeers(k));
            let ai: crate::plan::HasAi = Arc::new(|_: &str| true);
            let now = fantastic_ai::helpers::now_secs() as u64;
            fantastic_kernel::test_support::as_agent(
                CADENCER,
                crate::peers::run(|n| {
                    crate::plan::tree_rows(
                        peers,
                        CADENCER.to_string(),
                        Some(TASKS.to_string()),
                        ai,
                        now,
                        n,
                    )
                }),
            )
            .await
            .0
        };
        let row = |rows: &[Value], id: &str| {
            let r = rows.iter().find(|r| r["id"] == id);
            let r = r.unwrap_or_else(|| panic!("no row of {id}: {rows:?}"));
            (
                r["state"].as_str().unwrap_or("").to_string(),
                r["task"].as_str().unwrap_or("").to_string(),
            )
        };
        let seen = rows(kernel.kernel()).await;
        assert_eq!(row(&seen, LEAD), ("busy".into(), "notes-review".into()));
        assert_eq!(row(&seen, &w), ("busy".into(), "notes-review/a".into()));
        let set = json!({"type": "set", "cadence": 1});
        let set = as_caller(&kernel, LEAD, CADENCER, set).await;
        assert_eq!(set["cadence"], 1, "{set}");
        // every request the scripted model got that holds each of `parts`
        let with = |parts: Vec<String>| {
            let srv = &srv;
            async move {
                let all = chats(srv).await;
                all.iter()
                    .filter(|q| {
                        let body = String::from_utf8_lossy(&q.body);
                        parts.iter().all(|p| body.contains(p.as_str()))
                    })
                    .count()
            }
        };
        // wait (a poll with a hang guard) until more than `over` requests hold `parts`
        let comes = |parts: Vec<String>, over: usize| {
            let with = &with;
            async move {
                for _ in 0..80 {
                    if with(parts.clone()).await > over {
                        return true;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                }
                false
            }
        };
        let wake = |task: &str| format!("wake: you hold {task}, continue");
        // a beat: the idle lead is told its worker holds the part, and is asked the check
        let told = vec![format!("{w}: busy · notes-review/a"), CHECK.to_string()];
        assert!(
            comes(told, 0).await,
            "no digest with the check reached the lead"
        );
        // the lead switches its cadencer off; a restart keeps it off, and nothing is in a pass
        let idle = |k: Arc<Kernel>, ids: [String; 2]| async move {
            let mut quiet = 0;
            for _ in 0..160 {
                let mut busy = false;
                for id in &ids {
                    busy |= ask(&k, id, json!({"type": "status"})).await["generating"] == true;
                }
                quiet = if busy { 0 } else { quiet + 1 };
                if quiet == 3 {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
            panic!("an agent of {ids:?} stays in a pass");
        };
        let off = json!({"type": "set", "enabled": false});
        let off = as_caller(&kernel, LEAD, CADENCER, off).await;
        assert_eq!(off["enabled"], false, "{off}");
        idle(kernel.kernel(), [LEAD.to_string(), w.clone()]).await;
        let kernel = kernel.restart().await;
        idle(kernel.kernel(), [LEAD.to_string(), w.clone()]).await;
        let before = with(vec![wake("notes-review/a")]).await;
        // new work comes: the card's two calls on the cadencer, as the lead
        let st = as_caller(&kernel, LEAD, CADENCER, json!({"type": "status"})).await;
        assert_eq!(st["settings"]["enabled"], false, "{st}");
        let on = json!({"type": "set", "enabled": true});
        let on = as_caller(&kernel, LEAD, CADENCER, on).await;
        assert_eq!(on["enabled"], true, "{on}");
        // its first beat after the restart: each idle holder is woken, the lead with its check
        let woken = vec![wake("notes-review"), CHECK.to_string()];
        assert!(
            comes(woken, 0).await,
            "no wake with the check reached the lead"
        );
        assert!(
            comes(vec![wake("notes-review/a")], before).await,
            "the restart woke no worker"
        );
        // both done: the lead's row is done, and the check still comes
        for id in ["notes-review/a", "notes-review"] {
            let done = json!({"type": "status", "id": id, "status": "done"});
            let done = as_caller(&kernel, LEAD, TASKS, done).await;
            assert!(done.get("error").is_none(), "{done}");
        }
        let seen = rows(kernel.kernel()).await;
        assert_eq!(row(&seen, LEAD), ("done".into(), String::new()));
        assert_eq!(row(&seen, &w), ("done".into(), String::new()));
        let asked = with(vec![CHECK.to_string()]).await;
        assert!(
            comes(vec![CHECK.to_string()], asked + 1).await,
            "the check stopped once all was done"
        );
        kernel.stop().await;
    }
}

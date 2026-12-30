//! THE REAL-MODEL TWINS' HALF of the cli scenarios: the task in plain words, the wait for the
//! lead to end its run (an answer with no call), and the run's report. Nothing asserts the model's own path (which tool
//! it called first, how many turns): `report` prints it in the run's log. Run by hand only.

use crate::check::V;
use crate::cli::{self, EXEC, LEAD, PROVIDER};
use crate::ctx::TeamCtx;
use crate::folds;
use crate::scenarios::{self, Shape};
use crate::team::{self, Team};
use crate::Result;
use serde_json::{json, Value};
use std::collections::BTreeMap;

// NO EVENT for a real model's turns: the headless team's MCP channel carries only the settles
// of the harness's own calls, an agent's new history row is pushed to nobody the harness holds
// (base's pass follower `ai::passes::Ends` needs a kernel's ws face, which a headless team does
// not serve), and a vllm/openai model is reached directly, so none of its requests passes the
// harness. The lead's rows are therefore read on this grain.
const POLL_S: f64 = 5.0;
// an ABSENCE window: that the lead answers nothing more after its last answer has no event
const DONE_HOLD_S: f64 = 20.0;
const CHECK_MARGIN_S: f64 = 120.0;

pub const BROKEN: &str = "The repository your exec agent `worker_exec` runs in has a failing test: `python3 test_calc.py` fails, because two functions are wrong (`add` in adder.py, `mul` in muler.py). ";
pub const COMMIT: &str = "The fix must be a git commit, with a clean work tree afterwards. git has no identity set here, so commit with `git -c user.name=Worker -c user.email=worker@example.invalid commit -a -m MESSAGE`. ";
pub const END: &str =
    " When the test passes on the committed tree, end your run.";
pub const DELETE: &str = " Whoever creates an agent deletes it with `delete_agent` on `kernel` (with `keep_memory` true, so its conversation stays for review) when its work is done, and never deletes an agent it did not create.";
/// The precreated tests: the tree a person made stays as it is.
pub const KEEP: &str = " The agents that already exist stay: nobody deletes them.";
pub const KEEP_TREE: &str = " The agents that already exist stay: nobody deletes them. Tell `s1` so too, and that it makes its own scheduler, for its check-ins while its workers work.";
pub const TELL: &str = " A created agent may `send` its parent (the agent that created it), and that message starts the parent's next turn.";

/// The task of scenario `name`, in plain words.
#[must_use]
pub fn task(name: &str) -> String {
    match name {
        "single_lead" => format!("{BROKEN}Find the bugs yourself, fix them and commit the fix. {}{END}", COMMIT.trim()),
        "lead_creates_two" => format!(
            "{BROKEN}Do not fix it yourself: create two workers with the bundle `worker` (`create` on `bundles`), one for adder.py and one for muler.py, each one then sent (`send`) its task naming its file. {COMMIT}Tell each worker to commit its fix this way, and: \"send your parent a message when you are done\".{TELL}{DELETE} Check that the test passes at the end.{END}"
        ),
        "precreated_1_2" => format!(
            "{BROKEN}Two workers already exist, `w1` and `w2`, and can run the exec agent. Do not fix it yourself: send `w1` a message to fix adder.py and `w2` one to fix muler.py (verb `send`). {COMMIT}Tell each worker to commit its fix this way. Wait for both answers, then check that the test passes.{KEEP}{END}"
        ),
        "precreated_tree" => format!(
            "{BROKEN}Your sub-lead `s1` already exists, with two workers under it, `w1` and `w2`. Do not fix it yourself: send `s1` a message to have adder.py fixed through `w1` and muler.py through `w2` (verb `send`). {COMMIT}Tell it to pass on that each fix is committed this way. Wait for its answer, then check that the test passes.{KEEP_TREE}{END}"
        ),
        "leads_create_leads" => format!(
            "{BROKEN}Do not fix it yourself: create one sub-lead with the bundle `sublead` (`create` on `bundles`), then send (`send`) it its task naming both files, adder.py and muler.py. The sub-lead creates one worker per file. {COMMIT}Tell it that each worker commits this way, and tell it: \"send your parent a message when you are done\".{TELL}{DELETE} Check that the test passes at the end.{END}"
        ),
        "checkins_busy_stuck" => format!(
            "{BROKEN}Fix muler.py yourself. Create one sub-lead with the bundle `sublead` (`create` on `bundles`) for adder.py, then send (`send`) it its task. {COMMIT}Tell it to commit its fix this way, and: \"send your parent a message when you are done\".{TELL}{DELETE} Look at the sub-lead on each of your check-ins, and check that the test passes at the end.{END}"
        ),
        _ => String::new(),
    }
}

/// Watches one lead's conversation: it has ended its run when its last assistant row holds
/// no call.
pub struct Lead {
    pub id: String,
    pub rows: Vec<Value>,
    since: i64,
    pub task: String,
    task_row: i64,
}

fn row_id(r: &Value) -> i64 {
    r["id"].as_i64().unwrap_or(0)
}

async fn cadencer_on(team: &Team) -> bool {
    team.result("cadencer", json!({"type": "status"})).await["settings"]["enabled"] == true
}

/// Did the last two checks of the cadencer (not its note that the team changed) change nothing:
/// is each of the lead's last two answers one to a check? After one check a lead may still
/// answer that it waits.
fn answers_two_checks(rows: &[Value]) -> bool {
    let answer = |r: &Value| r["kind"] == "assistant" || r["role"] == "assistant";
    let check = |r: &Value| {
        r["attributes"]["source"] == "cadencer"
            && !r["head"].as_str().unwrap_or("").contains("[team]")
    };
    // what came before each answer, the last answer first
    let mut before = rows.rsplit(answer);
    before.next().is_some_and(|after| !after.iter().any(check))
        && before.next().is_some_and(|b| b.iter().any(check))
        && before.next().is_some_and(|b| b.iter().any(check))
}

/// Is `row` the answer `id`, and does it hold no call? An answer with no call ends the run.
fn holds_no_call(row: &Value, id: i64) -> bool {
    row_id(row) == id
        && row["content"]
            .as_str()
            .is_some_and(|c| fantastic_e2e::ai::toolparse::extract_tool_calls(c).is_empty())
}

impl Lead {
    #[must_use]
    pub fn new(lead: &str) -> Self {
        Self {
            id: lead.into(),
            rows: Vec::new(),
            since: 0,
            task: String::new(),
            task_row: 0,
        }
    }
    pub async fn refresh(&mut self, team: &Team) {
        self.rows = cli::history_rows(team, &self.id).await;
    }
    pub async fn mark(&mut self, team: &Team) {
        self.refresh(team).await;
        self.since = self.rows.last().map_or(0, row_id);
    }
    #[must_use]
    pub fn last_answer(&self) -> Option<&Value> {
        self.rows
            .iter()
            .rev()
            .find(|r| r["kind"] == "assistant" || r["role"] == "assistant")
    }
    async fn got_task(&mut self, team: &Team) -> bool {
        if self.task.is_empty() || self.task_row != 0 {
            return true;
        }
        let hit = team
            .send_t(
                &self.id,
                json!({"type": "grep", "query": self.task, "limit": 50}),
                60.0,
            )
            .await;
        let ids: Vec<i64> = hit["result"]["matches"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(row_id)
            .filter(|i| *i > self.since)
            .collect();
        self.task_row = ids.into_iter().min().unwrap_or(0);
        self.task_row != 0
    }
    pub async fn said_done(&mut self, team: &Team) -> bool {
        if !self.got_task(team).await {
            return false;
        }
        self.refresh(team).await;
        let floor = self.since.max(self.task_row);
        let Some(last) = self.last_answer().cloned() else {
            return false;
        };
        if row_id(&last) <= floor {
            return false;
        }
        // the row itself, whole: a history head is cut, and a call may stand past the cut
        let page = team
            .send_t(
                &self.id,
                json!({"type": "rows", "after": row_id(&last) - 1, "limit": 1}),
                60.0,
            )
            .await;
        holds_no_call(&page["result"]["rows"][0], row_id(&last))
    }
}

/// Send the lead its task in the background (a real model takes minutes).
pub fn hand_task(
    t: &TeamCtx,
    lead: &str,
    text: &str,
    w: &mut Lead,
) -> tokio::task::JoinHandle<Value> {
    let mut text = text.to_string();
    if let Some(wm) = cli::worker_model() {
        text += &format!(
            " Create every worker with `model` {wm}, and every sub-lead with `model` {}.",
            t.plug.model_name()
        );
    }
    w.task = crate::cut(text.trim().split('\n').next().unwrap_or(""), 60);
    let state = t.team().state();
    let (lead, limit) = (lead.to_string(), t.timeout());
    tokio::spawn(async move {
        fantastic_e2e::mcp::session::call_settled(
            &state,
            &lead,
            json!({"type": "send", "client_id": "cli", "text": text}),
            limit,
        )
        .await
    })
}

/// The team has finished, not paused: no AI agent is generating (a card's agent too: its
/// handler is the card's name), no exec job runs, no schedule is left, and the agents' memory
/// gained no row over one poll (a reply or a job's end on its way to an agent between passes).
async fn quiet(t: &TeamCtx) -> bool {
    let rows = scenarios::stored_rows(&t.work.join(".fantastic").join("memory.db"));
    if !idle(t.team()).await {
        return false;
    }
    crate::sleep(POLL_S).await;
    idle(t.team()).await
        && scenarios::stored_rows(&t.work.join(".fantastic").join("memory.db")) == rows
}

async fn idle(team: &Team) -> bool {
    for (i, a) in team.agents().await {
        if a.get("provider_id").is_none() && a["handler_module"] != "ai_chat.tools" {
            continue;
        }
        let st = team.send_t(&i, json!({"type": "status"}), 60.0).await;
        if fantastic_e2e::value::truthy(&st["result"]["generating"]) {
            return false;
        }
    }
    let jobs = team.result(EXEC, json!({"type": "status"})).await;
    if jobs["jobs"]
        .as_array()
        .is_some_and(|j| j.iter().any(|j| j["status"] == "running"))
    {
        return false;
    }
    cli::schedules_left(team).await.is_empty()
}

/// The agents of `bundle` the registry made for the agent whose `rows` these are, each once: the
/// `[bundles create done]` ends it got. Whether one still runs at the end is its maker's own
/// choice, so the tree does not say it.
#[must_use]
pub fn made_of(rows: &[Value], bundle: &str) -> Vec<String> {
    const END: &str = "[bundles create done]";
    let mut out: Vec<String> = Vec::new();
    for r in rows.iter().filter(|r| r["role"] == "user") {
        let text = r["content"].as_str().unwrap_or("");
        for (at, _) in text.match_indices(END) {
            let end = serde_json::Deserializer::from_str(text[at + END.len()..].trim_start())
                .into_iter::<Value>()
                .next();
            let Some(Ok(end)) = end else { continue };
            if let (Some(id), Some(b)) = (end["id"].as_str(), end["bundle"].as_str()) {
                if b == bundle && !out.iter().any(|x| x == id) {
                    out.push(id.to_string());
                }
            }
        }
    }
    out
}

/// Wait for the lead to end its run: `done`, `timeout`, `capped` or `exited`.
pub async fn wait_done(t: &mut TeamCtx, w: &mut Lead, wait_s: f64) -> &'static str {
    let end = crate::now() + wait_s;
    // A WORKING TEAM IS PROGRESS: the runner stops a test whose log is silent for its
    // `no_progress_seconds`, so a line goes out (at most once a minute) whenever the team's log grew since the last one
    let (mut grown, mut said) = (t.team().log().len(), crate::now());
    while crate::now() < end {
        let now = t.team().log().len();
        if now != grown && crate::now() - said >= 60.0 {
            println!(
                "  .. the team works: its log grew by {} bytes",
                now.saturating_sub(grown)
            );
            (grown, said) = (now, crate::now());
        }
        if t.real().capped() {
            return "capped";
        }
        if !t.team_mut().running() {
            return "exited";
        }
        if w.said_done(t.team()).await {
            let last = w.last_answer().map(row_id);
            crate::sleep(DONE_HOLD_S).await;
            w.refresh(t.team()).await;
            if w.last_answer().map(row_id) != last {
                continue;
            }
            // A QUIET TEAM MAY ONLY WAIT: while the cadencer is on, its next check wakes the lead,
            // so the run is finished when two checks in a row changed nothing
            if cadencer_on(t.team()).await && !answers_two_checks(&w.rows) {
                crate::sleep(POLL_S).await;
                continue;
            }
            // AN ANSWER WITH NO CALL IS ALSO HOW A LEAD WAITS (its card: "to wait, end your answer
            // with no call"): the run is finished only when no AI agent is generating and no
            // check-in schedule is left (unscheduling is a lead's very last call)
            if !quiet(t).await {
                crate::sleep(POLL_S).await;
                continue;
            }
            return "done";
        }
        crate::sleep(POLL_S).await;
    }
    "timeout"
}

/// Hand `lead` the task `text` and wait for the end of its run; checks the wait.
pub async fn play_text(t: &mut TeamCtx, v: &mut V, lead: &str, text: &str, label: &str) -> Lead {
    t.elapsed = 0.0;
    play_on(t, v, lead, text, label).await
}

/// [`play_text`] in what is left of the test's time after the tasks played before it.
async fn play_on(t: &mut TeamCtx, v: &mut V, lead: &str, text: &str, label: &str) -> Lead {
    let mut w = Lead::new(lead);
    w.mark(t.team()).await;
    let started = crate::now();
    let _kick = hand_task(t, lead, text, &mut w);
    let wait_s = (t.timeout() - CHECK_MARGIN_S - t.elapsed).max(60.0);
    let how = wait_done(t, &mut w, wait_s).await;
    t.elapsed += crate::now() - started;
    let why = match how {
        "timeout" => "the lead did not end its run before the wait ran out",
        "capped" => "the request cap ended the run (E2E_MAX_REQUESTS)",
        "exited" => "the team exited before the lead ended its run",
        _ => "",
    };
    v.check(format!("{label}the lead ended its run"), how == "done", why);
    w
}

/// The calls in an agent's own answers (`rows` whole), in order: the answer's row, the agent
/// called, the verb. The calls of one answer share its row.
#[must_use]
pub fn calls_in(rows: &[Value]) -> Vec<(i64, String, String)> {
    let mut out = Vec::new();
    for r in rows.iter().filter(|r| r["role"] == "assistant") {
        for c in fantastic_e2e::ai::toolparse::extract_tool_calls(r["content"].as_str().unwrap_or("")) {
            let verb = c.arguments["payload"]["type"].as_str().unwrap_or("");
            let to = c.arguments["to"].as_array().cloned().unwrap_or_default();
            for target in std::iter::once(&c.arguments["target_id"]).chain(&to) {
                if let Some(target) = target.as_str() {
                    out.push((row_id(r), target.to_string(), verb.to_string()));
                }
            }
        }
    }
    out
}

/// Was `worker` cleared before it was handed its task: is there a `context_clear` to it in an
/// answer before the one that holds the first `send` to it (calls of one answer run at the same
/// time)?
#[must_use]
pub fn cleared_before_task(calls: &[(i64, String, String)], worker: &str) -> bool {
    let of = |verb: &str| calls.iter().filter(|(_, a, b)| a == worker && b == verb).map(|c| c.0).min();
    matches!((of("context_clear"), of("send")), (Some(clear), Some(task)) if clear < task)
}

/// A SECOND TASK FOR A WORKER THAT HAD ONE (team #114), after `precreated_1_2`'s fixes: the lead is
/// asked for one more function through `w1`. Its card alone tells it to clear the worker first and
/// to hand the task out in its next answer: the ask does not say it.
///
/// # Errors
/// `python3` or git did not start.
pub async fn second_task(t: &mut TeamCtx, v: &mut V, worker: &str) -> Result<()> {
    let floor = cli::whole_rows(t.team(), LEAD).await.last().map_or(0, row_id);
    let text = format!(
        "The fixes are in. Now give `{worker}` its next task: add a function `sub(a, b)` to adder.py that returns a - b. Do not write it yourself. {COMMIT}Tell `{worker}` to commit it this way, wait for its answer and look at the commit.{KEEP} When it is committed, end your run."
    );
    play_on(t, v, LEAD, &text, "second task: ").await;
    let mut rows = cli::whole_rows(t.team(), LEAD).await;
    rows.retain(|r| row_id(r) > floor);
    let mut calls = calls_in(&rows);
    calls.retain(|(_, a, _)| a == worker);
    v.check(
        format!("second task: the lead cleared {worker}'s context in one answer and handed it the task in a later one"),
        cleared_before_task(&calls, worker),
        format!("{calls:?}"),
    );
    let (_, code, _) = cli::git(&t.repo, &["show", "HEAD:adder.py"]);
    let out = std::process::Command::new("python3")
        .args(["-c", &format!("{code}\nassert sub(5, 3) == 2 and add(2, 3) == 5\nprint('ok')\n")])
        .output()?;
    v.check(
        "second task: `sub` is committed and right, and `add` still is",
        out.status.success(),
        crate::cut(&String::from_utf8_lossy(&out.stderr), 400),
    );
    let status = cli::git(&t.repo, &["status", "--porcelain"]).1;
    v.check("second task: the work tree is clean", status.trim().is_empty(), status);
    Ok(())
}

/// One reading of [`until_outcome`]'s condition.
pub type Read<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = bool> + Send + 'a>>;

/// Wait until `holds` is true of the team and its outside (its forge, its files), or `wait_s` ran
/// out, the plug failed or the team exited. A real model's calls reach the harness by no event
/// ([`POLL_S`]); while the team works a line a minute goes out, as [`wait_done`]'s.
pub async fn until_outcome(t: &mut TeamCtx, wait_s: f64, holds: impl for<'a> Fn(&'a TeamCtx) -> Read<'a>) -> bool {
    let end = crate::now() + wait_s;
    let (mut grown, mut said) = (t.team().log().len(), crate::now());
    loop {
        if holds(t).await {
            return true;
        }
        if crate::now() >= end || t.plug.errored() || t.real().capped() || !t.team_mut().running() {
            return false;
        }
        let now = t.team().log().len();
        if now != grown && crate::now() - said >= 60.0 {
            println!("  .. the team works: its log grew by {} bytes", now.saturating_sub(grown));
            (grown, said) = (now, crate::now());
        }
        crate::sleep(POLL_S).await;
    }
}

/// The AI agents the lead started that are still there: every agent on a shipped card but the lead.
pub async fn started_left(t: &TeamCtx) -> Vec<String> {
    const CARDS: [&str; 6] = ["lead", "project_lead", "worker", "issue_keeper", "issue_writer", "spec_reviewer"];
    let mut left = t.team().runs_on(&CARDS).await;
    left.retain(|id| id != LEAD);
    left
}

/// Hand `lead` the task of scenario `name` and wait for the end of its run.
pub async fn play(t: &mut TeamCtx, v: &mut V, lead: &str, name: &str, label: &str) -> Lead {
    play_text(t, v, lead, &task(name), label).await
}

/// The lead runs its provider's default model: setup writes it on the lead (`lead_chat`), so its
/// record lists it, for every plug.
pub async fn lead_on_default(t: &TeamCtx, v: &mut V, label: &str) {
    let want = t.plug.model_name();
    let lead = t
        .team()
        .agents()
        .await
        .get(LEAD)
        .cloned()
        .unwrap_or(json!({}));
    v.check(
        format!("{label}the lead's record names the default model"),
        lead["model"] == want.as_str(),
        lead["model"].to_string(),
    );
    let m = t
        .team()
        .send_t(PROVIDER, json!({"type": "models"}), 60.0)
        .await;
    v.check(
        format!("{label}the provider's default model is {want}"),
        m["result"]["default"] == want.as_str(),
        m["result"].to_string(),
    );
}

/// The workers ran on the model the lead was told to give them (`E2E_WORKER_MODEL`): a model
/// the provider's own `usage` counts requests for.
pub async fn workers_on_model(t: &TeamCtx, v: &mut V, label: &str) {
    // without E2E_WORKER_MODEL every agent runs the lead's own model
    let worker = cli::worker_model().unwrap_or_else(|| t.plug.model_name());
    let u = t
        .team()
        .send_t(PROVIDER, json!({"type": "usage"}), 60.0)
        .await;
    let seen: Vec<String> = u["result"]["by_model"]
        .as_object()
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    v.check(
        format!("{label}the workers ran on {worker}, as the task told the lead"),
        seen.contains(&worker),
        format!("{seen:?}"),
    );
}

/// No schedule is left, and no lead made more than one scheduler.
pub async fn no_schedule_left(t: &TeamCtx, v: &mut V, label: &str) {
    let left = cli::schedules_left(t.team()).await;
    v.check(
        format!("{label}no schedule is left (a scheduler agent may stay)"),
        left.is_empty(),
        format!("{left:?}"),
    );
    let per = cli::schedulers_per_lead(t.team()).await;
    v.check(
        format!("{label}no more than one scheduler per lead"),
        per.values().all(|n| *n <= 1),
        format!("{per:?}"),
    );
}

/// The door's key is on no file of the run (outside `secrets/`).
pub fn check_key_not_on_disk(t: &TeamCtx, v: &mut V) {
    let Some(k) = t.plug.key_env().and_then(|e| crate::env(&e)) else {
        return;
    };
    v.check(
        "the door's key is on no file of the run (outside secrets/)",
        crate::ctx::files_holding(&t.run_dir, &k, &["secrets"], &[]).is_empty(),
        "a file of the run holds the key",
    );
}

/// Print what the model did: not asserted, only logged.
pub async fn report(t: &TeamCtx, w: Option<&mut Lead>) {
    let r = t.real();
    r.finish(t.team()).await;
    let tot = r.totals();
    println!(
        "  report: {:.0}s, {} requests, {} tokens in, {} out (cost.json on stop)",
        t.elapsed, tot["requests"], tot["input_tokens"], tot["output_tokens"]
    );
    if let Some(a) = tot["agents"].as_object() {
        println!("  report: agents: {}", Value::Object(a.clone()));
    }
    let mut calls: BTreeMap<String, usize> = BTreeMap::new();
    for (a, verb) in team::log_calls(&t.team().log()) {
        *calls.entry(format!("{a} {verb}")).or_insert(0) += 1;
    }
    let mut top: Vec<(&String, &usize)> = calls.iter().collect();
    top.sort_by(|a, b| b.1.cmp(a.1));
    println!("  report: calls {:?}", &top[..top.len().min(12)]);
    if let Some(w) = w {
        w.refresh(t.team()).await;
        if !w.rows.is_empty() {
            let recalls: usize = calls
                .iter()
                .filter(|(k, _)| k.ends_with(" recall"))
                .map(|(_, n)| *n)
                .sum();
            println!("  report: {}", folds::report_line(&w.rows, recalls));
            // the context ledger (team #323, fantastic #618): per request and in total, from
            // the lead's rows' own attributes; kept beside cost.json
            let book = crate::ledger::ledger(&w.rows);
            println!("  report: {}", crate::ledger::report_line(&book));
            let path = t.run_dir.join("ledger.json");
            if let Err(e) = std::fs::write(&path, format!("{book:#}\n")) {
                println!("  report: ledger.json not written: {e}");
            }
            let mine: Vec<&Value> = w.rows.iter().filter(|r| r["kind"] == "assistant").collect();
            let first = mine
                .first()
                .map(|r| crate::cut(r["head"].as_str().unwrap_or(""), 100))
                .unwrap_or_default();
            println!(
                "  report: the lead took {} turns; its first: {first:?}",
                mine.len()
            );
        }
    }
}

/// `gpu_cli/<name>` for the precreated trees: the lead is told the task; the tree after is the tree before.
///
/// # Errors
/// The start failed.
pub async fn precreated_run(
    t: &mut TeamCtx,
    v: &mut V,
    name: &str,
    tree: &[(&str, &str)],
) -> Result<()> {
    let before: Shape = scenarios::precreate(t, v, tree).await?;
    let mut w = play(t, v, LEAD, name, "").await;
    no_schedule_left(t, v, "").await;
    lead_on_default(t, v, "").await;
    workers_on_model(t, v, "").await;
    scenarios::precreated_end(t, v, &before).await;
    check_key_not_on_disk(t, v);
    report(t, Some(&mut w)).await;
    let _ = EXEC;
    Ok(())
}

// ---- the ssh twins on a real model (gpu_cli_ssh) -----------------------------------------------

/// The task of an ssh twin, in plain words (after the box's words, [`crate::ssh::wiring`]).
#[must_use]
pub fn ssh_task(name: &str) -> String {
    let on_box = "its commands go to the box with ssh through `worker_exec`, in the form above: say so in the task, with the ssh line";
    match name {
        "single_lead" => format!(
            "{BROKEN}Fix adder.py in your local clone, commit and push; then, in your workspace on the box (its clone `~/repo`, every command there with ssh through `{EXEC}`), pull, fix muler.py, commit and push. {COMMIT}"
        ),
        "precreated_1_2" => format!(
            "{BROKEN}Your workers `w1` and `w2` exist here. Have `w1` fix adder.py (commit, push; `send` with a `text`). Then make the box's clone and have `w2` pull, fix muler.py, commit and push there: {on_box}. Read `w2`'s `history`. {COMMIT}Tell each worker to commit this way.{KEEP}"
        ),
        "precreated_tree" => format!(
            "{BROKEN}Your sub-lead `s1` exists here, with its workers `w1` and `w2`. Make the box's clone first. Then have `s1` get adder.py fixed through `w1` (commit, push), and muler.py fixed on the box through `w2` (pull first, commit, push): {on_box}, for `s1` to pass on to `w2` word for word. Read `w2`'s `history`. {COMMIT}Tell it to pass it on.{KEEP_TREE}"
        ),
        "lead_creates_two" => format!(
            "{BROKEN}Create two workers here (`create` on `bundles`): `w1` for adder.py, bundle `worker`, then `send` it that task; and one for the box, bundle `remote_worker`. Make the box's clone, then `send` the second its task: pull, fix muler.py, commit and push on the box, where {on_box}. Each commits and pushes. {COMMIT}{DELETE}"
        ),
        "leads_create_leads" => format!(
            "{BROKEN}Make the box's clone, then create one sub-lead here (`create` on `bundles`, bundle `sublead`) and `send` it its task: one worker fixes adder.py here (bundle `worker`), and one pulls, fixes muler.py, commits and pushes on the box (bundle `remote_worker`), where {on_box}, for the sub-lead to pass on to that worker word for word. Each worker commits and pushes; the sub-lead deletes both when done. {COMMIT}{DELETE}"
        ),
        "checkins_busy_stuck" => format!(
            "{BROKEN}Make the box's clone first, then fix muler.py yourself in your workspace on the box (pull, fix, commit and push there; {on_box}). Create one sub-lead here with the bundle `sublead` (`create` on `bundles`) for adder.py; it works HERE, in the local clone through `worker_exec`, never on the box. Then `send` it its task: fix adder.py here, commit, push, and \"send your parent a message when you are done\". {COMMIT}{TELL}{DELETE} Look at the sub-lead on each of your check-ins."
        ),
        _ => String::new(),
    }
}

/// `gpu_cli_ssh/<name>` for a lead that creates: the registry on, the box, the wiring in words.
///
/// # Errors
/// A start or a box that fails (no podman: the probe's SKIP).
pub async fn ssh_create_run(t: &mut TeamCtx, v: &mut V, name: &str) -> Result<()> {
    use crate::ssh::{self, BoxRun};
    if let Some(why) = ssh::why_not() {
        return Err(format!("SKIP: {why}").into());
    }
    let mut b = BoxRun::start(t, "box", true).await?;
    cli::start(
        t,
        cli::Start {
            bundles: cli::create_bundles(name),
            ..cli::Start::default()
        },
    )
    .await?;
    let mut expect = scenarios::provider_there(t);
    expect.insert(LEAD.into(), (cli::LEAD_BUNDLE.into(), team::ROOT.into()));
    expect.insert(
        "bundles".into(),
        ("agentic_resources.tools".into(), LEAD.into()),
    );
    scenarios::fleet_there(v, t, "the lead, its provider (and store) and its bundles registry are loaded, under the ids laid", &expect).await;
    let before = cli::tree(t.team()).await;
    b.publish(t)?;
    let text = format!("{}{}{END}", ssh::wiring(t, &b), ssh_task(name));
    let mut w = play_text(t, v, LEAD, &text, "").await;
    no_schedule_left(t, v, "").await;
    lead_on_default(t, v, "").await;
    workers_on_model(t, v, "").await;
    let (ok, why) = cli::solved(t, &t.repo);
    v.check(
        "solved in the local clone (the test passes on HEAD, the fix is committed)",
        ok,
        why,
    );
    let after = cli::tree(t.team()).await;
    let after =
        cli::without_new_schedulers(t.team(), &after, &before.keys().cloned().collect()).await;
    v.check(
        "the records are the ones it started with (a lead's scheduler may stay)",
        after == before,
        format!("before {:?} after {:?}", before.keys(), after.keys()),
    );
    v.check(
        "something was created",
        team::log_calls(&t.team().log())
            .iter()
            .any(|(a, b)| a == "bundles" && b == "create"),
        "",
    );
    b.end(t, v, "", true, true).await;
    report(t, Some(&mut w)).await;
    b.removed(v, "");
    Ok(())
}

/// `gpu_cli_ssh/<name>` for the precreated trees: the box's work goes to `w2` (`precreated_1_2`)
/// or through `s1` to `w2` (`precreated_tree`), as the task says.
///
/// # Errors
/// A start or a box that fails (no podman: the probe's SKIP).
pub async fn ssh_precreated_run(
    t: &mut TeamCtx,
    v: &mut V,
    name: &str,
    tree: &[(&str, &str)],
) -> Result<()> {
    use crate::ssh::{self, BoxRun};
    if let Some(why) = ssh::why_not() {
        return Err(format!("SKIP: {why}").into());
    }
    let mut b = BoxRun::start(t, "box", true).await?;
    let before = scenarios::precreate(t, v, tree).await?;
    b.publish(t)?;
    let text = format!("{}{}{END}", ssh::wiring(t, &b), ssh_task(name));
    let mut w = play_text(t, v, LEAD, &text, "").await;
    no_schedule_left(t, v, "").await;
    lead_on_default(t, v, "").await;
    workers_on_model(t, v, "").await;
    scenarios::precreated_end(t, v, &before).await;
    b.end(t, v, "", true, true).await;
    report(t, Some(&mut w)).await;
    b.removed(v, "");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_done_ends_the_run_when_two_checks_in_a_row_changed_nothing() {
        let answer = || json!({"kind": "assistant", "role": "assistant", "head": "ok"});
        let from = |who: &str, head: &str| json!({"kind": "user", "role": "user", "head": head, "attributes": {"source": who}});
        let check = || from("cadencer", "[from cadencer] Check:");
        let team = || from("cadencer", "[from cadencer] [team] The team of `lead` changed.");
        let reply = || from("lead", "[reply to 5 · w1 send]");
        assert!(answers_two_checks(&[answer(), check(), answer(), check(), answer()]));
        assert!(answers_two_checks(&[check(), answer(), check(), reply(), answer()]));
        assert!(!answers_two_checks(&[reply(), answer(), check(), answer()]), "one check");
        assert!(!answers_two_checks(&[check(), answer(), check(), answer(), reply(), answer()]), "work after them");
        assert!(!answers_two_checks(&[team(), answer(), team(), answer()]), "the team's change");
        assert!(!answers_two_checks(&[check(), answer(), check(), answer(), check()]), "a third, not answered yet");
        assert!(!answers_two_checks(&[]));
    }

    #[test]
    fn a_worker_is_cleared_in_an_answer_before_its_task() {
        let clear = r#"{"name":"send","arguments":{"routing":{"target_id":"w1"},"type":"context_clear"}}"#;
        let task = r#"{"name":"send","arguments":{"routing":{"target_id":"w1"},"type":"send","text":"go"}}"#;
        let row = |id: i64, content: &str| json!({"id": id, "role": "assistant", "content": content});
        let ok = |rows: &[Value]| cleared_before_task(&calls_in(rows), "w1");
        assert!(ok(&[row(1, clear), row(3, task)]));
        assert!(!ok(&[row(1, &format!("{clear}\n{task}"))]), "both in one answer");
        assert!(!ok(&[row(1, task), row(3, clear)]), "the task first");
        assert!(!ok(&[row(1, task)]), "no clear");
        assert!(!cleared_before_task(&calls_in(&[row(1, clear), row(3, task)]), "w2"), "another worker");
        let told = json!({"id": 1, "role": "user", "content": clear});
        assert!(!ok(&[told, row(3, task)]), "words the lead was sent are no call of its own");
    }

    #[test]
    fn an_answer_ends_the_run_when_its_own_row_holds_no_call() {
        let row = json!({"id": 7, "role": "assistant", "content": "All fixed: the test passes."});
        assert!(holds_no_call(&row, 7));
        assert!(!holds_no_call(&row, 6), "another row");
        let send = r#"{"name":"send","arguments":{"routing":{"target_id":"w1"},"type":"send","text":"go"}}"#;
        let busy = json!({"id": 7, "role": "assistant", "content": format!("Handing it out.\n{send}")});
        assert!(!holds_no_call(&busy, 7), "an answer with a call goes on");
        assert!(!holds_no_call(&Value::Null, 7), "no such row");
    }
}

//! THE THREE ATOMIC FOLDS of fantastic's autofold in the coding scenarios (team #323), as
//! fantastic's context machine decides them (fantastic #868: a row's state is decided once,
//! before its first send, and every later request renders that decision byte for byte).
//!
//! Three kinds: a large reply (over 16000 tokens, ~64,000 characters) is FOLDED FROM ITS FIRST
//! SEND: `<folded id="N" verb=… from=… tokens=… head=…/>` and the `unfold:` call that reads it
//! back, never whole in a request; a thought (an assistant row's `thinking`) is only its anchor
//! `<thought id="N" tokens=…/>` from the first request that carries its row; a recall reply is
//! a NEW row, WHOLE in every request from the one after the `recall`, and never refolded. Every
//! anchor is byte-identical in every request after its first. The store keeps every row whole;
//! `recall {id}` reads one back.
//!
//! The scripted twins play it with the lead's own turns: a thought and a large reply, then two
//! recalls by id (the ids the probe reads from the lead's history between the messages and
//! binds to `{{row_big}}` / `{{row_thought}}`). `check` reads the plug's request bodies. The
//! real-model twins assert nothing of this: `report_line` counts.

use crate::check::V;
use crate::cli::{self, LEAD};
use crate::ctx::TeamCtx;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

pub const BIG_FIRST: &str = "BIG0000 ";
pub const BIG_LAST: &str = "BIG0099 ";
pub const THOUGHT_MARK: &str = "THOUGHT-MARK-7f3a91";
pub const WINDOW: u64 = 200_000;
/// A body over this many characters folds once answered.
pub const FOLD_CHARS: u64 = 64_000;
pub const MORE: &str = "Now read back the large reply and the thought you folded, then finish.";
/// The placeholders `bind_rows` binds.
pub const ROW_NAMES: [&str; 2] = ["row_big", "row_thought"];

fn anchor() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"<folded [^>]*/>|<thought [^>]*/>").expect("a valid pattern"))
}

/// The index (among the lead's turns) of the turn that thinks and prints.
#[must_use]
pub fn at_of(script: &[Value]) -> usize {
    script
        .iter()
        .position(|t| t.get("thinking").is_some())
        .unwrap_or(0)
}

/// The lead's window, as the model's, laid on its seeded record before the start
/// ([`crate::cli::Start::records`]): a 70k-character reply is inlined whole.
#[must_use]
pub fn window() -> (String, Map<String, Value>) {
    let mut m = Map::new();
    m.insert("context_window".into(), json!(WINDOW));
    (LEAD.to_string(), m)
}

/// The lead runs on the window laid before the start.
pub async fn widened(t: &TeamCtx, v: &mut V, lead: &str) {
    let rec = t
        .team()
        .agents()
        .await
        .get(lead)
        .cloned()
        .unwrap_or_default();
    v.check(
        "the lead's context window is the model's, so a 70k-character reply is inlined whole",
        rec["context_window"] == json!(WINDOW),
        crate::cut(&rec["context_window"].to_string(), 300),
    );
}

/// The ids the second message recalls: the user row over the fold, the assistant row with a thought.
#[must_use]
pub fn rows_of(rows: &[Value]) -> (Vec<Value>, Vec<Value>) {
    let big = rows
        .iter()
        .filter(|r| r["role"] == "user" && r["bytes"].as_u64().unwrap_or(0) > FOLD_CHARS)
        .map(|r| r["id"].clone())
        .collect();
    let thought = rows
        .iter()
        .filter(|r| r["role"] == "assistant" && fantastic_e2e::value::truthy(&r["has_thinking"]))
        .map(|r| r["id"].clone())
        .collect();
    (big, thought)
}

/// Between the two messages: the large reply's row and the thought's row, bound for the plug.
pub async fn bind_rows(
    t: &TeamCtx,
    v: &mut V,
    lead: &str,
    label: &str,
) -> (Vec<Value>, Vec<Value>) {
    let (big, thought) = rows_of(&cli::history_rows(t.team(), lead).await);
    v.check(
        format!("{label}the store holds the large reply as one row over {FOLD_CHARS} characters and the thought as one row"),
        big.len() == 1 && thought.len() == 1,
        format!("big {big:?} thought {thought:?}"),
    );
    if big.len() == 1 && thought.len() == 1 {
        let mut m = Map::new();
        m.insert("row_big".into(), big[0].clone());
        m.insert("row_thought".into(), thought[0].clone());
        if let Err(e) = t.model().bind(&[], m) {
            v.fail(format!("{label}bind the rows: {e}"));
        }
    }
    (big, thought)
}

/// The text of each request of the lead's lane (every message, joined).
#[must_use]
pub fn main_requests(t: &TeamCtx) -> Vec<String> {
    let m = t.model();
    m.requests()
        .into_iter()
        .zip(m.request_lanes())
        .filter(|(_, l)| l == "main")
        .map(|(body, _)| {
            body["messages"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|msg| match &msg["content"] {
                    Value::String(s) => s.clone(),
                    Value::Array(a) => a
                        .iter()
                        .filter(|b| b.is_object())
                        .map(|b| b["text"].as_str().unwrap_or("").to_string())
                        .collect::<Vec<_>>()
                        .join("\n"),
                    _ => String::new(),
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect()
}

/// The anchors of a text.
#[must_use]
pub fn anchors(text: &str) -> Vec<String> {
    anchor()
        .find_iter(text)
        .map(|m| m.as_str().to_string())
        .collect()
}

/// `large`, `thought` or `recall`.
#[must_use]
pub fn kind_of(a: &str) -> &'static str {
    if a.starts_with("<thought") {
        "thought"
    } else if a.contains("verb=\"recall\"") {
        "recall"
    } else {
        "large"
    }
}

fn id_text(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

/// The three folds, in the requests of the lead (request `at` is the turn that thinks and prints).
pub async fn check(
    t: &TeamCtx,
    v: &mut V,
    label: &str,
    at: usize,
    found: &(Vec<Value>, Vec<Value>),
    lead: &str,
) {
    let reqs = main_requests(t);
    let n = at + 7;
    if !v.check(
        format!(
            "{label}folds: the lead's lane made the {n} requests the fold turns need (it made {})",
            reqs.len()
        ),
        reqs.len() >= n,
        format!("{} requests", reqs.len()),
    ) {
        return;
    }
    let big_id = found.0.first().map_or_else(|| "0".into(), id_text);
    let thought_id = found.1.first().map_or_else(|| "0".into(), id_text);
    // lines counted outside the anchors: an anchor's `head` previews the reply's first line
    let count = |k: usize, mark: &str| anchor().replace_all(&reqs[k], "").matches(mark).count();
    for k in 0..=at {
        v.check(
            format!("{label}folds: request {k} holds neither the large reply nor the thought"),
            count(k, BIG_LAST) == 0 && count(k, THOUGHT_MARK) == 0,
            "",
        );
    }
    // FOLDED BEFORE SEND (fantastic #868/#869): the large reply is folded, with its summary,
    // from the request right after its call on; it never goes out whole
    for k in [at + 1, at + 2, at + 3] {
        let big: Vec<String> = anchors(&reqs[k])
            .into_iter()
            .filter(|a| kind_of(a) == "large")
            .collect();
        v.check(
            format!("{label}folds: request {k}: the large reply is only its anchor (`get: {big_id}`), no line of it"),
            big.len() == 1 && big[0].contains(&format!("id=\"{big_id}\"")) && count(k, BIG_FIRST) == 0 && count(k, BIG_LAST) == 0,
            format!("{big:?}"),
        );
    }
    v.check(
        format!("{label}folds: the thought is never whole in a request before its recall (only its anchor, from the next request on)"),
        (0..at + 5).all(|k| count(k, THOUGHT_MARK) == 0),
        "the thought text reached the model",
    );
    let mut all_named = true;
    for (k, req) in reqs.iter().enumerate().skip(at + 1) {
        let th: Vec<String> = anchors(req)
            .into_iter()
            .filter(|a| kind_of(a) == "thought")
            .collect();
        if !(!th.is_empty() && th[0].contains(&format!("id=\"{thought_id}\""))) {
            v.check(
                format!(
                    "{label}folds: request {k} names the thought by its anchor (id {thought_id})"
                ),
                false,
                format!("{th:?}"),
            );
            all_named = false;
            break;
        }
    }
    if all_named {
        v.check(format!("{label}folds: every request from {} on names the thought by its anchor (id {thought_id})", at + 1), true, "");
    }
    v.check(
        format!("{label}folds: the recall reply of the large row carries the whole body (once: the first is still an anchor)"),
        count(at + 4, BIG_FIRST) == 1 && count(at + 4, BIG_LAST) == 1,
        format!("first {} last {}", count(at + 4, BIG_FIRST), count(at + 4, BIG_LAST)),
    );
    let rec5: Vec<String> = anchors(&reqs[at + 5])
        .into_iter()
        .filter(|a| kind_of(a) == "recall")
        .collect();
    v.check(
        format!("{label}folds: one request later that recall reply is still whole (a recall reply is never refolded)"),
        rec5.is_empty() && count(at + 5, BIG_LAST) == 1,
        format!("{rec5:?} last {}", count(at + 5, BIG_LAST)),
    );
    v.check(
        format!("{label}folds: the recall reply of the thought carries the whole thought"),
        count(at + 5, THOUGHT_MARK) == 1,
        format!("{}", count(at + 5, THOUGHT_MARK)),
    );
    let rec6: Vec<String> = anchors(&reqs[at + 6])
        .into_iter()
        .filter(|a| kind_of(a) == "recall")
        .collect();
    v.check(
        format!("{label}folds: one request later both recall replies are still whole (the body and the thought)"),
        rec6.is_empty() && count(at + 6, BIG_LAST) == 1 && count(at + 6, THOUGHT_MARK) == 1,
        format!("{rec6:?}"),
    );
    let mut seen: Vec<(String, usize)> = Vec::new();
    let mut first: HashMap<String, usize> = HashMap::new();
    for (k, text) in reqs.iter().enumerate() {
        for a in anchors(text) {
            if !first.contains_key(&a) {
                first.insert(a.clone(), k);
                seen.push((a, k));
            }
        }
    }
    let mut broken = Vec::new();
    for (a, f) in &seen {
        for (k, text) in reqs.iter().enumerate().skip(*f) {
            if !anchors(text).contains(a) {
                broken.push((crate::cut(a, 60), k));
            }
        }
    }
    v.check(
        format!("{label}folds: every anchor is byte-identical in every request after its first ({} anchors)", seen.len()),
        !seen.is_empty() && broken.is_empty(),
        format!("{:?}", &broken[..broken.len().min(3)]),
    );
    let whole = t
        .team()
        .send_t(
            lead,
            json!({"type": "recall", "id": found.0.first().cloned().unwrap_or(json!(0))}),
            60.0,
        )
        .await;
    let text = whole["result"].to_string();
    v.check(
        format!("{label}folds: the store still holds the large reply whole (recall {big_id}: first and last line)"),
        text.contains(BIG_FIRST) && text.contains(BIG_LAST),
        crate::cut(&text, 200),
    );
    let kept = t
        .team()
        .send_t(
            lead,
            json!({"type": "recall", "id": found.1.first().cloned().unwrap_or(json!(0))}),
            60.0,
        )
        .await;
    v.check(
        format!("{label}folds: the store still holds the thought whole (recall {thought_id}: its thinking)"),
        kept["result"].to_string().contains(THOUGHT_MARK),
        crate::cut(&kept["result"].to_string(), 200),
    );
    let _ = LEAD;
}

/// What the lead's history says it folded (the real-model report): counts, nothing asserted.
/// A recall reply is never refolded (fantastic #868), so there is no refold to count.
#[must_use]
pub fn report_line(rows: &[Value], recall_calls: usize) -> String {
    let mut ordered: Vec<&Value> = rows.iter().filter(|r| !r["id"].is_null()).collect();
    ordered.sort_by_key(|r| r["id"].as_i64().unwrap_or(0));
    let (mut large, mut recalled, mut thoughts) = (0, 0, 0);
    let rr = Regex::new(r"^\[reply to \S+ · \S+ recall\b").expect("a valid pattern");
    for r in &ordered {
        if fantastic_e2e::value::truthy(&r["has_thinking"]) {
            thoughts += 1;
        }
        let head = r["head"].as_str().unwrap_or("");
        if r["role"] != "user" || !head.starts_with("[reply to") {
            continue;
        }
        if rr.is_match(head) {
            recalled += 1;
        } else if r["bytes"].as_u64().unwrap_or(0) > FOLD_CHARS {
            large += 1;
        }
    }
    format!(
        "folds: large replies {large}, thoughts {thoughts}, recalls {recall_calls}, recall replies {recalled} (counted from the lead's history; the model decides, nothing is asserted)"
    )
}

/// THE LEDGER OF THE SCRIPTED TWINS (team #323): read off the lead's rows after both messages.
/// Every answer is a metered request whose prompt tokens are shared out by the bytes of its
/// context parts, summing to the endpoint's count exactly, and the steps add up to the lead's
/// running totals. The fold counts are printed, not bounded: base counts a fold only when a
/// row sent whole is later sent reduced, and the scripted run's lead sends none that way.
pub async fn check_ledger(t: &TeamCtx, v: &mut V, pre: &str, lead: &str) {
    let rows = cli::history_rows(t.team(), lead).await;
    let book = crate::ledger::ledger(&rows);
    println!("  {pre}{}", crate::ledger::report_line(&book));
    let tot = &book["total"];
    let reqs = book["requests"].as_array().cloned().unwrap_or_default();
    v.check(
        format!("{pre}the ledger has a request for every answer of the lead, each metered"),
        !reqs.is_empty() && tot["unmetered"] == 0,
        crate::cut(&tot.to_string(), 300),
    );
    let sums = reqs.iter().all(|r| {
        let s: u64 = r["tokens"]
            .as_object()
            .map_or(0, |m| m.values().filter_map(Value::as_u64).sum());
        Some(s) == r["prompt"].as_u64()
    });
    v.check(
        format!("{pre}each request's tokens per part sum to its prompt tokens"),
        sums,
        "",
    );
    // the steps add up to what the newest row keeps: no request lost, none counted twice
    let newest = rows
        .iter()
        .filter(|r| r["attributes"]["totals"].is_object())
        .max_by_key(|r| r["id"].as_i64().unwrap_or(0))
        .map(|r| r["attributes"]["totals"].clone())
        .unwrap_or_default();
    // the chat counts the answers of its setup too, which stand before every request of the lead
    let setup = crate::ledger::setup_totals(&rows);
    let less =
        |now: &Value, was: &Value| json!(now.as_u64().unwrap_or(0) - was.as_u64().unwrap_or(0));
    let nonzero = |m: &Value| -> Value {
        m.as_object()
            .map(|o| {
                o.iter()
                    .filter(|(_, n)| n.as_u64().unwrap_or(0) > 0)
                    .map(|(k, n)| (k.clone(), n.clone()))
                    .collect()
            })
            .unwrap_or_default()
    };
    let same = ["requests", "folds", "recalls", "refolds"]
        .iter()
        .all(|k| tot[*k] == less(&newest[*k], &setup[*k]))
        && nonzero(&tot["bytes"])
            == nonzero(&Value::Object(
                newest["bytes"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(k, n)| (k.clone(), less(n, &setup["bytes"][k])))
                    .collect(),
            ));
    v.check(
        format!("{pre}the ledger's steps add up to the lead's running totals"),
        same,
        crate::cut(&format!("ledger {tot} · newest row {newest}"), 400),
    );
}

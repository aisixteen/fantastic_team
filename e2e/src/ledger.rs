//! THE CONTEXT LEDGER of a run (team #323, fantastic #618): per request and in total, the
//! tokens each part of the context took and the fold / recall / refold counts, read off a
//! chat's stored rows.
//!
//! Every assistant row keeps, in its `attributes` (fantastic #621, #766): `window`, the
//! prompt side of the request its parts describe (`prompt`, and `cache_read` and
//! `cache_write` when the endpoint reports them; absent when it reports nothing), `used`
//! (the pass's `completion` among its counts) and the chat's running `totals` (`requests`,
//! `bytes` per part name, `folds`, `recalls`, `refolds`). One request is the step between two
//! rows' `totals`: its bytes per part and its fold counts. Its tokens per part are its prompt
//! tokens (`prompt` + `cache_read` + `cache_write`) shared out by the bytes, so they sum to the
//! endpoint's exact count. Nothing here reads a request body or replays the `parts` deltas:
//! base's totals carry it.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// One request of a chat, as its assistant row tells it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Request {
    /// The assistant row the request earned.
    pub row: i64,
    /// The prompt tokens the endpoint counted (`prompt` + `cache_read` + `cache_write`), or none.
    pub prompt: Option<u64>,
    /// The accepted answer's output tokens, or none when the endpoint reported nothing.
    pub output: Option<u64>,
    pub cache_read: Option<u64>,
    pub cache_write: Option<u64>,
    /// Bytes per part name this request carried.
    pub bytes: BTreeMap<String, u64>,
    /// Tokens per part name: `prompt` shared out by `bytes` (empty with no `prompt`).
    pub tokens: BTreeMap<String, u64>,
    pub folds: u64,
    pub recalls: u64,
    pub refolds: u64,
}

fn num(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

fn opt(v: &Value, k: &str) -> Option<u64> {
    v.get(k).and_then(Value::as_u64)
}

fn bytes_of(totals: &Value) -> BTreeMap<String, u64> {
    totals
        .get("bytes")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .map(|(k, v)| (k.clone(), v.as_u64().unwrap_or(0)))
                .collect()
        })
        .unwrap_or_default()
}

/// `total` shared out by `weights`, each share rounded down and the remainder given to the
/// largest weights first, so the shares sum to `total` exactly.
#[must_use]
pub fn share(total: u64, weights: &BTreeMap<String, u64>) -> BTreeMap<String, u64> {
    let sum: u64 = weights.values().sum();
    if sum == 0 {
        return BTreeMap::new();
    }
    let mut out: BTreeMap<String, u64> = BTreeMap::new();
    let mut rest: Vec<(u128, &String)> = Vec::new();
    let mut given = 0;
    for (k, w) in weights {
        let exact = u128::from(total) * u128::from(*w);
        let floor = (exact / u128::from(sum)) as u64;
        given += floor;
        out.insert(k.clone(), floor);
        rest.push((exact % u128::from(sum), k));
    }
    rest.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    for (_, k) in rest.into_iter().take((total - given) as usize) {
        if let Some(v) = out.get_mut(k) {
            *v += 1;
        }
    }
    out
}

/// The setup backend of the team's chats (the blueprint's id).
const SETUP: &str = "setup";

/// The running totals of a chat when its setup gave its last answer; `null` when none did.
#[must_use]
pub fn setup_totals(rows: &[Value]) -> Value {
    rows.iter()
        .filter(|r| r["attributes"]["provider"] == SETUP)
        .max_by_key(|r| r["id"].as_i64().unwrap_or(0))
        .map(|r| r["attributes"]["totals"].clone())
        .unwrap_or_default()
}

/// The requests of a chat, oldest first: one per assistant row that carries `totals`, the answers
/// of its setup left out (fantastic#1474: a script wrote them, no model was asked). A
/// row whose totals count fewer requests than the one before (a chat that started its
/// count again) is a step from nothing.
#[must_use]
pub fn requests(rows: &[Value]) -> Vec<Request> {
    let mut ordered: Vec<&Value> = rows
        .iter()
        .filter(|r| r["attributes"]["totals"].is_object())
        .collect();
    ordered.sort_by_key(|r| r["id"].as_i64().unwrap_or(0));
    let mut out = Vec::new();
    let mut prev = json!({});
    for r in ordered {
        let a = &r["attributes"];
        let now = &a["totals"];
        if num(now, "requests") <= num(&prev, "requests") {
            prev = json!({});
        }
        let (was, is) = (bytes_of(&prev), bytes_of(now));
        let bytes: BTreeMap<String, u64> = is
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    v.saturating_sub(was.get(k).copied().unwrap_or(0)),
                )
            })
            .filter(|(_, v)| *v > 0)
            .collect();
        if a["provider"] == SETUP {
            prev = now.clone();
            continue;
        }
        let w = &a["window"];
        let (cache_read, cache_write) = (opt(w, "cache_read"), opt(w, "cache_write"));
        let prompt =
            opt(w, "prompt").map(|i| i + cache_read.unwrap_or(0) + cache_write.unwrap_or(0));
        let output = prompt.and(opt(&a["used"]["pass"]["pass"]["accepted"], "completion"));
        let tokens = prompt.map(|p| share(p, &bytes)).unwrap_or_default();
        out.push(Request {
            row: r["id"].as_i64().unwrap_or(0),
            prompt,
            output,
            cache_read,
            cache_write,
            bytes,
            tokens,
            folds: num(now, "folds").saturating_sub(num(&prev, "folds")),
            recalls: num(now, "recalls").saturating_sub(num(&prev, "recalls")),
            refolds: num(now, "refolds").saturating_sub(num(&prev, "refolds")),
        });
        prev = now.clone();
    }
    out
}

fn add_into(to: &mut BTreeMap<String, u64>, from: &BTreeMap<String, u64>) {
    for (k, v) in from {
        *to.entry(k.clone()).or_insert(0) += v;
    }
}

fn map_of(m: &BTreeMap<String, u64>) -> Value {
    Value::Object(
        m.iter()
            .map(|(k, v)| (k.clone(), json!(v)))
            .collect::<Map<_, _>>(),
    )
}

fn opt_sum(it: impl Iterator<Item = Option<u64>>) -> Option<u64> {
    it.fold(None, |acc, x| match (acc, x) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
    })
}

/// The ledger of a chat: `{requests: [...], total: {...}}`. A count the provider never gave
/// is `null`, never 0; `unmetered` counts the requests with no prompt tokens.
#[must_use]
pub fn ledger(rows: &[Value]) -> Value {
    let reqs = requests(rows);
    let mut bytes = BTreeMap::new();
    let mut tokens = BTreeMap::new();
    for r in &reqs {
        add_into(&mut bytes, &r.bytes);
        add_into(&mut tokens, &r.tokens);
    }
    let one = |r: &Request| {
        json!({
            "row": r.row, "prompt": r.prompt, "output": r.output,
            "cache_read": r.cache_read, "cache_write": r.cache_write,
            "bytes": map_of(&r.bytes), "tokens": map_of(&r.tokens),
            "folds": r.folds, "recalls": r.recalls, "refolds": r.refolds,
        })
    };
    json!({
        "requests": reqs.iter().map(one).collect::<Vec<_>>(),
        "total": {
            "requests": reqs.len(),
            "unmetered": reqs.iter().filter(|r| r.prompt.is_none()).count(),
            "prompt": opt_sum(reqs.iter().map(|r| r.prompt)),
            "output": opt_sum(reqs.iter().map(|r| r.output)),
            "cache_read": opt_sum(reqs.iter().map(|r| r.cache_read)),
            "cache_write": opt_sum(reqs.iter().map(|r| r.cache_write)),
            "bytes": map_of(&bytes),
            "tokens": map_of(&tokens),
            "folds": reqs.iter().map(|r| r.folds).sum::<u64>(),
            "recalls": reqs.iter().map(|r| r.recalls).sum::<u64>(),
            "refolds": reqs.iter().map(|r| r.refolds).sum::<u64>(),
        }
    })
}

/// The ledger's total in one line, for a run's report.
#[must_use]
pub fn report_line(ledger: &Value) -> String {
    let t = &ledger["total"];
    let parts = |k: &str| {
        t[k].as_object()
            .map(|m| {
                m.iter()
                    .map(|(p, n)| format!("{p} {n}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default()
    };
    let tokens = if t["prompt"].is_null() {
        "no token counts from the provider".to_string()
    } else {
        format!("tokens per part: {}", parts("tokens"))
    };
    format!(
        "ledger: {} requests ({} unmetered), {tokens}; bytes per part: {}; folds {}, recalls {}, refolds {}",
        t["requests"],
        t["unmetered"],
        parts("bytes"),
        t["folds"],
        t["recalls"],
        t["refolds"]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An assistant row as base stores it: `usage` names the counts (`input`, `output`,
    /// `cache_read`, `cache_write`); a row with no `input` has no `window`.
    fn row(id: i64, usage: Value, totals: Value) -> Value {
        let n = |k: &str| usage.get(k).cloned();
        let mut a = json!({"totals": totals, "used": {"pass": {"pass": {"accepted": {
            "prompt": n("input").unwrap_or(json!(0)), "completion": n("output").unwrap_or(json!(0)),
            "cache_read": n("cache_read").unwrap_or(json!(0)), "cache_write": n("cache_write").unwrap_or(json!(0))}}}}});
        if let Some(p) = n("input") {
            a["window"] = json!({"prompt": p});
            for k in ["cache_read", "cache_write"] {
                if let Some(v) = n(k) {
                    a["window"][k] = v;
                }
            }
        }
        json!({"id": id, "role": "assistant", "attributes": a})
    }

    fn rows() -> Vec<Value> {
        vec![
            json!({"id": 1, "role": "user", "attributes": {"ts": 1}}),
            row(
                2,
                json!({"input": 100, "output": 7, "cache_write": 50}),
                json!({"requests": 1, "bytes": {"system_text": 300, "row": 0, "new_input": 300}, "folds": 0, "recalls": 0, "refolds": 0}),
            ),
            json!({"id": 3, "role": "user", "attributes": {"ts": 2}}),
            row(
                4,
                json!({"input": 10, "output": 3, "cache_read": 140}),
                json!({"requests": 2, "bytes": {"system_text": 600, "row": 400, "new_input": 500}, "folds": 1, "recalls": 0, "refolds": 0}),
            ),
            row(
                6,
                json!({"input": 33, "output": 1}),
                json!({"requests": 3, "bytes": {"system_text": 900, "row": 500, "new_input": 600}, "folds": 1, "recalls": 2, "refolds": 1}),
            ),
        ]
    }

    #[test]
    fn shares_sum_to_the_total_exactly() {
        let w: BTreeMap<String, u64> = [("a".into(), 1), ("b".into(), 1), ("c".into(), 1)].into();
        let s = share(100, &w);
        assert_eq!(s.values().sum::<u64>(), 100);
        assert_eq!(s["a"], 34);
        assert!(share(5, &BTreeMap::new()).is_empty());
        let w: BTreeMap<String, u64> = [("x".into(), 3), ("y".into(), 1)].into();
        assert_eq!(share(8, &w), [("x".into(), 6), ("y".into(), 2)].into());
    }

    #[test]
    fn each_request_is_the_step_between_two_totals() {
        let r = requests(&rows());
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].row, 2);
        // the first request carries its totals whole; a part with no bytes is left out
        assert_eq!(
            r[0].bytes,
            [("new_input".into(), 300), ("system_text".into(), 300)].into()
        );
        assert_eq!(r[0].prompt, Some(150));
        assert_eq!(
            r[0].tokens,
            [("new_input".into(), 75), ("system_text".into(), 75)].into()
        );
        assert_eq!(
            r[1].bytes,
            [
                ("new_input".into(), 200),
                ("row".into(), 400),
                ("system_text".into(), 300)
            ]
            .into()
        );
        assert_eq!(r[1].prompt, Some(150));
        assert_eq!(r[1].tokens.values().sum::<u64>(), 150);
        assert_eq!((r[1].folds, r[1].recalls, r[1].refolds), (1, 0, 0));
        assert_eq!((r[2].folds, r[2].recalls, r[2].refolds), (0, 2, 1));
        assert_eq!(r[2].cache_read, None);
    }

    #[test]
    fn a_count_started_again_is_a_step_from_nothing() {
        let mut rs = rows();
        rs.push(row(8, json!({"input": 10}),
            json!({"requests": 1, "bytes": {"system_text": 40}, "folds": 0, "recalls": 0, "refolds": 0})));
        let r = requests(&rs);
        assert_eq!(r[3].bytes, [("system_text".into(), 40)].into());
        assert_eq!(r[3].tokens, [("system_text".into(), 10)].into());
    }

    #[test]
    fn the_total_sums_the_requests_and_never_makes_a_missing_count_zero() {
        let l = ledger(&rows());
        let t = &l["total"];
        assert_eq!(t["requests"], 3);
        assert_eq!(t["unmetered"], 0);
        assert_eq!(t["prompt"], 150 + 150 + 33);
        assert_eq!(t["cache_read"], 140);
        assert_eq!(t["cache_write"], 50);
        assert_eq!(
            t["bytes"],
            json!({"new_input": 600, "row": 500, "system_text": 900})
        );
        let tok: u64 = t["tokens"]
            .as_object()
            .unwrap()
            .values()
            .map(|v| v.as_u64().unwrap())
            .sum();
        assert_eq!(tok, 333);
        assert_eq!(
            (
                t["folds"].clone(),
                t["recalls"].clone(),
                t["refolds"].clone()
            ),
            (json!(1), json!(2), json!(1))
        );
        // a provider that gives no usage: the tokens are absent, not zero
        let bare = vec![row(
            2,
            json!({}),
            json!({"requests": 1, "bytes": {"row": 10}, "folds": 0, "recalls": 0, "refolds": 0}),
        )];
        let l = ledger(&bare);
        assert!(l["total"]["prompt"].is_null());
        assert!(l["total"]["cache_read"].is_null());
        assert!(
            l["total"]["output"].is_null(),
            "no window, no output either: {l}"
        );
        assert_eq!(l["total"]["unmetered"], 1);
        // what the chat's setup answered is no request
        let mut script = bare[0].clone();
        script["attributes"]["provider"] = json!("setup");
        assert_eq!(ledger(&[script.clone()])["total"]["requests"], 0);
        assert_eq!(setup_totals(&[script])["requests"], 1);
        assert!(report_line(&l).contains("no token counts from the provider"));
        assert!(report_line(&ledger(&rows())).contains("folds 1, recalls 2, refolds 1"));
    }

    #[test]
    fn rows_without_totals_make_no_request() {
        let l = ledger(&[
            json!({"id": 1, "role": "assistant"}),
            json!({"id": 2, "role": "user", "attributes": {"ts": 1}}),
        ]);
        assert_eq!(l["total"]["requests"], 0);
        assert!(l["requests"].as_array().unwrap().is_empty());
    }
}

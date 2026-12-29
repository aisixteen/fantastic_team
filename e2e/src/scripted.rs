//! THE `scripted` PLUG: a fake of Anthropic's Messages wire that plays a script, on base's
//! loopback transport ([`fantastic_e2e::mocks::httpd`]). Base's mocks answer one queue; the
//! team's scenarios need a script PER AGENT, so the plug is the team's own.
//!
//! `POST /v1/messages` answers as SSE (message_start, content_block_start, ping, text_delta
//! x2, content_block_stop, message_delta, message_stop). The team's anthropic backend sends no
//! `tools` array: a model calls a tool by writing a call in fantastic's JSON form in its text,
//! so a script turn is text, and a turn may list `calls` rendered into that form.
//!
//! A script is a list of turns: `{"text": "words"}`, or `{"calls": [{"target": "git", "type":
//! "worktree_add", "args": {...}}], "say": "words before the calls"}`. A `send` renders in
//! fantastic's JSON call form: `target` (and a call's `routing`, routing names only) in
//! `routing`, `type` and `args` beside it. Any turn may carry `"thinking"` (a
//! thinking block streams first) and `"delay"` seconds (the plug waits before it answers).
//!
//! LANES. A turn may carry `"lane": "w1"`: it belongs to the agent whose FIRST message holds the
//! marker `[lane:w1]`; turns with no `lane` are lane `main`. Each lane plays its own turns in
//! order. `"after": ["w1"]` holds the answer until those lanes have been served every turn.
//! A script with no `lane` anywhere is one ordered script.
//!
//! DIGEST TURNS. A turn may carry `"digest": "<text>"`: it is the lane's answer to the cadencer's
//! digest, played only for a digest whose text holds `<text>` (a driver replying to what the
//! digest shows). Any other request of the lane while that turn is next takes no turn (answered
//! with no call, outside the script); a digest with no such turn next is a notice, as before.
//!
//! MESSAGE TURNS. A turn may carry `"on_message": true`: it is played only for a pass that reads
//! a message (a person's, a peer's, a notice that takes a turn), never for a wake by the lane's
//! own calls' replies alone ([`arrived_only`]); such a wake while that turn is next takes no turn
//! (answered with no call, outside the script). A turn whose calls get several replies is woken once per
//! reply that lands after its pass ended, as many times as the timing makes: a script that plays
//! one turn per message stays in step however the replies land (team #506).
//!
//! CREATED IDS. `{{id:N}}` is the Nth distinct `"id": "…"` of the request's body (replies are JSON); `{{minted:N}}` the Nth
//! distinct minted id (`<handler>_<6+ hex>`); `{{parent}}` the agent that handed the lane its task
//! (the first `[from <id> · msg …]` head): a created worker reports to a minted parent. `"{{job}}"` the last `"job_id": N` of the
//! request's body (the job an exec `start` just answered). `{{name}}` placeholders are filled from the
//! variables; a name they do not hold stays as written, for [`Scripted::bind`].
//!
//! It records every request body and every `x-api-key`; a request past the end of the script
//! gets a 500.
//!
//! A REFUSED KEY. [`Scripted::accept_only`] names the one key the plug takes from then on: a
//! request carrying any other `x-api-key` is answered 401 `authentication_error`, as Messages
//! answers a revoked key, takes no turn and is recorded apart ([`Scripted::refused`]).
//!
//! TEAM NOTICES, REBUILDS, LATE WAKES, CHECK-INS are answered with no call (the agent's wait: it
//! ends its pass and a message wakes it; or a rebuild's word) OUTSIDE the script and counted,
//! so a script stays the test's own steps. The kernel's `[restart]` notice (the calls a kill
//! cut, team #450) is one of them: whether a kill cuts a call depends on where it lands.

use crate::Result;
use fantastic_e2e::mocks::httpd::{Conn, Handled, Request, Server};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, OnceLock};

/// The model the plug serves (what the lead's `model` field takes).
pub const MODEL: &str = "scripted-model";

/// fantastic's routing names, as `tool_parse::grammar::ROUTING` lists them.
pub const ROUTING: [&str; 8] = [
    "target_id",
    "to",
    "re",
    "reply_to",
    "title",
    "timeout",
    "retries",
    "id",
];

fn re(p: &'static str, cell: &'static OnceLock<Regex>) -> &'static Regex {
    cell.get_or_init(|| Regex::new(p).expect("a valid pattern"))
}

fn placeholder() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    re(r"\{\{(\w+)\}\}", &R)
}

fn ts_head() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    re(r"^\[\d{4}-\d\d-\d\d \d\d:\d\d [+-]\d\d:\d\d\]\n", &R)
}

fn digest_load() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    re(r"(^|\n)load: busy \d+ idle \d+", &R)
}

/// An answer with no call: it ends the agent's pass.
pub const DONE: &str = "finished";

/// One call in fantastic's JSON call form: `{"name":…,"arguments":…}`. A `send` carries
/// `routing` (`target` plus a call's routing names) and, beside it, `type` and `args`; any
/// other call its `args` as its arguments.
///
/// # Errors
/// A routing entry that is not a routing name; an argument named `routing`.
pub fn render_call(c: &Value) -> Result<String> {
    let name = c["name"].as_str().unwrap_or("send");
    let args = c["args"].as_object().cloned().unwrap_or_default();
    if name != "send" {
        return Ok(json!({"name": name, "arguments": args}).to_string());
    }
    let extra = c["routing"].as_object().cloned().unwrap_or_default();
    let wrong: Vec<&String> = extra
        .keys()
        .filter(|k| !ROUTING.contains(&k.as_str()))
        .collect();
    if !wrong.is_empty() {
        return Err(format!(
            "not routing names: {wrong:?} (the routing names are {})",
            ROUTING.join(", ")
        )
        .into());
    }
    let mut routing = serde_json::Map::new();
    if let Some(t) = c["target"].as_str() {
        routing.insert("target_id".into(), json!(t));
    }
    routing.extend(extra);
    let mut arguments = serde_json::Map::new();
    arguments.insert("routing".into(), Value::Object(routing));
    if let Some(t) = c["type"].as_str() {
        arguments.insert("type".into(), json!(t));
    }
    if args.contains_key("routing") {
        return Err("an argument cannot be named `routing`: the call's own stands there".into());
    }
    arguments.extend(args);
    Ok(json!({"name": "send", "arguments": arguments}).to_string())
}

/// A turn as the model's text.
///
/// # Errors
/// A call that does not render.
pub fn render_turn(turn: &Value) -> Result<String> {
    if let Some(t) = turn.get("text") {
        return Ok(t.as_str().unwrap_or_default().to_string());
    }
    let mut out = Vec::new();
    if let Some(s) = turn["say"].as_str().filter(|s| !s.is_empty()) {
        out.push(s.to_string());
    }
    for c in turn["calls"].as_array().cloned().unwrap_or_default() {
        out.push(render_call(&c)?);
    }
    Ok(out.join("\n"))
}

/// `{{name}}` → `variables[name]`; a name not there stays as written.
#[must_use]
pub fn fill(v: &Value, vars: &Map<String, Value>) -> Value {
    match v {
        // a string that is only `{{name}}` takes a map or list variable whole (an agent's `can`)
        Value::String(s)
            if placeholder()
                .find(s)
                .is_some_and(|m| m.range() == (0..s.len()))
                && vars
                    .get(&s[2..s.len() - 2])
                    .is_some_and(|x| x.is_object() || x.is_array()) =>
        {
            vars[&s[2..s.len() - 2]].clone()
        }
        Value::String(s) => Value::String(
            placeholder()
                .replace_all(s, |c: &regex::Captures<'_>| match vars.get(&c[1]) {
                    Some(Value::String(x)) => x.clone(),
                    Some(other) => other.to_string(),
                    None => c[0].to_string(),
                })
                .into_owned(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(|x| fill(x, vars)).collect()),
        Value::Object(m) => {
            Value::Object(m.iter().map(|(k, x)| (k.clone(), fill(x, vars))).collect())
        }
        other => other.clone(),
    }
}

fn sse(kind: &str, mut body: Map<String, Value>) -> String {
    let mut m = Map::new();
    m.insert("type".into(), json!(kind));
    m.append(&mut body);
    format!("event: {kind}\ndata: {}\n\n", Value::Object(m))
}

fn obj(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

/// The SSE frames of one answer (a thinking block first when there is one).
#[must_use]
pub fn stream_frames(text: &str, model: &str, thinking: Option<&str>) -> String {
    start_frame(model) + &answer_frames(text, thinking)
}

/// The frame a stream opens with (`message_start`).
#[must_use]
pub fn start_frame(model: &str) -> String {
    sse(
        "message_start",
        obj(json!({"message": {
        "id": format!("msg_{}", fantastic_e2e::fixtures::token_hex(12)), "type": "message", "role": "assistant",
        "content": [], "model": model, "stop_reason": null, "stop_sequence": null,
        "usage": {"input_tokens": 10, "output_tokens": 1}}})),
    )
}

/// The `ping` frame the Messages wire sends while a model has nothing new to say.
#[must_use]
pub fn ping_frame() -> String {
    sse("ping", Map::new())
}

/// The frames after `message_start`: the blocks, `message_delta`, `message_stop`.
#[must_use]
pub fn answer_frames(text: &str, thinking: Option<&str>) -> String {
    let mut out = String::new();
    let mut at = 0;
    if let Some(th) = thinking.filter(|t| !t.is_empty()) {
        out += &sse(
            "content_block_start",
            obj(json!({"index": 0, "content_block": {"type": "thinking", "thinking": ""}})),
        );
        for p in fantastic_e2e::mocks::halves(th) {
            out += &sse(
                "content_block_delta",
                obj(json!({"index": 0, "delta": {"type": "thinking_delta", "thinking": p}})),
            );
        }
        out += &sse("content_block_stop", obj(json!({"index": 0})));
        at = 1;
    }
    out += &sse(
        "content_block_start",
        obj(json!({"index": at, "content_block": {"type": "text", "text": ""}})),
    );
    out += &sse("ping", Map::new());
    for p in fantastic_e2e::mocks::halves(text) {
        out += &sse(
            "content_block_delta",
            obj(json!({"index": at, "delta": {"type": "text_delta", "text": p}})),
        );
    }
    out += &sse("content_block_stop", obj(json!({"index": at})));
    out += &sse(
        "message_delta",
        obj(
            json!({"delta": {"stop_reason": "end_turn", "stop_sequence": null},
                                              "usage": {"output_tokens": (text.chars().count() / 4).max(1)}}),
        ),
    );
    out += &sse("message_stop", Map::new());
    out
}

/// The text a stream carries (what a plain client decodes).
#[must_use]
pub fn parse_stream(raw: &str) -> String {
    let mut text = String::new();
    for block in raw.split("\n\n") {
        for line in block.lines() {
            if let Some(d) = line.strip_prefix("data: ") {
                if let Ok(v) = serde_json::from_str::<Value>(d) {
                    if v["type"] == "content_block_delta" {
                        text.push_str(v["delta"]["text"].as_str().unwrap_or(""));
                    }
                }
            }
        }
    }
    text
}

// ---- reading a request the way the scripted plug does --------------------------------

const NOTICE_HEADS: [&str; 9] = [
    "[from cadencer]",
    "[team] The team of",
    "Members:",
    "- `",
    "[await: nothing to wait for]",
    "[recall ",
    "heartbeat: ",
    // the kernel's own notice to an agent whose calls a kill cut (base #726): whether a kill
    // cuts a call depends on where it lands, so a script never holds a turn for it
    "[restart]",
    // fantastic's note of a pass that failed (a refused key): the next message carries it
    "[pass failed]",
];

/// A tick of a lead's own scheduler: `[from <scheduler> …] [check-in <name>] …`.
#[must_use]
pub fn is_check_in(block: &str) -> bool {
    block.starts_with("[check-in")
        || (block.starts_with("[from ") && crate::cut(block, 300).contains("[check-in"))
}

/// A team notice, a check-in, fantastic's await note or the cadencer's digest.
#[must_use]
pub fn is_notice(block: &str) -> bool {
    NOTICE_HEADS.iter().any(|h| block.starts_with(h))
        || is_check_in(block)
        || digest_load().is_match(block)
}

/// Does the newest message of this request hold a cadencer digest whose text holds `want`?
#[must_use]
pub fn digest_holds(raw: &str, want: &str) -> bool {
    let Some((_, msgs)) = messages(raw) else {
        return false;
    };
    msgs.last().is_some_and(|last| {
        last["role"] == "user"
            && blocks(last)
                .iter()
                .any(|b| digest_load().is_match(b) && b.contains(want))
    })
}

/// The blocks of a message, each read past the local-time head a message opens with.
#[must_use]
pub fn blocks(msg: &Value) -> Vec<String> {
    let text = match &msg["content"] {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter(|b| b.is_object())
            .map(|b| b["text"].as_str().unwrap_or("").to_string())
            .collect::<Vec<_>>()
            .join("\n\n"),
        _ => String::new(),
    };
    text.split("\n\n")
        .map(|x| ts_head().replace(x.trim(), "").trim().to_string())
        .filter(|b| !b.is_empty())
        .collect()
}

/// The newest message of a request body, as text ("" for a body that does not read): what this
/// pass answers, apart from the conversation above it.
#[must_use]
pub fn newest(raw: &str) -> String {
    let last = messages(raw)
        .and_then(|(_, msgs)| msgs.last().cloned())
        .unwrap_or_default();
    match &last["content"] {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n\n"),
        _ => String::new(),
    }
}

/// The blocks of a message that are not notices.
#[must_use]
pub fn own_blocks(msg: &Value) -> Vec<String> {
    blocks(msg).into_iter().filter(|b| !is_notice(b)).collect()
}

fn messages(raw: &str) -> Option<(Value, Vec<Value>)> {
    let body: Value = serde_json::from_str(raw).ok()?;
    let msgs = body["messages"]
        .as_array()?
        .iter()
        .filter(|m| m["role"] != "system")
        .cloned()
        .collect();
    Some((body, msgs))
}

/// The request body with the calls and the replies of a run in our `xml` form written in our JSON
/// one, so what reads a request reads one form. A form that marks no types gives a number, a yes
/// or a no as its text: it is read as what it looks like. A body in JSON is untouched.
#[must_use]
pub fn as_json(raw: &str, form: Option<&str>) -> String {
    let Some(dialect) = form
        .filter(|f| *f == "xml")
        .map(|f| fantastic_ai::dialect::for_model(MODEL, Some(f)))
    else {
        return raw.to_string();
    };
    let Ok(mut body) = serde_json::from_str::<Value>(raw) else {
        return raw.to_string();
    };
    for m in body["messages"].as_array_mut().into_iter().flatten() {
        let mine = m["role"] == "assistant";
        let write = |t: &str| {
            if mine {
                calls_as_json(dialect, t)
            } else {
                replies_as_json(dialect, t)
            }
        };
        match &mut m["content"] {
            Value::String(s) => *s = write(s),
            Value::Array(a) => {
                for b in a {
                    if let Some(t) = b["text"].as_str().map(&write) {
                        b["text"] = json!(t);
                    }
                }
            }
            _ => {}
        }
    }
    body.to_string()
}

/// An answer with each of its calls in our JSON form.
fn calls_as_json(d: &fantastic_ai::dialect::Dialect, text: &str) -> String {
    use fantastic_ai::dialect::What;
    d.read(text)
        .into_iter()
        .map(|p| match p.what {
            What::Calls(calls) => calls
                .iter()
                .map(|c| json!({"name": c.name, "arguments": typed(&c.arguments)}).to_string())
                .collect::<Vec<_>>()
                .join("\n"),
            _ => text[p.start..p.end].to_string(),
        })
        .collect()
}

/// A message with the body of each reply in it (what stands under a `[…]` line, or after
/// a `[…]` head on its own line) as JSON.
fn replies_as_json(d: &fantastic_ai::dialect::Dialect, text: &str) -> String {
    static HEAD: OnceLock<Regex> = OnceLock::new();
    static NEXT: OnceLock<Regex> = OnceLock::new();
    let head = HEAD.get_or_init(|| {
        let opens = regex::escape(d.grammar.argument_open());
        Regex::new(&format!(
            r"(?m)^\[[^\n]*\](?: |\n(?:\[[^\n]*\]\n)?)({opens})"
        ))
        .expect("a valid pattern")
    });
    let next = re(r"\n+\[(?:reply to|from|bundles create) ", &NEXT);
    let (mut out, mut at) = (String::with_capacity(text.len()), 0);
    while let Some(c) = head.captures_at(text, at) {
        let start = c.get(1).expect("the body's start").start();
        let end = next.find_at(text, start).map_or(text.len(), |m| m.start());
        out.push_str(&text[at..start]);
        match d.value_in(&text[start..end]) {
            Some(v) => out.push_str(&typed(&Value::Object(v)).to_string()),
            None => out.push_str(&text[start..end]),
        }
        at = end;
    }
    out.push_str(&text[at..]);
    out
}

/// `v` with every text that is a number, `true` or `false` as that value.
fn typed(v: &Value) -> Value {
    match v {
        Value::String(s) => match serde_json::from_str::<Value>(s) {
            Ok(n) if (n.is_number() || n.is_boolean()) && n.to_string() == *s => n,
            _ => v.clone(),
        },
        Value::Array(a) => a.iter().map(typed).collect(),
        Value::Object(m) => m.iter().map(|(k, v)| (k.clone(), typed(v))).collect(),
        other => other.clone(),
    }
}

/// Does this request's conversation hold a scheduler's check-in?
#[must_use]
pub fn check_in(raw: &str) -> bool {
    let Ok(body) = serde_json::from_str::<Value>(raw) else {
        return false;
    };
    body["messages"].as_array().is_some_and(|ms| {
        ms.iter()
            .any(|m| m["role"] == "user" && blocks(m).iter().any(|b| is_check_in(b)))
    })
}

/// Is the newest message of this request team notices (and await notes) only?
#[must_use]
pub fn notice_only(raw: &str) -> bool {
    let Some((_, msgs)) = messages(raw) else {
        return false;
    };
    let Some(last) = msgs.last() else {
        return false;
    };
    if last["role"] != "user"
        || last["content"].is_null()
        || last["content"] == ""
        || last["content"] == json!([])
    {
        return false;
    }
    let own = own_blocks(last);
    let Some(final_own) = own.last() else {
        return true;
    };
    // a cleared chat opens with the clear's line: with notices alone beside it, it is a notice
    if own.len() == 1 && final_own.starts_with("[cleared ") && blocks(last).len() > 1 {
        return true;
    }
    static R: OnceLock<Regex> = OnceLock::new();
    let arrived = re(r"^\[(\d+) message\(s\) arrived while you were working", &R);
    let Some(caps) = arrived.captures(final_own) else {
        return false;
    };
    if own.len() > 1 {
        return false;
    }
    let n: usize = caps[1].parse().unwrap_or(0);
    let mut bl: Vec<String> = Vec::new();
    for m in &msgs[..msgs.len() - 1] {
        if m["role"] == "user" {
            bl.extend(blocks(m));
        }
    }
    let above = blocks(last);
    let idx = above
        .iter()
        .position(|b| b == final_own)
        .unwrap_or(above.len());
    bl.extend(above[..idx].iter().cloned());
    // a reply that arrived (to a call of the agent's own) is a message too, never a notice
    let heads: Vec<&String> = bl
        .iter()
        .filter(|b| {
            b.starts_with("[from ")
                || b.starts_with("[team] The team of")
                || b.starts_with("[reply to ")
        })
        .collect();
    let came: Vec<&String> = if n == 0 {
        heads
    } else {
        heads[heads.len().saturating_sub(n)..].to_vec()
    };
    !came.is_empty() && came.iter().all(|b| is_notice(b))
}

/// Is this the kernel asking the model to rebuild an agent's working context?
#[must_use]
pub fn rebuild(raw: &str) -> bool {
    let Some((_, msgs)) = messages(raw) else {
        return false;
    };
    let Some(first) = msgs.first() else {
        return false;
    };
    let text = match &first["content"] {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter(|b| b.is_object())
            .map(|b| b["text"].as_str().unwrap_or("").to_string())
            .collect(),
        _ => String::new(),
    };
    msgs.len() == 1
        && ts_head()
            .replace(&text, "")
            .starts_with("You are rebuilding your own working context.")
}

/// Is the newest message of this request the reply to a `send`?
#[must_use]
pub fn parent_answer(raw: &str) -> bool {
    let Some((_, msgs)) = messages(raw) else {
        return false;
    };
    let Some(last) = msgs.last() else {
        return false;
    };
    let first = own_blocks(last).into_iter().next().unwrap_or_default();
    static R: OnceLock<Regex> = OnceLock::new();
    last["role"] == "user" && re(r"^\[reply to \d+ · \w+ send ", &R).is_match(&first)
}

/// Is the newest message of this request only the kernel's wake line (`[N message(s) arrived
/// while you were working …]`) and the replies to the agent's own calls (`[reply to N · <agent>
/// <verb> …]`: a `send`'s ack, a `run`'s output, a `delete_agent`'s answer)? A finished lane's
/// agent woken so (the ack of its last report, the output of a run it already moved past, the
/// answer to its last clean-up, arriving late) is no turn of the script.
#[must_use]
pub fn arrived_only(raw: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    let send_ack = re(r"^\[reply to \d+ · \w+ \w+ ", &R);
    let Some((_, msgs)) = messages(raw) else {
        return false;
    };
    let Some(last) = msgs.last() else {
        return false;
    };
    let own = own_blocks(last);
    !own.is_empty()
        && own.iter().all(|b| {
            (b.starts_with('[') && b.contains("message(s) arrived while you were working"))
                || send_ack.is_match(b)
        })
}

/// Does the agent wait on a create? The registry answers `create` at once (`status: running`)
/// and its end reaches the asker later as a message (`[bundles create done|error] …`): a
/// conversation holding more running acks than ends waits for an end, so the wake of an ack is
/// no turn of the script, and the turn after a create plays once every end is in. A message can
/// also wake the agent before the ack itself is in ([`create_unanswered`]): it waits then too.
#[must_use]
pub fn create_pending(raw: &str) -> bool {
    static ACK: OnceLock<Regex> = OnceLock::new();
    static END: OnceLock<Regex> = OnceLock::new();
    let Some((_, msgs)) = messages(raw) else {
        return false;
    };
    if create_unanswered(&msgs) {
        return true;
    }
    let text: String = msgs
        .iter()
        .filter(|m| m["role"] == "user")
        .flat_map(blocks)
        .collect::<Vec<_>>()
        .join("\n\n");
    // each ack head, read up to the next reply head: a `running` there is an ack
    let running = Regex::new(r#""status":\s*"running""#).expect("a valid pattern");
    let acks = re(r"\[reply to \d+ · bundles create[^\]]*\]", &ACK)
        .find_iter(&text)
        .filter(|m| {
            let rest = &text[m.end()..];
            let body = rest.find("[reply to ").map_or(rest, |i| &rest[..i]);
            running.is_match(body)
        })
        .count();
    let ends = re(r"\[bundles create (?:done|error)\]", &END)
        .find_iter(&text)
        .count();
    acks > ends
}

/// Does the newest message of the agent that calls `create` still miss a reply to such a call? A
/// digest that lands between the call and its ack wakes the agent with neither ack nor end in the
/// conversation. A `[restart]` after the call ends the wait: the kill may have cut it.
fn create_unanswered(msgs: &[Value]) -> bool {
    static CALL: OnceLock<Regex> = OnceLock::new();
    static REPLY: OnceLock<Regex> = OnceLock::new();
    let call = re(
        r#""target_id":\s*"bundles"[^{}]*\},\s*"type":\s*"create""#,
        &CALL,
    );
    let calls = |m: &Value| {
        blocks(m)
            .iter()
            .map(|b| call.find_iter(b).count())
            .sum::<usize>()
    };
    let Some(at) = msgs
        .iter()
        .rposition(|m| m["role"] == "assistant" && calls(m) > 0)
    else {
        return false;
    };
    let after: Vec<String> = msgs[at + 1..]
        .iter()
        .filter(|m| m["role"] == "user")
        .flat_map(blocks)
        .collect();
    let reply = re(r"^\[reply to \d+ · bundles create", &REPLY);
    calls(&msgs[at]) > after.iter().filter(|b| reply.is_match(b)).count()
        && !after.iter().any(|b| b.starts_with("[restart]"))
}

/// Fill `{{id:N}}` and `{{minted:N}}` from the request body.
#[must_use]
pub fn resolve_ids(text: &str, raw: &str) -> String {
    if !text.contains("{{id:")
        && !text.contains("{{minted:")
        && !text.contains("{{parent}}")
        && !text.contains("{{job}}")
    {
        return text.to_string();
    }
    static ID: OnceLock<Regex> = OnceLock::new();
    static MINTED: OnceLock<Regex> = OnceLock::new();
    static PID: OnceLock<Regex> = OnceLock::new();
    static PMINT: OnceLock<Regex> = OnceLock::new();
    // distinct: a create's ack and its end both name the child
    let mut found: Vec<String> = Vec::new();
    for c in re(r#"\\?"id\\?":\s*\\?"(\w+)"#, &ID).captures_iter(raw) {
        if !found.contains(&c[1].to_string()) {
            found.push(c[1].to_string());
        }
    }
    let mut minted: Vec<String> = Vec::new();
    for c in re(r#"\\?"id\\?":\s*\\?"(\w+_[0-9a-f]{6,})"#, &MINTED).captures_iter(raw) {
        if !minted.contains(&c[1].to_string()) {
            minted.push(c[1].to_string());
        }
    }
    let pick = |among: &Vec<String>, c: &regex::Captures<'_>| -> String {
        let n: usize = c[1].parse().unwrap_or(0);
        if n > 0 && n <= among.len() {
            among[n - 1].clone()
        } else {
            c[0].to_string()
        }
    };
    let text = if text.contains("{{parent}}") {
        static FROM: OnceLock<Regex> = OnceLock::new();
        match re(r"\[from (\w+) · msg ", &FROM).captures(raw) {
            Some(c) => text.replace("{{parent}}", &c[1]),
            None => text.to_string(),
        }
    } else {
        text.to_string()
    };
    let text = if text.contains("{{job}}") {
        static JOB: OnceLock<Regex> = OnceLock::new();
        match re(r#"\\?"job_id\\?":\s*(\d+)"#, &JOB)
            .captures_iter(raw)
            .last()
        {
            // a job id is a number: `"{{job}}"` in the script becomes the bare number
            Some(c) => text.replace("\"{{job}}\"", &c[1]).replace("{{job}}", &c[1]),
            None => text,
        }
    } else {
        text
    };
    let text = text.as_str();
    let t = re(r"\{\{id:(\d+)\}\}", &PID)
        .replace_all(text, |c: &regex::Captures<'_>| pick(&found, c))
        .into_owned();
    re(r"\{\{minted:(\d+)\}\}", &PMINT)
        .replace_all(&t, |c: &regex::Captures<'_>| pick(&minted, c))
        .into_owned()
}

// ---- the plug ----------------------------------------------------------------------------

#[derive(Default)]
struct State {
    script: Vec<Value>,
    variables: Map<String, Value>,
    turns: Vec<String>,
    thinking: Vec<Option<String>>,
    delays: Vec<f64>,
    laned: bool,
    lanes: Vec<String>,
    after: Vec<Vec<String>>,
    /// Per turn: the text a digest must hold to be served it (a digest turn), or none.
    digests: Vec<Option<String>>,
    /// Per turn: played only for a pass that reads a message, not its own calls' replies alone.
    on_message: Vec<bool>,
    cursor: HashMap<String, usize>,
    request_lanes: Vec<String>,
    times: Vec<f64>,
    requests: Vec<Value>,
    raw_bodies: Vec<String>,
    keys: Vec<Option<String>>,
    served: usize,
    /// Requests the plug took and has not answered yet (script turns and notices alike).
    in_flight: usize,
    notice_turns: usize,
    notice_bodies: Vec<String>,
    outside: Vec<(String, String)>,
    rebuild_turns: usize,
    check_in_turns: usize,
    check_in_lanes: BTreeSet<String>,
    overrun: usize,
    late_turns: usize,
    /// [`DONE`] as the run model reads it: the answer to a notice or a late wake
    done: String,
    /// The one key the plug takes ([`Scripted::accept_only`]); `None`: any key.
    accept: Option<String>,
    /// The bodies of the requests refused for their key, in order.
    refused: Vec<String>,
    agent_lanes: HashMap<String, String>,
}

impl State {
    fn render(&mut self) -> Result<()> {
        let filled: Vec<Value> = self
            .script
            .iter()
            .map(|t| fill(t, &self.variables))
            .collect();
        // the turns in the run model's own call form (base's dialect for FANTASTIC_AI_MODEL and
        // CALL_FORM), as a real model writes them: a scripted run on a dialect other than ours
        let model = crate::env("FANTASTIC_AI_MODEL").unwrap_or_else(|| MODEL.to_string());
        let form = crate::env("CALL_FORM");
        let dialect = fantastic_ai::dialect::for_model(&model, form.as_deref());
        self.turns = filled
            .iter()
            .map(|t| render_turn(t).and_then(|text| dialect.render_text(&text).map_err(Into::into)))
            .collect::<Result<_>>()?;
        self.done = dialect.render_text(DONE)?;
        self.thinking = filled
            .iter()
            .map(|t| t["thinking"].as_str().map(str::to_string))
            .collect();
        Ok(())
    }

    fn lane_turns(&self, lane: &str) -> Vec<usize> {
        self.lanes
            .iter()
            .enumerate()
            .filter(|(_, l)| *l == lane)
            .map(|(i, _)| i)
            .collect()
    }

    fn lane_done(&self, lane: &str) -> bool {
        self.cursor.get(lane).copied().unwrap_or(0) >= self.lane_turns(lane).len()
    }

    fn next_index(&self, lane: &str) -> Option<usize> {
        if !self.laned {
            return (self.served < self.turns.len()).then_some(self.served);
        }
        let mine = self.lane_turns(lane);
        let at = self.cursor.get(lane).copied().unwrap_or(0);
        mine.get(at).copied()
    }

    fn lane_of(&mut self, raw: &str) -> String {
        if !self.laned {
            return "main".into();
        }
        let Some((body, msgs)) = messages(raw) else {
            return "main".into();
        };
        static WHO: OnceLock<Regex> = OnceLock::new();
        static LANE: OnceLock<Regex> = OnceLock::new();
        let who = blocks(&json!({"content": body["system"]}))
            .iter()
            .find_map(|s| re(r"You are `(\w+)`", &WHO).captures(s))
            .map(|c| c[1].to_string());
        let mut lane: Option<String> = None;
        for m in msgs.iter().filter(|m| m["role"] == "user") {
            // the kernel's "N message(s) arrived while you were working" note names no lane:
            // an agent whose history opens with notices and that note (a laid agent woken by
            // its boot notices) is laned by its first own message after it
            let own: Vec<String> = own_blocks(m)
                .into_iter()
                .filter(|b| {
                    !(b.starts_with('[') && b.contains("message(s) arrived while you were working"))
                })
                .collect();
            if !own.is_empty() {
                lane = re(r"\[lane:(\w+)\]", &LANE)
                    .captures(&own.join("\n\n"))
                    .map(|c| c[1].to_string());
                break;
            }
        }
        if let (Some(l), Some(w)) = (&lane, &who) {
            self.agent_lanes
                .entry(w.clone())
                .or_insert_with(|| l.clone());
        }
        match (lane, who) {
            (Some(l), _) => l,
            (None, Some(w)) => self
                .agent_lanes
                .get(&w)
                .cloned()
                .unwrap_or_else(|| "main".into()),
            (None, None) => "main".into(),
        }
    }
}

/// A script turn picked for a request, not yet answered.
struct Turn {
    after: Vec<String>,
    delay: f64,
    text: String,
    thinking: Option<String>,
}

/// What answers a recorded request.
enum Taken {
    /// Answered at once: a text (a notice's answer with no call, a rebuild's word, …), or `None` past the
    /// script's end.
    Answer(Option<(String, Option<String>)>),
    /// The lane's turn.
    Turn(Turn),
}

/// A running scripted plug.
pub struct Scripted {
    st: Mutex<State>,
    /// THE PLUG'S EVENTS: woken at every request it records and every reply it sends; what a
    /// wait on the plug ([`Scripted::until`]) re-reads its condition on.
    changed: tokio::sync::Notify,
    server: Mutex<Option<Server>>,
    port: u16,
}

impl Scripted {
    /// The plug of `script` (filled from `vars`, unknown names left open), serving on a free port.
    ///
    /// # Errors
    /// A script that does not render, or no port.
    pub async fn start(script: Vec<Value>, vars: Map<String, Value>) -> Result<Arc<Self>> {
        let filled: Vec<Value> = script.iter().map(|t| fill(t, &vars)).collect();
        let mut st = State {
            delays: script
                .iter()
                .map(|t| t["delay"].as_f64().unwrap_or(0.0))
                .collect(),
            laned: filled.iter().any(|t| t.get("lane").is_some()),
            lanes: filled
                .iter()
                .map(|t| t["lane"].as_str().unwrap_or("main").to_string())
                .collect(),
            after: filled
                .iter()
                .map(|t| {
                    t["after"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default()
                })
                .collect(),
            digests: filled
                .iter()
                .map(|t| t["digest"].as_str().map(str::to_string))
                .collect(),
            on_message: filled
                .iter()
                .map(|t| t["on_message"].as_bool() == Some(true))
                .collect(),
            script,
            variables: vars,
            ..State::default()
        };
        st.render()?;
        let cell: Arc<OnceLock<Arc<Self>>> = Arc::new(OnceLock::new());
        let c2 = cell.clone();
        let server = Server::start(None, move |req: Request, conn: Conn| -> Handled {
            let me = c2.get().cloned();
            Box::pin(async move {
                if let Some(me) = me {
                    me.handle(req, conn).await;
                }
            })
        })
        .await?;
        let port = server.port;
        let me = Arc::new(Self {
            st: Mutex::new(st),
            changed: tokio::sync::Notify::new(),
            server: Mutex::new(Some(server)),
            port,
        });
        let _ = cell.set(me.clone());
        Ok(me)
    }

    /// The plug of `<test dir>/script.json`.
    ///
    /// # Errors
    /// No script, or one that does not render.
    pub async fn load(path: &std::path::Path, vars: Map<String, Value>) -> Result<Arc<Self>> {
        let script: Vec<Value> = serde_json::from_str(
            &std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?,
        )?;
        Self::start(script, vars).await
    }

    fn st(&self) -> std::sync::MutexGuard<'_, State> {
        self.st.lock().expect("scripted state")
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

    /// The Messages endpoint.
    #[must_use]
    pub fn endpoint(&self) -> String {
        format!("{}/v1/messages", self.url())
    }

    /// Stop serving.
    pub fn stop(&self) {
        if let Some(s) = self.server.lock().expect("server").take() {
            s.stop();
        }
    }

    /// Fill the placeholders left open at load; turns not served yet are rendered again.
    /// A name still open after it is an error, but for the names in `keep`.
    ///
    /// # Errors
    /// A placeholder with no value.
    pub fn bind(&self, keep: &[&str], vars: Map<String, Value>) -> Result<()> {
        let mut st = self.st();
        for (k, v) in vars {
            st.variables.insert(k, v);
        }
        st.render()?;
        let mut left: BTreeSet<String> = BTreeSet::new();
        for t in &st.turns {
            for c in placeholder().captures_iter(t) {
                // `{{parent}}` is filled at play, like `{{id:N}}` and `{{minted:N}}`
                if !keep.contains(&&c[1]) && &c[1] != "parent" && &c[1] != "job" {
                    left.insert(c[1].to_string());
                }
            }
        }
        if !left.is_empty() {
            return Err(format!("scripted model: placeholders with no value: {left:?}").into());
        }
        Ok(())
    }

    // ---- what a probe reads ----

    /// The script as loaded (unfilled).
    #[must_use]
    pub fn script(&self) -> Vec<Value> {
        self.st().script.clone()
    }
    /// The rendered turns.
    #[must_use]
    pub fn turns(&self) -> Vec<String> {
        self.st().turns.clone()
    }
    /// How many turns the script has.
    #[must_use]
    pub fn turn_count(&self) -> usize {
        self.st().turns.len()
    }
    /// Requests served from the script (an overrun counted).
    #[must_use]
    pub fn served(&self) -> usize {
        self.st().served
    }
    /// Requests past the script's end.
    #[must_use]
    pub fn overrun(&self) -> usize {
        self.st().overrun
    }
    /// Every turn served, none past the end.
    #[must_use]
    pub fn consumed(&self) -> bool {
        let s = self.st();
        s.served == s.turns.len() && s.overrun == 0
    }
    /// A request went past the end.
    #[must_use]
    pub fn errored(&self) -> bool {
        self.st().overrun > 0
    }
    /// The script's request bodies, in order.
    #[must_use]
    pub fn raw_bodies(&self) -> Vec<String> {
        self.st().raw_bodies.clone()
    }
    /// The parsed bodies.
    #[must_use]
    pub fn requests(&self) -> Vec<Value> {
        self.st().requests.clone()
    }
    /// The lane of each script request.
    #[must_use]
    pub fn request_lanes(&self) -> Vec<String> {
        self.st().request_lanes.clone()
    }
    /// When each script request came (seconds since the epoch).
    #[must_use]
    pub fn times(&self) -> Vec<f64> {
        self.st().times.clone()
    }
    /// The `x-api-key` of each script request.
    #[must_use]
    pub fn keys(&self) -> Vec<Option<String>> {
        self.st().keys.clone()
    }
    /// From now on take only `key` (`None`: any key again): a request with another `x-api-key`
    /// is refused 401, takes no turn and is recorded in [`Scripted::refused`].
    pub fn accept_only(&self, key: Option<&str>) {
        self.st().accept = key.map(str::to_string);
        self.event();
    }
    /// The bodies of the requests refused for their key, in order.
    #[must_use]
    pub fn refused(&self) -> Vec<String> {
        self.st().refused.clone()
    }
    /// Whether a request carrying `key` is refused; a refused one is recorded.
    fn refuses(&self, raw: &str, key: Option<&str>) -> bool {
        let mut st = self.st();
        let refused = st.accept.as_deref().is_some_and(|want| key != Some(want));
        if refused {
            st.refused.push(raw.to_string());
        }
        refused
    }
    /// The notices answered outside the script.
    #[must_use]
    pub fn notice_bodies(&self) -> Vec<String> {
        self.st().notice_bodies.clone()
    }
    /// Every request answered outside the script: (notice | rebuild | late, body).
    #[must_use]
    pub fn outside(&self) -> Vec<(String, String)> {
        self.st().outside.clone()
    }
    /// Every request that a message woke: the script's, then the notices and the late wakes. A
    /// notice that lands in one pass with a call's reply is a late wake, not a notice.
    #[must_use]
    pub fn woken_bodies(&self) -> Vec<String> {
        let st = self.st();
        let outside = st
            .outside
            .iter()
            .filter(|(k, _)| k == "notice" || k == "late");
        let outside = outside.map(|(_, b)| b);
        st.raw_bodies.iter().chain(outside).cloned().collect()
    }
    /// The lanes whose conversation held a check-in.
    #[must_use]
    pub fn check_in_lanes(&self) -> BTreeSet<String> {
        self.st().check_in_lanes.clone()
    }
    /// Requests whose conversation held a check-in.
    #[must_use]
    pub fn check_in_turns(&self) -> usize {
        self.st().check_in_turns
    }
    /// Turns served per lane.
    #[must_use]
    pub fn cursor(&self) -> HashMap<String, usize> {
        self.st().cursor.clone()
    }
    /// Requests taken and not answered yet.
    #[must_use]
    pub fn in_flight(&self) -> usize {
        self.st().in_flight
    }

    /// Wait until `cond` holds of the plug. It is read now and again at each of the plug's
    /// events (a request recorded, a reply sent), never on a clock; `ceiling` seconds is a
    /// failure guard only. Whether it holds.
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

    /// Mark an event of the plug: every [`Scripted::until`] re-reads its condition.
    fn event(&self) {
        self.changed.notify_waiters();
    }

    /// Serve one request body: record it, pick the turn of its lane, wait for the lanes the
    /// turn is `after`, and return (text, thinking), or `None` past the script's end.
    pub async fn play(&self, raw: &str, key: Option<String>) -> Option<(String, Option<String>)> {
        let raw = &as_json(raw, crate::env("CALL_FORM").as_deref());
        match self.take(raw, key) {
            Taken::Answer(a) => a,
            Taken::Turn(turn) => {
                self.hold(&turn.after, 600.0).await;
                Some(self.finish(turn, raw).await)
            }
        }
    }

    /// Are the lanes a turn is `after` served whole?
    fn ready(&self, after: &[String]) -> bool {
        let st = self.st();
        after.iter().all(|l| st.lane_done(l))
    }

    /// The turn's text with the request's ids filled in, after the turn's own `delay`.
    async fn finish(&self, turn: Turn, raw: &str) -> (String, Option<String>) {
        let text = resolve_ids(&turn.text, raw);
        if turn.delay > 0.0 {
            // the turn's own `delay`: the model's latency IS what such a turn plays (a slow
            // turn in flight, a busy worker); no event stands for it
            crate::sleep(turn.delay).await;
        }
        (text, turn.thinking)
    }

    /// Record one request body and pick what answers it: an answer now (a notice, a rebuild,
    /// a late wake, past the script's end), or the turn of its lane (which may wait for the
    /// lanes it is `after`).
    fn take(&self, raw: &str, key: Option<String>) -> Taken {
        // A SUMMARY TASK (fantastic #869: a large reply is summarised before its first send) is
        // answered here, as the base mock does: it takes no scripted turn
        if raw.contains(fantastic_e2e::mocks::SUMMARY_TASK_HEAD) {
            self.st().outside.push(("summary".into(), raw.to_string()));
            return Taken::Answer(Some((fantastic_e2e::mocks::TASK_SUMMARY.to_string(), None)));
        }
        if check_in(raw) {
            let mut st = self.st();
            st.check_in_turns += 1;
            let lane = st.lane_of(raw);
            st.check_in_lanes.insert(lane);
        }
        if notice_only(raw) && !self.tick_wakes(raw) && !self.digest_wakes(raw) {
            let mut st = self.st();
            st.notice_turns += 1;
            st.notice_bodies.push(raw.to_string());
            st.outside.push(("notice".into(), raw.to_string()));
            return Taken::Answer(Some((st.done.clone(), None)));
        }
        if rebuild(raw) {
            let mut st = self.st();
            st.rebuild_turns += 1;
            st.outside.push(("rebuild".into(), raw.to_string()));
            return Taken::Answer(Some(("The head is fine as it is.".into(), None)));
        }
        if create_pending(raw) {
            let mut st = self.st();
            st.late_turns += 1;
            st.outside.push(("late".into(), raw.to_string()));
            return Taken::Answer(Some((st.done.clone(), None)));
        }
        let i = {
            let mut st = self.st();
            let lane = st.lane_of(raw);
            if st.cursor.get(&lane).copied().unwrap_or(0) >= st.lane_turns(&lane).len()
                // a sub-lane past its script is woken late by timing alone (a call reply and a notice
                // landing in one pass or in two): it ends the pass, whatever woke it
                && (lane != "main" || arrived_only(raw))
            {
                st.late_turns += 1;
                st.outside.push(("late".into(), raw.to_string()));
                return Taken::Answer(Some((st.done.clone(), None)));
            }
            // a digest turn is next: only its digest plays it (`digest_wakes`); any other wake of
            // the lane meanwhile ends its pass
            if let Some(Some(want)) = st.next_index(&lane).map(|i| st.digests[i].clone()) {
                if !digest_holds(raw, &want) {
                    st.late_turns += 1;
                    st.outside.push(("late".into(), raw.to_string()));
                    return Taken::Answer(Some((st.done.clone(), None)));
                }
            }
            // a message turn is next: a wake by the lane's own calls' replies alone ends its pass
            // (team #506). `arrived_only` reads the newest message only: reply heads
            // (`[reply to N · target verb …`) and the "arrived while you were working" note. A
            // message that came with them (a person's, a peer's, the probe's `Go on.`) makes it
            // false, so the turn plays. Counted as a late wake (`late_turns`, `outside`), never
            // as a served turn, so `served()` and `overrun()` count script turns only.
            if st
                .next_index(&lane)
                .is_some_and(|i| st.on_message[i] && arrived_only(raw))
            {
                st.late_turns += 1;
                st.outside.push(("late".into(), raw.to_string()));
                return Taken::Answer(Some((st.done.clone(), None)));
            }
            st.raw_bodies.push(raw.to_string());
            st.requests
                .push(serde_json::from_str(raw).unwrap_or_else(|_| json!({})));
            st.keys.push(key);
            st.request_lanes.push(lane.clone());
            st.times.push(crate::now());
            let i = st.next_index(&lane);
            st.served += 1;
            match i {
                None => {
                    st.overrun += 1;
                    st.turns.len()
                }
                Some(i) => {
                    *st.cursor.entry(lane).or_insert(0) += 1;
                    i
                }
            }
        };
        // a lane this turn completes may release a turn `after` it
        self.event();
        let st = self.st();
        if i >= st.turns.len() {
            return Taken::Answer(None);
        }
        Taken::Turn(Turn {
            after: st.after[i].clone(),
            delay: st.delays[i],
            text: st.turns[i].clone(),
            thinking: st.thinking[i].clone(),
        })
    }

    /// A lead's own check-in tick WAKES its lane (grant model v9, everything async: a `send`'s
    /// ack does not give the sender a pass, a report or a check-in does) when the lane's next
    /// turn is ready (every lane it is `after` served whole): the tick is then served that turn.
    /// A tick that finds nothing ready is a notice, answered outside the script.
    fn tick_wakes(&self, raw: &str) -> bool {
        let Some((_, msgs)) = messages(raw) else {
            return false;
        };
        let Some(last) = msgs.last() else {
            return false;
        };
        if !blocks(last).iter().any(|b| is_check_in(b)) {
            return false;
        }
        let mut st = self.st();
        let lane = st.lane_of(raw);
        // a tick drives only a turn that waits for other lanes (an `after` list): the check-in
        // is how a waiting lead looks again. Any other turn waits for its own wake; a tick that
        // lands before it (timing) is a notice and takes no turn
        match st.next_index(&lane) {
            Some(i) => !st.after[i].is_empty() && st.after[i].iter().all(|l| st.lane_done(l)),
            None => false,
        }
    }

    /// The cadencer's digest WAKES its lane when the lane's next turn is a digest turn whose
    /// text the digest holds: the digest is served that turn (a driver answering what it shows).
    fn digest_wakes(&self, raw: &str) -> bool {
        let mut st = self.st();
        let lane = st.lane_of(raw);
        match st.next_index(&lane) {
            Some(i) => st.digests[i]
                .as_deref()
                .is_some_and(|w| digest_holds(raw, w)),
            None => false,
        }
    }

    /// Wait until every lane of `lanes` is served whole (the plug's own event).
    async fn hold(&self, lanes: &[String], limit: f64) {
        self.until(|me| lanes.iter().all(|l| me.st().lane_done(l)), limit)
            .await;
    }

    async fn handle(self: Arc<Self>, req: Request, mut conn: Conn) {
        let not_found =
            json!({"type": "error", "error": {"type": "not_found_error", "message": "no"}});
        if req.method == "GET" {
            if let Some(id) = req.path.strip_prefix("/v1/models/") {
                let _ = conn
                    .json(200, &json!({"type": "model", "id": id, "display_name": MODEL, "created_at": "2026-01-01T00:00:00Z",
                                       "max_input_tokens": 200_000, "max_tokens": 8192, "capabilities": null, "lifecycle": "active"}), &[])
                    .await;
            } else {
                let _ = conn.json(404, &not_found, &[]).await;
            }
            return;
        }
        if req.path != "/v1/messages" {
            let _ = conn.json(404, &not_found, &[]).await;
            return;
        }
        let raw = String::from_utf8_lossy(&req.body).to_string();
        let key = req.header("x-api-key").map(str::to_string);
        if self.refuses(&raw, key.as_deref()) {
            let refused = json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}});
            let _ = conn.json(401, &refused, &[]).await;
            self.event();
            return;
        }
        self.st().in_flight += 1;
        let raw = as_json(&raw, crate::env("CALL_FORM").as_deref());
        match self.take(&raw, key) {
            Taken::Answer(a) => {
                self.event();
                self.answer(a, conn).await;
            }
            Taken::Turn(turn) if self.ready(&turn.after) => {
                let played = self.finish(turn, &raw).await;
                self.event();
                self.answer(Some(played), conn).await;
            }
            Taken::Turn(turn) => self.answer_held(turn, &raw, conn).await,
        }
        self.st().in_flight -= 1;
        self.event();
    }

    /// Answer a turn that waits for the lanes it is `after`, as the Messages wire answers a
    /// model that is slow to speak: the stream opens at once (`message_start`) and carries a
    /// `ping` at each of the plug's events (another lane's request or reply) until those lanes
    /// are served whole; then the turn. A client never sees a silent stream while the other
    /// lanes still move (its read clock cuts a stream silent past its idle window: under load
    /// the other lanes can take longer than that, #488); `600` s is a failure guard only.
    async fn answer_held(&self, turn: Turn, raw: &str, mut conn: Conn) {
        // listening before the stream opens: an event right after the client reads the open
        // is never missed
        let mut next = Box::pin(self.changed.notified());
        next.as_mut().enable();
        if conn
            .stream_head("text/event-stream; charset=utf-8", &[])
            .await
            .is_err()
            || conn.write(start_frame(MODEL).as_bytes()).await.is_err()
        {
            return;
        }
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(600);
        while !self.ready(&turn.after) {
            if tokio::time::timeout_at(deadline, next.as_mut())
                .await
                .is_err()
            {
                break;
            }
            next = Box::pin(self.changed.notified());
            next.as_mut().enable();
            if conn.write(ping_frame().as_bytes()).await.is_err() {
                break;
            }
        }
        let (text, thinking) = self.finish(turn, raw).await;
        self.event();
        let _ = conn
            .write(answer_frames(&text, thinking.as_deref()).as_bytes())
            .await;
    }

    /// Send the reply of one played request.
    async fn answer(&self, played: Option<(String, Option<String>)>, mut conn: Conn) {
        match played {
            None => {
                let _ = conn
                    .json(500, &json!({"type": "error", "error": {"type": "api_error", "message": "scripted model: script exhausted"}}), &[])
                    .await;
            }
            Some((text, thinking)) => {
                let data = stream_frames(&text, MODEL, thinking.as_deref());
                let _ = conn
                    .bytes(
                        200,
                        Some("text/event-stream; charset=utf-8"),
                        data.as_bytes(),
                        &[],
                    )
                    .await;
            }
        }
    }
}

impl Drop for Scripted {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_send_renders_in_the_json_call_form() {
        let pr: Value = serde_json::from_str(&render_call(&json!({"target": "github", "type": "pr_create", "routing": {"timeout": 30}, "args": {"title": "T", "id": "x"}})).unwrap()).unwrap();
        assert_eq!(
            pr,
            json!({"name": "send", "arguments": {"routing": {"target_id": "github", "timeout": 30},
                   "type": "pr_create", "title": "T", "id": "x"}})
        );
        assert!(render_call(
            &json!({"target": "git", "type": "status", "routing": {"path": "/x"}})
        )
        .is_err());
        let t: Value = serde_json::from_str(
            &render_call(&json!({"target": "git", "type": "status", "args": {"list": ["a", "b"]}}))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(t["arguments"]["list"], json!(["a", "b"]));
        assert_eq!(
            render_call(&json!({"name": "stop", "args": {"reason": "why"}})).unwrap(),
            r#"{"name":"stop","arguments":{"reason":"why"}}"#
        );
    }

    #[test]
    fn placeholders_fill_and_ids_resolve() {
        let mut vars = Map::new();
        vars.insert("who".into(), json!("me"));
        assert_eq!(
            fill(&json!("all done for {{who}} {{open}}"), &vars),
            json!("all done for me {{open}}")
        );
        vars.insert("lines".into(), json!({"github": {"call": ["issues"]}}));
        assert_eq!(
            fill(
                &json!({"can": "{{lines}}", "note": "for {{who}}: {{lines}}"}),
                &vars
            ),
            json!({"can": {"github": {"call": ["issues"]}}, "note": "for me: {\"github\":{\"call\":[\"issues\"]}}"})
        );
        let raw = r#"{"id": "lead"} {"id": "worker_7a308a"} {\"id\": \"worker_7a308a\"} {"id": "worker_aaaaaa"}"#;
        assert_eq!(
            resolve_ids("{{id:1}} {{minted:2}} {{minted:9}}", raw),
            "lead worker_aaaaaa {{minted:9}}"
        );
        assert_eq!(
            parse_stream(&stream_frames("hello there", MODEL, Some("hm"))),
            "hello there"
        );
    }

    #[test]
    fn a_request_in_the_xml_form_reads_as_the_json_one() {
        let d = fantastic_ai::dialect::for_model(MODEL, Some("xml"));
        let call = r#"{"name":"send","arguments":{"routing":{"target_id":"ex"},"type":"start","pty":true}}"#;
        let reply = json!({"job_id": 7, "pty": true, "line": "a <b>\n\n[x]", "none": null});
        let made = json!({"id": "w1", "bundle": "worker"});
        let said = format!("Go.\n{}", d.render_text(call).unwrap());
        let read = format!(
            "[reply to 5 · ex start · ↑4]\n{}\n\n[bundles create done] {}\n\n[from lead · msg 3]\nhi",
            d.value(&reply),
            d.value(&made)
        );
        let raw = json!({"messages": [{"role": "assistant", "content": said},
            {"role": "user", "content": [{"type": "text", "text": read}]}]})
        .to_string();
        let got: Value = serde_json::from_str(&as_json(&raw, Some("xml"))).unwrap();
        assert_eq!(got["messages"][0]["content"], format!("Go.\n{call}"));
        assert_eq!(
            got["messages"][1]["content"][0]["text"],
            format!("[reply to 5 · ex start · ↑4]\n{reply}\n\n[bundles create done] {made}\n\n[from lead · msg 3]\nhi")
        );
        assert_eq!(as_json(&raw, None), raw);
    }

    /// One request of `who`'s conversation: its first message, then (when given) the newest.
    fn convo(who: &str, first: &str, last: Option<&str>) -> String {
        let mut msgs = vec![json!({"role": "user", "content": first})];
        if let Some(l) = last {
            msgs.push(json!({"role": "assistant", "content": "ok"}));
            msgs.push(json!({"role": "user", "content": l}));
        }
        json!({"system": format!("You are `{who}`."), "messages": msgs}).to_string()
    }

    #[test]
    fn a_digest_holds_its_text_only_in_the_newest_message() {
        let digest = "[from cadencer · msg 7]\nw1: busy · t1 · 9s on task\nCheck: is it done?\nload: busy 1 idle 0";
        assert!(digest_holds(
            &convo("pl", "[lane:pl] go", Some(digest)),
            "Check: is it done?"
        ));
        assert!(!digest_holds(
            &convo("pl", "[lane:pl] go", Some(digest)),
            "w2: busy"
        ));
        // a digest further up the conversation is not the newest message
        let old = json!({"system": "You are `pl`.", "messages": [
            {"role": "user", "content": digest}, {"role": "assistant", "content": "ok"},
            {"role": "user", "content": "[from lead · msg 9]\nhello"}]})
        .to_string();
        assert!(!digest_holds(&old, "Check: is it done?"));
        // text holding the word but no load line is no digest
        assert!(!digest_holds(
            &convo(
                "pl",
                "[lane:pl] go",
                Some("[from lead · msg 2]\nCheck: is it done?")
            ),
            "Check: is it done?"
        ));
    }

    /// #488: a worker whose chat was cleared stays in its lane: the team's notice that lands before
    /// its next task is answered outside the script, and the task plays the worker's own turn.
    #[tokio::test]
    async fn a_cleared_agent_keeps_its_lane() {
        let script = vec![
            json!({"on_message": true, "text": "the lead goes on"}),
            json!({"lane": "w1", "text": "w1 works"}),
            json!({"lane": "w1", "on_message": true, "text": "w1 works again"}),
        ];
        let m = Scripted::start(script, Map::new()).await.unwrap();
        // as the backend sends it: the system text and a message are lists of blocks
        let body = |texts: &[&str]| {
            let text = |t: &&str| json!({"type": "text", "text": t});
            let content: Vec<Value> = texts.iter().map(text).collect();
            json!({"system": [{"type": "text", "text": "# You\n\nYou are `w1x`. id=w1x"}],
                "messages": [{"role": "user", "content": content}]})
            .to_string()
        };
        let first = m
            .play(&body(&["[from lead · msg 2]\n[lane:w1] go"]), None)
            .await;
        assert_eq!(first.map(|p| p.0).as_deref(), Some("w1 works"));
        let cleared = "[cleared 7 · 9 rows] — a new thread";
        let notice = "\n\n[from cadencer]\n[team] The team of `lead` changed.";
        m.play(&body(&[cleared, notice]), None).await;
        assert_eq!(m.served(), 1, "the notice takes no turn, of no lane");
        let task = "\n\n[from lead · msg 9]\nYour next task.";
        let next = m.play(&body(&[cleared, notice, task]), None).await;
        assert_eq!(next.map(|p| p.0).as_deref(), Some("w1 works again"));
        m.stop();
    }

    /// #488: a turn `after` another lane opens its stream at once and is not silent while it
    /// waits (a client's read clock cuts a silent stream): `message_start` before the other
    /// lane moves, a `ping` at the other lane's request, then the turn once that lane is done.
    #[tokio::test]
    async fn a_held_turn_streams_at_once_and_pings_until_its_lanes_are_done() {
        let script = vec![
            json!({"text": "after w1", "after": ["w1"]}),
            json!({"lane": "w1", "text": "w1 works"}),
            json!({"lane": "w1", "text": "w1 done"}),
        ];
        let m = Scripted::start(script, Map::new()).await.unwrap();
        let client = reqwest::Client::new();
        let post = |body: String| client.post(m.endpoint()).body(body).send();
        // the held turn: its head comes while w1 has not asked yet (5 s: a failure guard)
        let held = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            post(convo("lead", "do it", None)),
        )
        .await
        .expect("the held turn's head comes at once")
        .unwrap();
        assert_eq!(held.status(), 200);
        assert_eq!(m.cursor().get("w1"), None, "w1 has not asked yet");
        let mut stream = held.bytes_stream();
        let mut got = String::new();
        use futures_util::StreamExt as _;
        while !got.contains("event: message_start") {
            got.push_str(&String::from_utf8_lossy(
                &stream.next().await.unwrap().unwrap(),
            ));
        }
        // w1 asks: its request is an event of the plug, and the held stream pings; its last
        // turn releases the held one
        let w1 = post(convo("w1x", "[lane:w1] go", None)).await.unwrap();
        assert_eq!(parse_stream(&w1.text().await.unwrap()), "w1 works");
        let w1 = post(convo(
            "w1x",
            "[lane:w1] go",
            Some("[reply to 4 · worker_exec run …]\nok"),
        ))
        .await
        .unwrap();
        assert_eq!(parse_stream(&w1.text().await.unwrap()), "w1 done");
        while let Some(chunk) = stream.next().await {
            got.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
        }
        let before_text = &got[..got.find("content_block_start").expect("the turn came")];
        assert!(
            before_text.contains("event: ping"),
            "a ping while held: {got}"
        );
        assert_eq!(parse_stream(&got), "after w1");
        assert!(m.consumed());
        m.stop();
    }

    /// Team #506: a message turn is played by a pass that reads a message; the wakes by its own
    /// calls' replies (however many land after its pass ended) take no turn while it is next,
    /// and the turn after it is played by the first wake of any kind.
    #[tokio::test]
    async fn a_message_turn_is_played_by_a_message_only() {
        let script = vec![
            json!({"on_message": true, "text": "work"}),
            json!({"text": "after the work"}),
            json!({"on_message": true, "text": "work again"}),
        ];
        let m = Scripted::start(script, Map::new()).await.unwrap();
        let ask = "[from mcp]\nTake issue 1.";
        let first = m.play(&convo("lead", ask, None), None).await;
        assert_eq!(first.map(|p| p.0).as_deref(), Some("work"));
        let reply =
            |n: u32| format!("[reply to {n} · github comment · ↑4 · 1 of 3 in batch 4]\n{{}}");
        // the first reply wakes the turn after the work
        let next = m.play(&convo("lead", ask, Some(&reply(5))), None).await;
        assert_eq!(next.map(|p| p.0).as_deref(), Some("after the work"));
        // the other replies, alone or with the arrived note, take no turn
        for late in [
            reply(6),
            format!(
                "{}\n\n[1 message(s) arrived while you were working — they are above.]",
                reply(7)
            ),
        ] {
            let got = m.play(&convo("lead", ask, Some(&late)), None).await;
            assert_eq!(got.map(|p| p.0), Some(m.st().done.clone()), "{late}");
        }
        assert_eq!(m.served(), 2);
        // a message plays the next message turn
        let again = m
            .play(
                &convo("lead", ask, Some("[from mcp]\nRound 2: take issue 1.")),
                None,
            )
            .await;
        assert_eq!(again.map(|p| p.0).as_deref(), Some("work again"));
        assert!(m.consumed());
        m.stop();
    }

    #[tokio::test]
    async fn a_digest_turn_is_played_by_its_digest_only() {
        let script = vec![
            json!({"lane": "pl", "text": "first"}),
            json!({"lane": "pl", "digest": "Check: is it done?", "text": "nudge the worker"}),
        ];
        let m = Scripted::start(script, Map::new()).await.unwrap();
        let first = m.play(&convo("pl", "[lane:pl] start", None), None).await;
        assert_eq!(first.map(|p| p.0).as_deref(), Some("first"));
        // a wake that is not the digest takes no turn while the digest turn is next
        let wake = m
            .play(
                &convo(
                    "pl",
                    "[lane:pl] start",
                    Some("[from lead · msg 3]\nhow is it going"),
                ),
                None,
            )
            .await;
        assert_eq!(wake.map(|p| p.0), Some(m.st().done.clone()));
        // a digest that does not hold the text is a notice
        let calm = "[from cadencer · msg 5]\nw1: busy · t1 · 1s on task\nload: busy 1 idle 0";
        let n = m
            .play(&convo("pl", "[lane:pl] start", Some(calm)), None)
            .await;
        assert_eq!(n.map(|p| p.0), Some(m.st().done.clone()));
        assert_eq!(m.notice_bodies().len(), 1);
        assert_eq!(m.served(), 1);
        // the turn, the late wake and the notice were each woken by a message
        assert_eq!(m.woken_bodies().len(), 3);
        // the digest that holds it plays the turn
        let asked = "[from cadencer · msg 8]\nw1: busy · t1 · 9s on task\nCheck: is it done?\nload: busy 1 idle 0";
        let d = m
            .play(&convo("pl", "[lane:pl] start", Some(asked)), None)
            .await;
        assert_eq!(d.map(|p| p.0).as_deref(), Some("nudge the worker"));
        assert!(m.consumed());
        // past the lane's script, a digest is a notice again
        let again = m
            .play(&convo("pl", "[lane:pl] start", Some(asked)), None)
            .await;
        assert_eq!(again.map(|p| p.0), Some(m.st().done.clone()));
        assert!(m.consumed());
        m.stop();
    }

    #[tokio::test]
    async fn a_key_the_plug_does_not_take_is_refused_and_takes_no_turn() {
        let m = Scripted::start(vec![json!({"text": "first"})], Map::new())
            .await
            .unwrap();
        let body = convo("main", "go", None);
        // any key by default
        assert!(!m.refuses(&body, Some("old")));
        m.accept_only(Some("new"));
        assert!(m.refuses(&body, Some("old")));
        assert!(m.refuses(&body, None));
        assert_eq!(m.refused().len(), 2);
        assert_eq!(m.served(), 0, "a refused request takes no turn");
        assert!(!m.refuses(&body, Some("new")));
        m.accept_only(None);
        assert!(!m.refuses(&body, Some("old")));
        assert_eq!(m.refused().len(), 2);
        m.stop();
    }

    #[test]
    fn the_kernels_restart_notice_takes_no_turn() {
        let cut = json!({"messages": [{"role": "user", "content": "[restart] The kernel stopped while this work was in flight, and a new kernel started on the same records. What was in flight cannot finish; each is a dead letter now:\n[reply to 12 · worker_exec run] outcome unknown\nGo on from here."}]}).to_string();
        assert!(notice_only(&cut));
        let unread = json!({"messages": [{"role": "user", "content": "[restart] The kernel stopped and a new kernel started on the same records. 1 message(s) to you had arrived and were not read yet; they are in your history, and your next pass reads them. Go on from here."}]}).to_string();
        assert!(notice_only(&unread));
    }

    #[test]
    fn notices_are_told_apart() {
        let notice =
            json!({"messages": [{"role": "user", "content": "[team] The team of `lead` changed"}]})
                .to_string();
        assert!(notice_only(&notice));
        let task = json!({"messages": [{"role": "user", "content": "[2026-01-01 10:00 +00:00]\nFix it [lane:w1]"}]}).to_string();
        assert!(!notice_only(&task));
        // a digest carrying fantastic's note of the pass that failed is still a notice
        let failed = json!({"messages": [{"role": "user", "content": "[from cadencer]\nw1: idle\nload: busy 0 idle 1\n\n[pass failed] backend: answered HTTP 401"}]}).to_string();
        assert!(notice_only(&failed));
        assert!(check_in(
            &json!({"messages": [{"role": "user", "content": "[from s] [check-in agents] look"}]})
                .to_string()
        ));
        let reply = json!({"messages": [{"role": "user", "content": "[reply to 4 · lead send · ok]\ndone"}]}).to_string();
        assert!(parent_answer(&reply));
        let late_run = json!({"messages": [{"role": "user", "content": [{"type": "text", "text": "[reply to 3690 · worker_exec run · ↑3677]\n{\"exit_code\":0}\n\n[1 message(s) arrived while you were working — they are above.]"}]}]}).to_string();
        assert!(arrived_only(&late_run));
        let late_delete = json!({"messages": [{"role": "user", "content": [{"type": "text", "text": "[reply to 3126 · kernel delete_agent · ↑3113]\n{\"deleted\":true,\"id\":\"lead_checkins\"}\n\n[1 message(s) arrived while you were working — they are above.]"}]}]}).to_string();
        assert!(arrived_only(&late_delete));
        // a create's ack waits for its end; the end (in one request or the next) plays the turn
        let ack = "[reply to 12 · bundles create · ↑9]\n{\"id\":\"w1\",\"bundle\":\"worker\",\"status\":\"running\"}";
        let end =
            "[from bundles · msg 15] [bundles create done] {\"id\":\"w1\",\"bundle\":\"worker\"}";
        let body = |t: &str| {
            json!({"messages": [{"role": "user", "content": [{"type": "text", "text": t}]}]})
                .to_string()
        };
        assert!(create_pending(&body(ack)));
        assert!(!create_pending(&body(&format!("{ack}\n\n{end}"))));
        let refused = "[reply to 12 · bundles create · ↑9]\n{\"error\":\"not_ruled\"}";
        assert!(!create_pending(&body(refused)));
        // a digest between the call and its ack wakes the agent: the create is still pending
        let call = render_call(
            &json!({"target": "bundles", "type": "create", "args": {"bundle": "worker"}}),
        )
        .unwrap();
        let woken = |came: &str| {
            json!({"messages": [
                {"role": "user", "content": "[lane:s1] go"},
                {"role": "assistant", "content": [{"type": "text", "text": call}]},
                {"role": "user", "content": [{"type": "text", "text": came}]},
            ]})
            .to_string()
        };
        let digest = "[from cadencer]\n[team] The team of `s1` changed.\n\n[1 message(s) arrived while you were working — they are above.]";
        assert!(create_pending(&woken(digest)));
        assert!(create_pending(&woken(&format!("{digest}\n\n{ack}"))));
        assert!(!create_pending(&woken(&format!(
            "{digest}\n\n{ack}\n\n{end}"
        ))));
        assert!(!create_pending(&woken(refused)));
        assert!(!create_pending(&woken("[restart] calls were cut")));
    }
}

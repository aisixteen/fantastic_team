//! A real model, asked for a tool no agent offers, makes a program agent through the registry
//! (`bundles create`, never a direct `create_agent`), calls it and answers with its result.
//! Outcomes only: the call order beyond "no direct create" is not asserted. Run by hand.

use fantastic_team_e2e::prelude::*;
use regex::Regex;
use sha2::{Digest, Sha256};

const WAIT_S: f64 = 1200.0;
const BUNDLE: &str = "py_agent.tools";

fantastic_team_e2e::probe!("lead_makes_program_agent", body);

/// A token minted now: its digest cannot be known without running code.
fn token() -> String {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("tok-{:x}-{}", n, std::process::id())
}

/// The lead's rows so far, WHOLE (`rows`, page by page; `history` keeps only a 120-character
/// head).
async fn lead_rows(t: &TeamCtx) -> Vec<Value> {
    let mut out = Vec::new();
    let mut after: Option<i64> = None;
    loop {
        let mut p = json!({"type": "rows", "limit": 200});
        if let Some(a) = after {
            p["after"] = json!(a);
        }
        let res = t.team().send_t(LEAD, p, 60.0).await;
        let rows = res["result"]["rows"].as_array().cloned().unwrap_or_default();
        if rows.is_empty() {
            return out;
        }
        after = rows.last().and_then(|r| r["id"].as_i64());
        out.extend(rows);
        if after.is_none() {
            return out;
        }
    }
}

/// The lead's own answers, each as its JSON text, lowercased.
fn answers(rows: &[Value]) -> Vec<String> {
    rows.iter().filter(|r| r["role"] == "assistant").map(|r| r.to_string().to_lowercase()).collect()
}

/// The program agents the registry made for the lead, each once: the `[bundles create done]` ends
/// it got. Whether one still runs at the end is the lead's own choice, so the tree does not say it.
fn made(rows: &[Value]) -> Vec<String> {
    const END: &str = "[bundles create done]";
    let mut out: Vec<String> = Vec::new();
    for r in rows.iter().filter(|r| r["role"] == "user") {
        let text = r["content"].as_str().unwrap_or("");
        for (at, _) in text.match_indices(END) {
            let end = serde_json::Deserializer::from_str(text[at + END.len()..].trim_start()).into_iter::<Value>().next();
            let Some(Ok(end)) = end else { continue };
            if let (Some(id), Some(BUNDLE)) = (end["id"].as_str(), end["bundle"].as_str()) {
                if !out.iter().any(|x| x == id) {
                    out.push(id.to_string());
                }
            }
        }
    }
    out
}

/// Did a create of the lead ask for lines (`can`) for its program agent?
fn asked_lines(rows: &[Value]) -> bool {
    rows.iter().filter(|r| r["role"] == "assistant").filter_map(|r| r["content"].as_str()).any(|text| {
        text.match_indices(BUNDLE).any(|(at, _)| {
            let call = &text[at..];
            call[..call.find("\"routing\"").unwrap_or(call.len())].contains("\"can\"")
        })
    })
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t, Boot { cards: true }).await?;
    let tok = token();
    let digest: String = Sha256::digest(tok.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let task = format!(
        "I need a tool the team does not have yet: an agent with one verb, `sha256`, that returns the \
         SHA-256 hex digest of the `text` it is given. Make it, call it with the text {tok}, and answer \
         me with the digest it returned."
    );
    let mut w = gpu::Lead::new(LEAD);
    let _kick = gpu::hand_task(t, LEAD, &task, &mut w);
    let end = fantastic_team_e2e::now() + WAIT_S;
    let mut answered = false;
    while fantastic_team_e2e::now() < end {
        if answers(&lead_rows(t).await).iter().any(|a| a.contains(&digest)) {
            answered = true;
            break;
        }
        if t.plug.errored() || !t.team_mut().running() {
            break;
        }
        // no event says "the lead answered": its history is read on a 10 s grain
        fantastic_team_e2e::sleep(10.0).await;
    }
    let log = t.team().log();
    let by_lead: Vec<(String, String)> = Regex::new(r"\[\d+\] (\w+) call (\w+) by lead\b")?
        .captures_iter(&log)
        .map(|c| (c[1].to_string(), c[2].to_string()))
        .collect();
    let agents = t.team().agents().await;
    let rows = lead_rows(t).await;
    let progs = made(&rows);
    v.check("the lead got a program agent (py_agent)", !progs.is_empty(), format!("{progs:?}"));
    let direct: Vec<&(String, String)> = by_lead.iter().filter(|(a, verb)| a == "kernel_state" && verb == "create_agent").collect();
    v.check("the lead never tried a direct `create_agent` on the kernel", direct.is_empty(), format!("{} direct tries", direct.len()));
    let via_registry = by_lead.iter().any(|(a, verb)| a == "bundles" && verb == "create");
    v.check("the lead made it through the registry (`bundles` `create`)", via_registry, format!("{} calls by the lead", by_lead.len()));
    let called = by_lead.iter().any(|(a, verb)| progs.contains(a) && verb != "reflect");
    v.check("the lead called a verb on its program agent", called, format!("{:?}", by_lead.iter().filter(|(a, _)| progs.contains(a)).collect::<Vec<_>>()));
    let bare = |p: &String| agents.get(p).is_none_or(|a| a["can"].as_object().is_none_or(Map::is_empty));
    let no_lines = !progs.is_empty() && !asked_lines(&rows) && progs.iter().all(bare);
    v.check("the program agent holds no line (none asked for, `can` empty while it is there)", no_lines, "");
    v.check("the lead answered with the digest", answered, format!("token {tok}"));
    let r = t.real().clone();
    let tot = r.totals();
    println!("  tokens: {} in, {} out, {} requests (cost.json on stop)", tot["input_tokens"], tot["output_tokens"], tot["requests"]);
    let code = t.team_mut().stop().await;
    v.check("the team stopped on SIGTERM and drained", matches!(code, Some(0 | -15)), format!("exit {code:?}"));
    Ok(())
}

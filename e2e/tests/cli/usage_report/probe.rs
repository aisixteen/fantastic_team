//! usage_report: after a scripted run, the usage report is read from the team on demand.
//!
//! The report is the provider's own `usage` verb: no new verb. It breaks the counts down per
//! model (`by_model`) and per calling chat (`by_agent`), with the team total on top (requests,
//! input, cache write and read, output, `cost_usd` or `unpriced`). The test runs single_lead's A,
//! reads the report, checks it against what the scripted model served; then gives the provider a
//! `prices` map and reads again.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::scripted::MODEL;

const TASK: &str = "Fix the failing test in the repo and commit the fix.";
const TURNS: usize = 6;
const TOTAL: [(&str, &str); 5] = [("requests", "requests"), ("input", "input_tokens"), ("cache_write", "cache_write_tokens"), ("cache_read", "cache_read_tokens"), ("output", "output_tokens")];

fantastic_team_e2e::probe!("usage_report", body);

async fn usage(t: &TeamCtx) -> Value {
    t.team().result(PROVIDER, json!({"type": "usage"})).await
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 + 1e-6 * b.abs()
}

fn n(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let (lead, _before) = scenarios::single_by_hand(t, v, "create_agent_run").await?;
    let r = t.team().send(&lead, json!({"type": "send", "text": TASK})).await;
    let end = fantastic_team_e2e::now() + 120.0;
    while fantastic_team_e2e::now() < end && t.model().served() < TURNS {
        fantastic_team_e2e::sleep(0.3).await;
    }
    fantastic_team_e2e::sleep(2.0).await;
    let served = t.model().served();
    v.check("the lead played the script", r["status"] == "completed" && served >= TURNS, format!("served {served}"));
    let u = usage(t).await;
    let by_model = u["by_model"].as_object().cloned().unwrap_or_default();
    let by_agent = u["by_agent"].as_object().cloned().unwrap_or_default();
    v.check("the provider's usage has by_model and by_agent", !by_model.is_empty() && !by_agent.is_empty(), cut(&u.to_string(), 300));
    let m = by_model.get(MODEL).cloned().unwrap_or(json!({}));
    v.check(
        "per model: the scripted model served every request the plug saw",
        m["requests"].as_u64() == Some(served as u64) && n(&m["input"]) > 0.0 && n(&m["output"]) > 0.0,
        format!("{m} served {served}"),
    );
    v.check("per model: no prices on the record, so no cost_usd (never $0)", m.get("cost_usd").is_none() && u.get("cost_usd").is_none(), m.to_string());
    v.check("per agent: the lead is keyed by its chat id and carries the counts", n(&by_agent.get(&lead).cloned().unwrap_or(json!({}))["requests"]) >= 1.0, cut(&Value::Object(by_agent.clone()).to_string(), 300));
    for (key, total) in TOTAL {
        let sm: f64 = by_model.values().map(|x| n(&x[key])).sum();
        let sa: f64 = by_agent.values().map(|x| n(&x[key])).sum();
        let tot = u.get(total).map_or(-1.0, n);
        v.check(format!("the team total's {total} is the sum of the models and of the agents"), tot == sm && sm == sa, format!("{tot} {sm} {sa}"));
    }
    v.check("the same report is read twice, unchanged while no turn runs", usage(t).await["requests"] == u["requests"], "");
    let other = t.team().send("kernel", json!({"type": "update_agent", "id": PROVIDER, "prices": {"some-other-model": {"input": 1.0, "output": 2.0}}})).await;
    let um = usage(t).await["by_model"][MODEL].clone();
    v.check("a prices map without this model: it is unpriced, not $0", other["status"] == "completed" && um["unpriced"] == true && um.get("cost_usd").is_none(), um.to_string());
    let done = t.team().send("kernel", json!({"type": "update_agent", "id": PROVIDER, "prices": {MODEL: {"input": 3.0, "output": 15.0}}})).await;
    v.check("send update_agent gave the provider a prices map", done["status"] == "completed", cut(&done.to_string(), 300));
    let p = usage(t).await;
    let pm = p["by_model"][MODEL].clone();
    let want = (n(&m["input"]) * 3.0 + n(&m["output"]) * 15.0) / 1e6;
    v.check(
        "priced: the model's cost_usd is its tokens at the record's prices and it is not unpriced",
        pm.get("cost_usd").is_some() && close(n(&pm["cost_usd"]), want) && !fantastic_e2e::value::truthy(&pm["unpriced"]),
        format!("{pm} want {want}"),
    );
    let pa = p["by_agent"][lead.as_str()].clone();
    v.check(
        "priced: the agent's cost_usd and the total's are the model's (one model served)",
        close(pa.get("cost_usd").map_or(-1.0, n), want) && close(p.get("cost_usd").map_or(-1.0, n), want),
        format!("{pa} {}", p["cost_usd"]),
    );
    t.team_mut().stop().await;
    Ok(())
}

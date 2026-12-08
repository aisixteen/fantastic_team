//! gpu_cli/usage_report: `cli/usage_report` on a real model. Run by hand.
//!
//! One lead solves the fixture (single_lead's task, in plain words); then the provider's own
//! `usage` verb is read and checked against itself (the sums), not against a script.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("usage_report", body);

const TOTAL: [(&str, &str); 5] = [("requests", "requests"), ("input", "input_tokens"), ("cache_write", "cache_write_tokens"), ("cache_read", "cache_read_tokens"), ("output", "output_tokens")];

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
    let (lead, _before) = scenarios::single_by_hand(t, v, "create_agent_run", Vec::new()).await?;
    let mut w = gpu::play(t, v, &lead, "single_lead", "").await;
    let u = usage(t).await;
    let by_model = u["by_model"].as_object().cloned().unwrap_or_default();
    let by_agent = u["by_agent"].as_object().cloned().unwrap_or_default();
    v.check("the provider's usage has by_model and by_agent", !by_model.is_empty() && !by_agent.is_empty(), cut(&u.to_string(), 300));
    // the run names one model: the provider's
    let (model, m) = by_model.iter().next().map(|(k, x)| (k.clone(), x.clone())).unwrap_or_default();
    v.check("per model: the run's one model has requests and input and output tokens", by_model.len() == 1 && n(&m["requests"]) >= 1.0 && n(&m["input"]) > 0.0 && n(&m["output"]) > 0.0, format!("{model}: {m}"));
    println!("  plug served {} replies; the provider counts {} for {model}", t.real().served(), m["requests"]);
    // the record's own prices at start (a runner may price it): with none for this model, no
    // cost_usd (never $0); with them, a cost
    let rec = t.team().agents().await.get(PROVIDER).cloned().unwrap_or(json!({}));
    let priced_at_start = rec["prices"].get(model.as_str()).is_some();
    v.check(
        "per model: cost_usd only when the record prices the model (never $0)",
        m.get("cost_usd").is_some() == priced_at_start && (priced_at_start || u.get("cost_usd").is_none()),
        format!("{m} priced at start: {priced_at_start}"),
    );
    v.check("per agent: the lead is keyed by its chat id and carries the counts", n(&by_agent.get(&lead).cloned().unwrap_or(json!({}))["requests"]) >= 1.0, cut(&Value::Object(by_agent.clone()).to_string(), 300));
    for (key, total) in TOTAL {
        let sm: f64 = by_model.values().map(|x| n(&x[key])).sum();
        let sa: f64 = by_agent.values().map(|x| n(&x[key])).sum();
        let tot = u.get(total).map_or(-1.0, n);
        v.check(format!("the team total's {total} is the sum of the models and of the agents"), tot == sm && sm == sa, format!("{tot} {sm} {sa}"));
    }
    v.check("the same report is read twice, unchanged while no turn runs", usage(t).await["requests"] == u["requests"], "");
    let other = t.team().send("kernel", json!({"type": "update_agent", "id": PROVIDER, "prices": {"some-other-model": {"input": 1.0, "output": 2.0}}})).await;
    let um = usage(t).await["by_model"][model.as_str()].clone();
    v.check("a prices map without this model: it is unpriced, not $0", other["status"] == "completed" && um["unpriced"] == true && um.get("cost_usd").is_none(), um.to_string());
    let done = t.team().send("kernel", json!({"type": "update_agent", "id": PROVIDER, "prices": {model.as_str(): {"input": 3.0, "output": 15.0}}})).await;
    v.check("send update_agent gave the provider a prices map", done["status"] == "completed", cut(&done.to_string(), 300));
    let p = usage(t).await;
    let pm = p["by_model"][model.as_str()].clone();
    // input and output at the record's prices are a floor; cache tokens add to it at the
    // backend's own cache rates, so a real run's cost is at least the floor
    let floor = (n(&m["input"]) * 3.0 + n(&m["output"]) * 15.0) / 1e6;
    let want = n(&pm["cost_usd"]);
    v.check(
        "priced: the model's cost_usd is at least its input and output at the record's prices, and it is not unpriced",
        pm.get("cost_usd").is_some() && want + 1e-9 >= floor && !fantastic_e2e::value::truthy(&pm["unpriced"]),
        format!("{pm} floor {floor}"),
    );
    let pa = p["by_agent"][lead.as_str()].clone();
    let total_cost = p.get("cost_usd").map_or(-1.0, n);
    let agents_cost: f64 = p["by_agent"].as_object().map_or(0.0, |o| o.values().map(|x| n(&x["cost_usd"])).sum());
    v.check(
        "priced: the agent's cost_usd is set and the total's is the model's (one model served)",
        pa.get("cost_usd").is_some() && close(total_cost, want) && close(agents_cost, want),
        format!("{pa} {total_cost} {agents_cost}"),
    );
    gpu::check_key_not_on_disk(t, v);
    gpu::report(t, Some(&mut w)).await;
    t.team_mut().stop().await;
    Ok(())
}

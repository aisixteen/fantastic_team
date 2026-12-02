//! Stop asks first. Only a confirmed stop is relayed to the worker, and the worker takes it.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;

fantastic_team_e2e::probe!("stop_asks_then_stops", body);

async fn live(team: &Team) -> Vec<String> {
    team.agent_ids().await
}

async fn control(team: &Team, extra: Value) -> Value {
    let mut p = extra.as_object().cloned().unwrap_or_default();
    p.insert("type".into(), json!("control"));
    team.send("dispatcher", Value::Object(p)).await
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t, Boot::default()).await?;
    let team = t.team();
    let added = control(team, json!({"node": "g", "action": "add_worker", "id": "w2", "template": "lead_t"})).await;
    let r = &added["result"];
    v.check("the dispatcher added worker w2 to group g", r["sent"] == true && r.get("error").is_none(), added.to_string());
    v.check("w2 is a live agent", live(team).await.contains(&"w2".into()), "");
    let asked = control(team, json!({"node": "w2", "action": "stop"})).await["result"].clone();
    v.check("a stop without confirm answers with a question naming the worker", asked["question"].to_string().contains("Stop w2"), asked.to_string());
    v.check("the unconfirmed stop was not sent", asked["sent"] == false, "");
    let log = log_calls(&team.log());
    v.check("the worker never got a stop", !log.iter().any(|(a, b)| a == "w2" && b == "stop"), "");
    v.check("the worker is still there", live(team).await.contains(&"w2".into()), "");
    let done = control(team, json!({"node": "w2", "action": "stop", "confirm": true})).await;
    let r = &done["result"];
    v.check("a confirmed stop is sent, with no error", r["sent"] == true && r.get("error").is_none(), done.to_string());
    v.check("the stop reached the worker", log_calls(&team.log()).iter().any(|(a, b)| a == "w2" && b == "stop"), "");
    let status = team.result("w2", json!({"type": "status"})).await;
    v.check("the worker is not generating", status["generating"] == false, status.to_string());
    t.team_mut().stop().await;
    Ok(())
}

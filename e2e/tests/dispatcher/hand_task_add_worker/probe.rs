//! The dispatcher adds a worker to a group, hands it a task, and removes it again.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;

fantastic_team_e2e::probe!("hand_task_add_worker", body);

async fn live(team: &Team) -> Vec<String> {
    team.agent_ids().await
}

async fn control(team: &Team, extra: Value) -> Value {
    let mut p = extra.as_object().cloned().unwrap_or_default();
    p.insert("type".into(), json!("control"));
    team.result("dispatcher", Value::Object(p)).await
}

/// Every id in the tree the page's sidebar draws (the root's full `reflect`).
async fn tree_ids(team: &Team) -> Vec<String> {
    fn ids(n: &Value, out: &mut Vec<String>) {
        out.push(n["id"].as_str().unwrap_or("").to_string());
        for k in n["children"].as_array().cloned().unwrap_or_default() {
            ids(&k, out);
        }
    }
    let tree = team.result("kernel", json!({"type": "reflect", "detail": "full"})).await["tree"].clone();
    let mut out = Vec::new();
    if tree.is_object() {
        ids(&tree, &mut out);
    }
    out
}

/// The members of group g, as the dispatcher's own record holds them, once they are `want`
/// (or as they are after 10 s). The record reaches its file after the reply that wrote it
/// (the kernel persists through its store): no event the probe can hold says when, so a
/// short try on the file; 10 s is a failure guard.
async fn group_g(team: &Team, want: &[&str]) -> Vec<Value> {
    let want: Vec<Value> = want.iter().map(|w| json!(w)).collect();
    let end = fantastic_team_e2e::now() + 10.0;
    loop {
        let g = team.agents().await.get("dispatcher").map(|d| d["groups"]["g"].as_array().cloned().unwrap_or_default()).unwrap_or_default();
        if g == want || fantastic_team_e2e::now() >= end {
            return g;
        }
        fantastic_team_e2e::sleep(0.1).await;
    }
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t, Boot::default()).await?;
    let team = t.team();
    let added = control(team, json!({"node": "g", "action": "add_worker", "id": "w2", "template": "lead_t"})).await;
    v.check("add_worker returns the new id and no error", added["id"] == "w2" && added.get("error").is_none(), added.to_string());
    let ti = tree_ids(team).await;
    v.check("the tree lists w2", ti.contains(&"w2".to_string()), format!("{ti:?}"));
    let g = group_g(team, &["w1", "w2"]).await;
    v.check("the dispatcher's record lists w2 in group g beside w1", g == vec![json!("w1"), json!("w2")], format!("{g:?}"));
    let l = live(team).await;
    v.check(
        "the worker exists and the team's one store serves it, no memory of its own",
        l.contains(&"w2".into()) && l.contains(&"memory".into()) && !l.contains(&"w2_memory".into()),
        format!("{l:?}"),
    );
    let handed = control(team, json!({"node": "w2", "action": "hand_task", "task": "fix issue 1"})).await;
    v.check("hand_task is sent, with no error", handed["sent"] == true && handed.get("error").is_none(), handed.to_string());
    let body = cli::wait_model_body(t.model(), "task fix issue 1", 30.0, false).await;
    v.check("the worker's model got `task fix issue 1`", body.is_some(), "");
    let asked = control(team, json!({"node": "w2", "action": "remove_worker"})).await;
    v.check(
        "remove_worker without confirm asks first",
        asked["question"].as_str().unwrap_or(&asked["question"].to_string()).contains("Remove w2") && asked["sent"] == false,
        asked.to_string(),
    );
    v.check("the worker is still there after the question", live(team).await.contains(&"w2".into()), "");
    let gone = control(team, json!({"node": "w2", "action": "remove_worker", "confirm": true})).await;
    v.check("remove_worker with confirm is sent, with no error", gone["sent"] == true && gone.get("error").is_none(), gone.to_string());
    let l = live(team).await;
    v.check(
        "the worker is gone and the team's one store stays",
        !l.contains(&"w2".into()) && !l.contains(&"w2_memory".into()) && l.contains(&"memory".into()),
        format!("{l:?}"),
    );
    let ti = tree_ids(team).await;
    v.check("the tree no longer lists w2", !ti.contains(&"w2".to_string()), format!("{ti:?}"));
    let g = group_g(team, &["w1"]).await;
    v.check("group g no longer lists w2", g == vec![json!("w1")], format!("{g:?}"));
    t.team_mut().stop().await;
    Ok(())
}

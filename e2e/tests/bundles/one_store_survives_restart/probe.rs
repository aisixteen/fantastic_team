//! One store agent: every AI agent's memory and the task registry use it, and the task rows
//! survive a restart. (Grant model v9: a caller holds the line, the store keeps no list of
//! callers, so "the store admits X" reads X's own `memory` line.) The record the registry writes for
//! the created worker holds no field of the registry's own (#329).

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;
use std::collections::BTreeMap;

/// What every record holds and the kernel judges: who the agent is, where it sits, its lines.
const KERNELS: [&str; 4] = ["id", "handler_module", "parent_id", "can"];
/// The fields the registry stamped on the agents it made before #329.
const STAMPED: [&str; 5] = ["role", "created_by", "spawned_by", "lead", "limits"];

fantastic_team_e2e::probe!("one_store_survives_restart", body);

async fn task_rows(team: &Team) -> Value {
    team.result("tasks", json!({"type": "list"})).await
}

fn holds_memory(a: &Value) -> bool {
    a["can"]["memory"]["call"].as_array().is_some_and(|v| !v.is_empty())
}

/// #329: the created worker's record on disk, with the team stopped. A field is the kernel's, the
/// card's or the lead's own (a chat runs as the one that started it); the lead's create named nothing
/// but the bundle, so any other field would be the registry's invention.
fn record_as_made(t: &TeamCtx, v: &mut V, worker: &str) -> Result<()> {
    let disk = t.team().disk_records();
    let rec = |id: &str| disk.get(id).and_then(|r| r.as_object().cloned()).unwrap_or_default();
    let (made, lead) = (rec(worker), rec(LEAD));
    let card: Value = serde_yaml::from_str(&std::fs::read_to_string(cli::repo_bundles().join("worker").join("bundle.yaml"))?)?;
    let same = |a: &Value, b: &Value| match (a.as_str(), b.as_str()) {
        (Some(a), Some(b)) => a.trim_end() == b.trim_end(),
        _ => a == b,
    };
    let mut invented: Vec<&String> = Vec::new();
    for (k, x) in &made {
        let theirs = card["record"].get(k).or_else(|| lead.get(k));
        if !KERNELS.contains(&k.as_str()) && !theirs.is_some_and(|y| same(x, y)) {
            invented.push(k);
        }
    }
    v.check(
        "the created worker's record on disk holds only what its card and its lead say",
        !made.is_empty() && invented.is_empty(),
        format!("not theirs: {invented:?} of {:?}", made.keys().collect::<Vec<_>>()),
    );
    let directive = &card["record"]["post_system_prompt"];
    v.check(
        "it is a worker under the lead, with its card's directive",
        made.get("handler_module") == Some(&json!("worker")) && made.get("parent_id") == Some(&json!(LEAD)) && directive.is_string() && made.get("post_system_prompt").is_some_and(|d| same(d, directive)),
        format!("{:?} under {:?}", made.get("handler_module"), made.get("parent_id")),
    );
    let stamped: Vec<&&str> = STAMPED.iter().filter(|k| made.contains_key(**k)).collect();
    v.check("it does not say who made it, a role or a limit", stamped.is_empty(), format!("{stamped:?}"));
    Ok(())
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t).await?;
    let lead = t.lead.clone();
    let live = t.team().agents().await;
    let stores: Vec<&String> = live.iter().filter(|(i, a)| a["handler_module"] == "sqlite_store.tools" && *i != "kernel_memory").map(|(i, _)| i).collect();
    // the kernel's own store (`kernel_memory`, base #1021) is not the team's: one team store besides it
    v.check("besides the kernel's own store, the agent list holds exactly one sqlite_store, named memory", stores == vec!["memory"], format!("{stores:?}"));
    let extra: Vec<&String> = live.keys().filter(|i| i.ends_with("_memory") && *i != "kernel_memory").collect();
    v.check("no per-agent *_memory agent exists", extra.is_empty(), format!("{extra:?}"));
    v.check("the store's record puts its file at @state/memory.db", live["memory"]["path"] == "@state/memory.db", live["memory"]["path"].to_string());
    v.check("the lead's memory_store_id names it", live[&lead]["memory_store_id"] == "memory", live[&lead]["memory_store_id"].to_string());
    v.check(
        "the lead's chat completes through the fleet's provider, which keeps its own state apart",
        live[&lead]["provider_id"] == "provider" && live.get("provider").is_some_and(|p| p["memory_store_id"] == "provider_store"),
        format!("{} {}", live[&lead]["provider_id"], live.get("provider").map_or(Value::Null, |p| p["memory_store_id"].clone())),
    );
    v.check("tasks' task_store_id names it", live["tasks"]["task_store_id"] == "memory", live["tasks"]["task_store_id"].to_string());
    let played = cli::hand_over(t, "Start a worker and record an issue.", 120.0, None, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", played && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let live = t.team().agents().await;
    let chats: BTreeMap<&String, &Value> = live.iter().filter(|(_, a)| fantastic_e2e::value::truthy(&a["provider_id"])).collect();
    v.check(
        "every AI chat (the lead and the created worker) names the one store",
        chats.contains_key(&lead) && chats.len() >= 2 && chats.values().all(|a| a["memory_store_id"] == "memory"),
        format!("{:?}", chats.iter().map(|(i, a)| (i.to_string(), a["memory_store_id"].clone())).collect::<Vec<_>>()),
    );
    let workers: Vec<&Value> = live.values().filter(|a| a["handler_module"] == "worker").collect();
    v.check("one worker was created and it names the one store", workers.len() == 1 && workers[0]["memory_store_id"] == "memory", format!("{workers:?}"));
    if let Some(w) = workers.first() {
        v.check("the worker holds its line on the store", holds_memory(w), w["can"].to_string());
    }
    v.check("the lead and tasks hold their lines on the store", holds_memory(&live[&lead]) && holds_memory(&live["tasks"]), format!("{} {}", live[&lead]["can"], live["tasks"]["can"]));
    v.check("the create made no *_memory agent", !live.keys().any(|i| i.ends_with("_memory") && i != "kernel_memory"), "");
    let db = t.run_dir.join(".fantastic").join("memory.db");
    v.check(".fantastic/memory.db exists in the team directory", db.is_file(), db.display().to_string());
    // grant model v9: an agent never writes its own lines; the CLI's leg holds the shipped
    // line on `tasks`
    let mcp = live.get("mcp").cloned().unwrap_or(json!({}));
    let has = |v: &Value, x: &str| v.as_array().is_some_and(|l| l.iter().any(|i| i == x));
    v.check(
        "the CLI's leg may call `list` on tasks (its shipped line)",
        has(&mcp["can"]["tasks"]["call"], "list"),
        mcp["can"].to_string(),
    );
    let t1 = task_rows(t.team()).await;
    v.check("tasks lists the recorded issue", t1.to_string().contains("acme/widgets#1"), t1.to_string());
    // the lead changed the task 12 times after it added it (team #524): the task says every
    // step, and the store holds one row of it
    let task = t1["tasks"].as_array().and_then(|l| l.iter().find(|r| r["id"] == "acme/widgets#1")).cloned().unwrap_or_default();
    v.check(
        "the task holds its whole history and its last report",
        task["history"].as_array().is_some_and(|h| h.len() == 5) && task["report"]["result"] == "round 3" && task["status"] == "blocked",
        task.to_string(),
    );
    let held = scenarios::stored_task_rows(&db, "acme/widgets#1");
    v.check("the store holds one row of the task after 12 changes", held == 1, format!("{held} rows"));
    let worker = workers.first().and_then(|w| w["id"].as_str()).unwrap_or_default().to_string();
    t.team_mut().stop().await;
    record_as_made(t, v, &worker)?;
    t.team_mut().start_headless().await?;
    let t2 = task_rows(t.team()).await;
    v.check("after a restart tasks lists the same rows", t2 == t1, format!("{t1} vs {t2}"));
    let held = scenarios::stored_task_rows(&db, "acme/widgets#1");
    v.check("after the restart the store still holds the one row", held == 1, format!("{held} rows"));
    let stores: Vec<String> = t.team().agents().await.into_iter().filter(|(i, a)| a["handler_module"] == "sqlite_store.tools" && i != "kernel_memory").map(|(i, _)| i).collect();
    v.check("the one store is still the only team sqlite_store", stores == vec!["memory".to_string()], "");
    t.team_mut().stop().await;
    Ok(())
}

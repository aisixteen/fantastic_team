//! refused_create_then_bundles: a direct `create_agent` of a registry bundle is refused; the
//! lead's next call, `bundles` `create`, makes the agent.

use fantastic_team_e2e::prelude::*;

const TASK: &str = "Start one worker, then delete it.";
const REFUSED: &str = "holds no create of";

fantastic_team_e2e::probe!("refused_create_then_bundles", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let before = scenarios::create_two_start(t, v).await?;
    t.team().send(LEAD, json!({"type": "send", "client_id": "cli", "text": TASK})).await;
    cli::wait_served(t, 120.0, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    // the lead's last request holds its whole history (the directive in `system` names these
    // words too, so only `messages` is read)
    let last: Value = serde_json::from_str(&m.raw_bodies().last().cloned().unwrap_or_default()).unwrap_or(Value::Null);
    let mut rows: Vec<String> = Vec::new();
    texts(&last["messages"], &mut rows);
    let refused = rows.iter().position(|r| r.contains("kernel create_agent") && r.contains(REFUSED));
    let made = rows.iter().position(|r| r.contains("bundles create") && r.contains("\"status\":\"running\""));
    v.check("the lead read the refusal of its direct create_agent", refused.is_some(), format!("{} rows", rows.len()));
    v.check("the registry's create succeeded after the refusal", matches!((refused, made), (Some(r), Some(c)) if r < c), format!("refused {refused:?}, made {made:?}"));
    let creates = scenarios::creates_of(t);
    v.check("exactly one agent was made, by bundles create", creates.len() == 1, format!("{creates:?}"));
    let after = cli::tree(t.team()).await;
    v.check("the record set after is the record set before", after.keys().eq(before.keys()), format!("{:?} vs {:?}", after.keys().collect::<Vec<_>>(), before.keys().collect::<Vec<_>>()));
    Ok(())
}

/// Every string under `v`, in order.
fn texts(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| texts(x, out)),
        Value::Object(o) => o.values().for_each(|x| texts(x, out)),
        _ => {}
    }
}

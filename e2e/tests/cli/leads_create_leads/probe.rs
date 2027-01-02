//! leads_create_leads: a lead creates two sub-leads, each creates a worker, the workers solve the
//! fixture, and each parent deletes what it created. Nothing created is left, and no agent is
//! left without its parent. The steps and the outcome checks are `scenarios`'.

use fantastic_team_e2e::prelude::*;

const TASK: &str = "Fix the failing test with sub-leads: they use workers; delete what you created.";

fantastic_team_e2e::probe!("leads_create_leads", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let before = scenarios::create_leads_start(t, v).await?;
    t.team().send(LEAD, json!({"type": "send", "client_id": "cli", "text": TASK})).await;
    let ok = cli::wait_served(t, 150.0, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let creates = scenarios::creates_of(t);
    v.check("3 creates: 1 sub-lead by the lead, 2 workers by it", creates.len() == 3, format!("{creates:?}"));
    scenarios::create_leads_end(t, v, &before).await;
    let lanes = m.request_lanes();
    v.check("every lane asked the model", ["s1", "w1", "w2"].iter().all(|l| lanes.iter().any(|x| x == l)), format!("{lanes:?}"));
    // a helper starts empty (team #521): the sub-lead's first request holds the lead's send as its
    // one message of a person or agent, and none of the lead's own chat (the task the lead was given)
    let first = m.requests().into_iter().zip(lanes.iter()).find(|(_, l)| *l == "s1").map(|(b, _)| b["messages"].clone()).unwrap_or_default();
    let said: Vec<String> = first.as_array().into_iter().flatten().filter(|x| x["role"] == "user").map(|x| x["content"].to_string()).collect();
    v.check(
        "the sub-lead's first request holds only what the lead sent it",
        said.len() == 1 && said[0].contains("[lane:s1] Have workers fix adder.py") && !first.to_string().contains("Fix the failing test with sub-leads"),
        format!("{} message(s): {}", said.len(), cut(&said.join(" | "), 400)),
    );
    cli::check_ins_played(t, v, &["main"]).await;
    Ok(())
}

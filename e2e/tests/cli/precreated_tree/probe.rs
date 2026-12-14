//! precreated_tree: a lead, a sub-lead and two workers under it (4 agents), the tree made by the lead
//! files before the first start. The lead tells the sub-lead, the sub-lead tells each worker its
//! file, the workers solve. The tree is unchanged.

use fantastic_team_e2e::prelude::*;

const TASK: &str = "Fix the failing test: your sub-lead is s1.";

fantastic_team_e2e::probe!("precreated_tree", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let before = scenarios::precreate(t, v, &scenarios::TREE).await?;
    t.team().send(LEAD, json!({"type": "send", "client_id": "cli", "text": TASK})).await;
    let ok = cli::wait_served(t, 120.0, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    scenarios::precreated_end(t, v, &before).await;
    let lanes = m.request_lanes();
    v.check(
        "each agent of the tree that was told a task asked the model",
        ["s1", "w1", "w2"].iter().all(|l| lanes.iter().any(|x| x == l)),
        format!("{lanes:?}"),
    );
    cli::check_ins_played(t, v, &["main", "s1"]).await;
    t.team_mut().stop().await;
    Ok(())
}

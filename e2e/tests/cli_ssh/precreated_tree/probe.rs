//! cli_ssh/precreated_tree: the lead, s1 and w1 under it, s2 and w2 under it, all here (made
//! before the task). s1 has w1 fix adder.py; the lead sends s2 its work on the box, and s2 has w2
//! run every command there with ssh through its host exec (pull, fix muler.py, push).

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::ssh::{self, BoxRun};

const TASK: &str = "Fix the failing test: s1, s2 and their workers are here; the box's workspace is s2's.";

fantastic_team_e2e::probe!("precreated_tree", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    if let Some(why) = ssh::why_not() {
        return Err(format!("SKIP: {why}").into());
    }
    let mut b = BoxRun::start(t, "box", true).await?;
    let before = scenarios::precreate(t, v, &scenarios::TREE).await?;
    b.publish(t)?;
    b.bind(t, &[])?;
    let ok = ssh::hand(t, LEAD, TASK, None, 240.0).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    scenarios::precreated_end(t, v, &before).await;
    let lanes = m.request_lanes();
    v.check(
        "each agent of the tree that was told a task asked the model, all here (s1, w1, s2 and w2)",
        ["s1", "s2", "w1", "w2"].iter().all(|l| lanes.iter().any(|x| x == l)),
        format!("{lanes:?}"),
    );
    ssh::box_runs_ok(t, v, "w2");
    v.check("w2's results are its history here (its ssh runs, in the lead's next turn)", ssh::came_back(t, Some("w2"), "<command>ssh</command>", "w2 history"), "");
    v.check("the box clone's last commit is w2's fix, made there", b.box_head() == "Fix mul", b.box_head());
    cli::check_ins_played(t, v, &["main", "s1", "s2"]).await;
    b.end(t, v, "", true, true).await;
    b.removed(v, "");
    Ok(())
}

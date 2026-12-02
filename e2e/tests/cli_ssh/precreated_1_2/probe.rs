//! cli_ssh/precreated_1_2: the lead, w1 and w2 here (made before the task). w1 fixes adder.py and
//! pushes; the lead sends w2 its work on the box: w2 runs every command there with ssh through its
//! host exec (pull, fix muler.py, push). Then the lead reads w2's conversation and closes.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::ssh::{self, BoxRun};

const TASK: &str = "Fix the failing test: w1 and w2 are your workers here; the box's workspace is w2's to fix.";
const CLOSE: &str = "Read w2's results and pull.";

fantastic_team_e2e::probe!("precreated_1_2", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    if let Some(why) = ssh::why_not() {
        return Err(format!("SKIP: {why}").into());
    }
    let n = ssh::lane_counts(t);
    let mut b = BoxRun::start(t, "box", true).await?;
    let before = scenarios::precreate(t, v, &scenarios::ONE_TWO).await?;
    b.publish(t)?;
    b.bind(t, &[])?;
    // message 1: the lead's turns up to its first `done`, w1's and w2's
    let script = t.model().script();
    let main_one = script.iter().filter(|x| x["lane"].as_str().unwrap_or("main") == "main").position(|x| x["calls"][0]["name"] == "done").map_or(0, |i| i + 1);
    let (w1, w2) = (n.get("w1").copied().unwrap_or(0), n.get("w2").copied().unwrap_or(0));
    let ok = ssh::hand(t, LEAD, TASK, Some(main_one + w1 + w2), 240.0).await && ssh::wait_lanes(t, &[("main", main_one), ("w1", w1), ("w2", w2)], 240.0).await;
    v.check("1: the scripted model played the lead's first message, w1's fix and w2's fix", ok, format!("served {}, cursors {:?}", t.model().served(), t.model().cursor()));
    let lanes = t.model().request_lanes();
    v.check("each worker asked the model, both here (w1, and w2 for the box)", ["w1", "w2"].iter().all(|l| lanes.iter().any(|x| x == l)), format!("{lanes:?}"));
    ssh::box_runs_ok(t, v, "w2");
    v.check("the box clone's last commit is w2's fix, made there", b.box_head() == "Fix mul", b.box_head());
    let ok = ssh::hand(t, LEAD, CLOSE, None, 240.0).await;
    let m = t.model().clone();
    v.check("2: the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    v.check("w2's results are its history here (its ssh runs, in the lead's next turn)", ssh::came_back(t, Some("w2"), "<command>ssh</command>", "w2 history"), "");
    scenarios::precreated_end(t, v, &before).await;
    cli::check_ins_played(t, v, &["main"]).await;
    b.end(t, v, "", true, true).await;
    b.removed(v, "");
    Ok(())
}

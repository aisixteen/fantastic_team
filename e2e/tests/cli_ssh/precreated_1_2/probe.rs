//! cli_ssh/precreated_1_2: the lead, w1 and w2 on the master (and w3, the backend of the call in
//! flight when the tunnel breaks). w1 fixes adder.py and pushes; the remote agent (the work program
//! in the box) sends w2 its work and watches it; w2's turn runs on the master, its tools the box's
//! exec agent. Then the operator's reconnect phase; the lead reads w2's conversation and closes.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::ssh::{self, BoxRun};

const TASK: &str = "Fix the failing test: w1 and w2 are your workers here; the box's workspace is w2's to fix, asked by the remote.";
const CLOSE: &str = "Close the remote: delete the bridge, stop the remote kernel and the tunnel, and pull.";

fantastic_team_e2e::probe!("precreated_1_2", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    if let Some(why) = ssh::why_not() {
        return Err(format!("SKIP: {why}").into());
    }
    let n = ssh::lane_counts(t);
    let mut b = BoxRun::start(t, "box", true).await?;
    scenarios::precreate(t, v, &scenarios::ONE_TWO).await?;
    cli::make_agent(t, "w3", LEAD, &[(EXEC, &["*"])]).await?;
    let before = cli::tree(t.team()).await;
    b.publish(t)?;
    b.bind(t, &[]).await?;
    // message 1: the lead's turns up to its first `done`, w1's and w2's
    let script = t.model().script();
    let main_one = script.iter().filter(|x| x["lane"].as_str().unwrap_or("main") == "main").position(|x| x["calls"][0]["name"] == "done").map_or(0, |i| i + 1);
    let (w1, w2) = (n.get("w1").copied().unwrap_or(0), n.get("w2").copied().unwrap_or(0).saturating_sub(1));
    let ok = ssh::hand(t, LEAD, TASK, Some(main_one + w1 + w2), 240.0).await && ssh::wait_lanes(t, &[("main", main_one), ("w1", w1), ("w2", w2)], 240.0).await;
    v.check("1: the scripted model played the lead's first message, w1's fix and w2's fix", ok, format!("served {}, cursors {:?}", t.model().served(), t.model().cursor()));
    let lanes = t.model().request_lanes();
    v.check("each worker asked the model, both on the master (w1, and w2 for the remote)", ["w1", "w2"].iter().all(|l| lanes.iter().any(|x| x == l)), format!("{lanes:?}"));
    v.check("the remote work ran through the bridge: the work program exited 0", ssh::came_back(t, None, "<exit_code>0</exit_code>", None), format!("{:?}", ssh::forward_replies(t).last()));
    b.check_stream(v, "w2", "w2", "");
    v.check(
        "w2 took the remote's hand-off, a message headed [from remote] (team#290)",
        t.model().raw_bodies().iter().any(|x| x.contains("[from remote]") && x.contains("[lane:w2]")),
        "no request of w2 holds a message headed [from remote]",
    );
    ssh::reconnect_phase(t, &b, v, "w2", "w3").await?;
    let ok = ssh::hand(t, LEAD, CLOSE, None, 240.0).await;
    let m = t.model().clone();
    v.check("2: the scripted model played every turn, none past the end", ok && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    v.check("w2's results are its history on the master (its calls through the bridge, in the lead's next turn)", ssh::came_back(t, Some("w2"), "<target_id>remote</target_id>", Some("w2 history")), "");
    scenarios::precreated_end(t, v, &before).await;
    cli::check_ins_played(t, v, &["main"]).await;
    b.end(t, v, &[], "", true, &[("w2", "w2"), ("b", "master")], true).await;
    b.removed(v, "");
    Ok(())
}

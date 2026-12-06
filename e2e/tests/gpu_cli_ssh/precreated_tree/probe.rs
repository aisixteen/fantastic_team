//! gpu_cli_ssh/precreated_tree: the lead, one sub-lead `s1` and its two workers `w1` and `w2` (4 agents); `w2` works on the clean box with ssh through its host exec.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("precreated_tree", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    gpu::ssh_precreated_run(t, v, "precreated_tree", &scenarios::TREE).await
}

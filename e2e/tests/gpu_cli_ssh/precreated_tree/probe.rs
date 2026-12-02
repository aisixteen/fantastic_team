//! gpu_cli_ssh/precreated_tree: `cli_ssh/precreated_tree` on a real model: `s2` has `w2` do the box's work with
//! ssh through its host exec; the box told in plain words. Run by hand.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("precreated_tree", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    gpu::ssh_precreated_run(t, v, "precreated_tree", &scenarios::TREE).await
}

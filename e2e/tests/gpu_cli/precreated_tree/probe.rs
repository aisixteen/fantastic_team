//! gpu_cli/precreated_tree: `cli/precreated_tree` on a real model. Run by hand.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("precreated_tree", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    gpu::precreated_run(t, v, "precreated_tree", &scenarios::TREE).await
}

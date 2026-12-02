//! gpu_cli_ssh/precreated_tree: `cli_ssh/precreated_tree` on a real model: the remote asks `s2` (a backend on the
//! master) for the box's work; the box and the wiring told in plain words. Run by hand.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("precreated_tree", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    gpu::ssh_precreated_run(t, v, "precreated_tree", &scenarios::TREE, "s2").await
}

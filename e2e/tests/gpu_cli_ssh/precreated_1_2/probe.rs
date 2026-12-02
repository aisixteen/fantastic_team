//! gpu_cli_ssh/precreated_1_2: `cli_ssh/precreated_1_2` on a real model: the remote asks `w2` (a backend on the
//! master) for the box's work; the box and the wiring told in plain words. Run by hand.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("precreated_1_2", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    gpu::ssh_precreated_run(t, v, "precreated_1_2", &scenarios::ONE_TWO, "w2").await
}

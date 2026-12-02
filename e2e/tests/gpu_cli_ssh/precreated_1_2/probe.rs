//! gpu_cli_ssh/precreated_1_2: `cli_ssh/precreated_1_2` on a real model: `w2` does the box's work with ssh
//! through its host exec; the box told in plain words. Run by hand.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("precreated_1_2", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    gpu::ssh_precreated_run(t, v, "precreated_1_2", &scenarios::ONE_TWO).await
}

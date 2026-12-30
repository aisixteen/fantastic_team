//! gpu_cli/precreated_1_2: `cli/precreated_1_2` on a real model. Run by hand.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("precreated_1_2", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    gpu::precreated_run(t, v, "precreated_1_2", &scenarios::ONE_TWO).await?;
    gpu::second_task(t, v, "w1").await
}

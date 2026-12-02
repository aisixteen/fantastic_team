//! gpu_cli_ssh/lead_spawns_two: `cli_ssh/lead_spawns_two` on a real model: the box and the wiring told in plain words.
//! Run by hand.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("lead_spawns_two", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    gpu::ssh_spawn_run(t, v, "lead_spawns_two").await
}

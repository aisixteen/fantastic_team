//! gpu_cli_ssh/leads_spawn_leads: `cli_ssh/leads_spawn_leads` on a real model: the box and the wiring told in plain words.
//! Run by hand.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("leads_spawn_leads", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    gpu::ssh_spawn_run(t, v, "leads_spawn_leads").await
}

//! gpu_cli_ssh/leads_create_leads: `cli_ssh/leads_create_leads` on a real model: the box and the wiring told in plain words.
//! Run by hand.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("leads_create_leads", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    gpu::ssh_create_run(t, v, "leads_create_leads").await
}

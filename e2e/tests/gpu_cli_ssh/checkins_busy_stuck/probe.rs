//! gpu_cli_ssh/checkins_busy_stuck: `cli_ssh/checkins_busy_stuck` on a real model: the box and
//! the wiring told in plain words. The scripted verdicts (a slow sub-lead left alone, an idle
//! one stopped) need scripted timing and are not asserted. Run by hand.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("checkins_busy_stuck", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    gpu::ssh_create_run(t, v, "checkins_busy_stuck").await
}

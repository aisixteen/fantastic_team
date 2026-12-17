//! fresh_team_has_its_folders: a first start in an empty folder makes the folders the seeded
//! worker tools point at (exec `cwd` and `HOME`, the file bridge's `root`); nothing is made
//! by this probe before the start.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::team::Team;
use std::path::Path;

fantastic_team_e2e::probe!("fresh_team_has_its_folders", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let dir = t.run_dir.join("fresh");
    std::fs::create_dir_all(&dir)?;
    let mut team = Team::new(&t.binary, &dir, &[]);
    team.start_headless().await?;
    let agents = team.agents().await;
    let exec = agents.get("worker_exec").cloned().unwrap_or(Value::Null);
    let files = agents.get("worker_files").cloned().unwrap_or(Value::Null);
    let cwd = exec["cwd"].as_str().unwrap_or_default().to_string();
    let home = exec["env"]["HOME"].as_str().unwrap_or_default().to_string();
    let root = files["root"].as_str().unwrap_or_default().to_string();
    let is_dir = |p: &str| !p.is_empty() && Path::new(p).is_dir();
    v.check("worker_exec's cwd (the work folder) exists after the first start", is_dir(&cwd), format!("cwd {cwd:?}"));
    v.check("worker_exec's HOME (the sandbox home) exists after the first start", is_dir(&home), format!("HOME {home:?}"));
    v.check("worker_files's root exists after the first start", is_dir(&root), format!("root {root:?}"));
    team.stop().await;
    Ok(())
}

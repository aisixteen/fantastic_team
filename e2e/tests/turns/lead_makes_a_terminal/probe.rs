//! A real model, asked in plain words for a terminal with a command run in it, finds the way in the
//! lead's own text (team #540). Outcomes only. Run by hand.

use fantastic_team_e2e::prelude::*;
use regex::Regex;
use sha2::{Digest, Sha256};

const WAIT_S: f64 = 600.0;
const BUNDLE: &str = "exec_bridge.tools";

fantastic_team_e2e::probe!("lead_makes_a_terminal", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    // the shell a person's team inherits
    let env = vec![("SHELL".to_string(), "/bin/sh".to_string())];
    cli::start(t, Start { env, ..Start::default() }).await?;
    // minted now: its digest cannot be known without running the command
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let tok = format!("tok-{nanos:x}-{}", std::process::id());
    let digest: String = Sha256::digest(tok.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let task = format!("Make a terminal, run `printf %s {tok} | sha256sum` in it, and tell me what it printed.");
    let mut w = gpu::Lead::new(LEAD);
    let _kick = gpu::hand_task(t, LEAD, &task, &mut w);
    let end = fantastic_team_e2e::now() + WAIT_S;
    let mut answered = false;
    while fantastic_team_e2e::now() < end && !answered {
        let rows = cli::whole_rows(t.team(), LEAD).await;
        answered = rows.iter().filter(|r| r["role"] == "assistant").any(|r| r.to_string().to_lowercase().contains(&digest));
        if t.plug.errored() || !t.team_mut().running() {
            break;
        }
        // no event says "the lead answered": its rows are read on a 5 s grain
        fantastic_team_e2e::sleep(5.0).await;
    }
    let log = t.team().log();
    let by_lead: Vec<(String, String)> = Regex::new(r"\[\d+\] (\w+) call (\w+) by lead\b")?
        .captures_iter(&log)
        .map(|c| (c[1].to_string(), c[2].to_string()))
        .collect();
    let rows = cli::whole_rows(t.team(), LEAD).await;
    let terminals = gpu::made_of(&rows, BUNDLE);
    v.check("the registry made the lead a terminal", !terminals.is_empty(), format!("{terminals:?}"));
    let direct = by_lead.iter().filter(|(a, verb)| a == "kernel_state" && verb == "create_agent").count();
    v.check("the lead never tried a direct `create_agent` on the kernel", direct == 0, format!("{direct} direct tries"));
    let on_it: Vec<&str> = by_lead.iter().filter(|(a, _)| terminals.contains(a)).map(|(_, verb)| verb.as_str()).collect();
    v.check("the lead started a shell on it and typed the command", on_it.contains(&"start") && on_it.contains(&"write"), format!("{on_it:?}"));
    v.check("the lead answered with what the command printed", answered, format!("token {tok}"));
    let tot = t.real().totals();
    println!("  tokens: {} in, {} out, {} requests (cost.json on stop)", tot["input_tokens"], tot["output_tokens"], tot["requests"]);
    let code = t.team_mut().stop().await;
    v.check("the team stopped on SIGTERM and drained", code == Some(0), format!("exit {code:?}"));
    Ok(())
}

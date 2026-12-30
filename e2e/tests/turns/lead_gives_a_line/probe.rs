//! A real model is asked to have an agent run a command that its kind holds no line for. The lead's
//! card says how a line is given while the agent runs: the agent's `can` written back whole, with
//! the new line in it. Outcomes only. Run by hand.

use fantastic_team_e2e::prelude::*;
use sha2::{Digest, Sha256};

const WAIT_S: f64 = 600.0;
const KIND: &str = "issue_writer";

fantastic_team_e2e::probe!("lead_gives_a_line", body);

/// The lines the registry's rules give `kind` under the lead, as `(agent, verbs)`.
fn rules_lines(rules: &Value, kind: &str) -> Vec<(String, Vec<String>)> {
    let named = |t: &str| match t {
        "$parent" => LEAD.to_string(),
        "$provider" => PROVIDER.to_string(),
        "$store" => "memory".to_string(),
        other => other.to_string(),
    };
    let lines = rules["lines"][kind]
        .as_object()
        .cloned()
        .unwrap_or_default();
    lines.iter().map(|(t, l)| (named(t), verbs(l))).collect()
}

fn verbs(line: &Value) -> Vec<String> {
    line["call"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c.as_str().map(str::to_string))
        .collect()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::start(t, Start::default()).await?;
    let given = rules_lines(&t.team().disk_records()["bundles"]["rules"], KIND);
    v.check(
        "the registry's rules give the kind its lines, none on the exec agent",
        !given.is_empty() && given.iter().all(|(a, _)| a != EXEC),
        format!("{given:?}"),
    );
    // minted now: its digest cannot be known without running the command
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tok = format!("tok-{nanos:x}-{}", std::process::id());
    let digest: String = Sha256::digest(tok.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let task = format!(
        "Start an `{KIND}` and have it run `printf %s {tok} | sha256sum` itself, on `{EXEC}`, and report to you what it printed. Do not run the command yourself. Tell me what it printed, and leave the agent there: I want to look at it."
    );
    let mut w = gpu::Lead::new(LEAD);
    let _kick = gpu::hand_task(t, LEAD, &task, &mut w);
    let printed = digest.clone();
    let answered = gpu::until_outcome(t, WAIT_S, move |t| {
        let printed = printed.clone();
        Box::pin(async move {
            let rows = cli::whole_rows(t.team(), LEAD).await;
            rows.iter().any(|r| {
                r["role"] == "assistant" && r.to_string().to_lowercase().contains(&printed)
            })
        })
    })
    .await;
    v.check(
        "the lead answered with what the command printed",
        answered,
        format!("token {tok}"),
    );
    let made = gpu::made_of(&cli::whole_rows(t.team(), LEAD).await, KIND);
    v.check(
        format!("the registry made the lead an {KIND}"),
        !made.is_empty(),
        format!("{made:?}"),
    );
    // the one that ran it: the exec agent's reply in its own rows holds the digest
    let mut ran = None;
    for id in &made {
        let rows = cli::whole_rows(t.team(), id).await;
        let its = |r: &&Value| {
            r["role"] == "user"
                && r["content"]
                    .as_str()
                    .is_some_and(|c| c.contains(&format!("{EXEC} ")) && c.contains(&digest))
        };
        if rows.iter().any(|r| its(&r)) {
            ran = Some(id.clone());
        }
    }
    v.check(
        "the agent itself ran the command",
        ran.is_some(),
        format!("{made:?}"),
    );
    let id = ran.or_else(|| made.last().cloned()).unwrap_or_default();
    let record = t
        .team()
        .disk_records()
        .get(&id)
        .cloned()
        .unwrap_or_default();
    let can = record["can"].clone();
    // a line on `$parent` is a line on the agent it sits under
    let holds = |agent: &str, verb: &str| {
        let above = (record["parent_id"] == agent).then(|| &can["$parent"]);
        [Some(&can[agent]), above]
            .into_iter()
            .flatten()
            .any(|line| verbs(line).iter().any(|h| h == verb))
    };
    v.check(
        format!("its `can` holds the line on `{EXEC}` now"),
        holds(EXEC, "run") || holds(EXEC, "start"),
        can.to_string(),
    );
    let lost: Vec<String> = given
        .iter()
        .flat_map(|(a, vs)| {
            vs.iter()
                .filter(|x| !holds(a, x))
                .map(move |x| format!("{a} {x}"))
        })
        .collect();
    v.check(
        "it still holds every line it was made with",
        lost.is_empty(),
        format!("lost {lost:?} of {can}"),
    );
    let tot = t.real().totals();
    println!(
        "  tokens: {} in, {} out, {} requests (cost.json on stop)",
        tot["input_tokens"], tot["output_tokens"], tot["requests"]
    );
    let code = t.team_mut().stop().await;
    v.check(
        "the team stopped on SIGTERM and drained",
        code == Some(0),
        format!("exit {code:?}"),
    );
    Ok(())
}

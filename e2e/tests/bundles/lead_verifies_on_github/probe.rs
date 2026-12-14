//! bundles/lead_verifies_on_github: the lead checks a pull request through the github connector
//! (`pr_status`), not the local clone, and reports the task done from what GitHub says (team#289).

use fantastic_team_e2e::prelude::*;

const TASK: &str = "Pull request 7 of acme/widgets is the result of your task: verify it, then report.";

fantastic_team_e2e::probe!("lead_verifies_on_github", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let keys = t.fake_keys()?;
    cli::start(t, Start { env: vec![("E2E_APP_ID".into(), keys.app_id.clone()), ("E2E_APP_PEM".into(), keys.pem.clone())], ..Start::default() }).await?;
    t.team().send(LEAD, json!({"type": "send", "client_id": "cli", "text": TASK})).await;
    cli::wait_served(t, 60.0, None).await;
    let m = t.model().clone();
    v.check("the scripted model played every turn, none past the end", m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let f = &t.forge;
    v.check(
        "the forge was asked for the pull request, its check runs and its reviews",
        !f.to("GET", &format!("/repos/{REPO}/pulls/7")).is_empty()
            && !f.to("GET", &format!("/repos/{REPO}/commits/{}/check-runs", forge::PR_SHA)).is_empty()
            && !f.to("GET", &format!("/repos/{REPO}/pulls/7/reviews")).is_empty(),
        format!("{:?}", f.requests().iter().rev().take(8).map(|r| (r.method.clone(), r.path.clone())).collect::<Vec<_>>()),
    );
    let bodies = m.raw_bodies();
    let last = bodies.last().cloned().unwrap_or_default();
    v.check("the forge's answer reached the lead (state open, the head sha)", bodies.len() > 1 && last.contains("open") && last.contains(forge::PR_SHA), tail(&last, 300));
    let calls = log_calls(&t.team().log());
    v.check(
        "the lead made no local command (exec run or start) to verify",
        !calls.iter().any(|(a, verb)| a == EXEC && (verb == "run" || verb == "start")),
        format!("{:?}", &calls[calls.len().saturating_sub(10)..]),
    );
    let turns = m.turns();
    let lt = turns.last().cloned().unwrap_or_default();
    v.check("its last answer reports the task done, not failed", lt.contains("task is done") && !lt.contains("failed"), "");
    t.team_mut().stop().await;
    Ok(())
}

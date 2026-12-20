//! A `pr_create` made again after a kill -9 answers the pull request the first one opened
//! (team #450): the forge holds one.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("kill_mid_pr_create", body);

/// The `number` in the lead's rows that answer a `pr_create`, in order.
async fn pr_numbers(t: &TeamCtx) -> Vec<u64> {
    let re = regex::Regex::new(r#""number"\s*:\s*(\d+)"#).expect("a valid pattern");
    cli::history_rows(t.team(), &t.lead)
        .await
        .iter()
        .filter(|r| r["role"] == "user")
        .filter_map(|r| r["head"].as_str().map(str::to_string))
        .filter(|h| h.contains("pr_create"))
        .filter_map(|h| re.captures(&h).and_then(|c| c[1].parse().ok()))
        .collect()
}

/// Whether the records the setup wrote are on disk: the provider's endpoint, the forge
/// connector's forge and repo, and the lead's model. The kernel writes a record BEHIND its reply
/// to the update (its writer drains a moment later), so a kill -9 under load can land first and
/// the restart reads the shipped record (the connector's repos without the run's repo).
fn set_up_on_disk(t: &TeamCtx) -> bool {
    let disk = t.team().disk_records();
    let rec = |id: &str| disk.get(id).cloned().unwrap_or_default();
    let var = |k: &str| t.vars.get(k).cloned().unwrap_or_default();
    let endpoint = t.plug.ai_record().get("endpoint").cloned().unwrap_or_default();
    let (provider, github, lead) = (rec(PROVIDER), rec("github"), rec(LEAD));
    !endpoint.is_null()
        && provider["endpoint"] == endpoint
        && github["api_url"] == var("forge_url").as_str()
        && github["repos"].as_array().is_some_and(|r| r.iter().any(|x| x == REPO))
        && lead["model"] == var("model_name").as_str()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t, Boot::default()).await?;
    let played = cli::hand_over(t, "Open the draft pull request of team/issue-1.", 120.0, None, Some(2)).await;
    v.check("the first message played its pr_create and its done", played, format!("served {}", t.model().served()));
    v.check("the forge recorded one POST /pulls", t.forge.pulls().len() == 1, format!("{}", t.forge.pulls().len()));
    // the kill lands once the setup's records are on disk: a file event resumes the wait
    let state = t.team().state();
    let landed = fantastic_e2e::fswatch::until(&state, || set_up_on_disk(t), 60.0).await;
    let disk = t.team().disk_records();
    let field = |id: &str, k: &str| disk.get(id).map_or(Value::Null, |r| r[k].clone());
    v.check("the records the setup wrote are on disk before the kill", landed, format!("provider endpoint {} · github api_url {} repos {} · lead model {}", field(PROVIDER, "endpoint"), field("github", "api_url"), field("github", "repos"), field(LEAD, "model")));
    let code = t.team_mut().kill().await;
    v.check("the team was killed (SIGKILL, no drain)", code == Some(-9), format!("{code:?}"));
    t.team_mut().start_headless().await?;
    let played = cli::hand_over(t, "Your pass was cut by a restart: open the draft pull request of team/issue-1 again.", 120.0, None, None).await;
    let m = t.model().clone();
    v.check("the second message played its pr_create and its done", played && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    v.check("the forge still holds exactly one POST /pulls", t.forge.pulls().len() == 1, format!("{}", t.forge.pulls().len()));
    v.check("the forge holds one pull request", t.forge.prs().len() == 1, format!("{:?}", t.forge.prs().keys().collect::<Vec<_>>()));
    let numbers = pr_numbers(t).await;
    v.check(
        "both pr_create replies name the one pull request",
        numbers.len() == 2 && numbers[0] == numbers[1],
        format!("{numbers:?}"),
    );
    t.team_mut().stop().await;
    Ok(())
}

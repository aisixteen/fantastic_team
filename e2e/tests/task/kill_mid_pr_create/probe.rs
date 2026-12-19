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

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t, Boot::default()).await?;
    let played = cli::hand_over(t, "Open the draft pull request of team/issue-1.", 120.0, None, Some(2)).await;
    v.check("the first message played its pr_create and its done", played, format!("served {}", t.model().served()));
    v.check("the forge recorded one POST /pulls", t.forge.pulls().len() == 1, format!("{}", t.forge.pulls().len()));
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

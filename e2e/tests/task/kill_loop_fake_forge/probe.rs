//! A kill -9 at each point of a round, in a loop against the fake forge (team #450): after every
//! kill and restart no pull request, comment or task is lost or made twice, every boot is clean,
//! and the work completes.

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("kill_loop_fake_forge", body);

const BODY: &str = "Working on it: the draft pull request is open.";

/// Where a round's kill lands.
#[derive(Clone, Copy, Debug)]
enum Point {
    /// Once the forge recorded the round's first `POST /pulls` (the pull request made, the
    /// comment maybe not yet).
    AfterPull,
    /// Once the forge recorded a comment (the round's calls may still be out).
    AfterComment,
    /// Once the round's pass ended (its calls answered, its `done` played).
    AfterPass,
    /// Right after the boot, before the round's message.
    AtBoot,
}

/// Every point of a round, each once, in this order: the first two land while the round's
/// calls run, so the side effects are first made by a life that is then killed.
const POINTS: [Point; 4] = [Point::AfterPull, Point::AfterComment, Point::AfterPass, Point::AtBoot];

/// The comments that carry the round's body.
fn ours(t: &TeamCtx) -> usize {
    t.forge.comments().iter().filter(|(_, j)| j["body"] == BODY).count()
}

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

/// Whether the records the setup wrote are on disk (the kernel writes a record behind its reply
/// to the update): the provider's endpoint, the connector's forge and repo, the lead's model.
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

/// A round's message: the lead takes the issue, opens its draft pull request and tells the issue.
async fn ask(t: &TeamCtx, round: usize) -> bool {
    let text = if round == 0 {
        "Take issue 1, open its draft pull request from team/issue-1 and tell the issue.".to_string()
    } else {
        format!("Round {round}: your last pass may have been cut by a restart. Take issue 1, open its draft pull request from team/issue-1 and tell the issue.")
    };
    t.team().send(LEAD, json!({"type": "send", "client_id": "cli", "text": text})).await["status"] == "completed"
}

/// After a restart the lead's cut pass may run again by itself (a model request the kill cut is
/// re-asked): let it settle, then end a pass left between its work turn and its `done` (the
/// script alternates the two) so the next round starts on a work turn.
///
/// Team #506: the work turns are message turns (`"on_message": true` in `script.json`, see
/// `src/scripted.rs`), so a reply of a work turn's calls that lands after its pass ended plays
/// no turn while a work turn is next. Without that, those late replies took turns on their own,
/// the count here drifted after this realign, and the script ran out under load. `Go on.` is a
/// message, so it plays the `done` this realign waits for.
async fn realign(t: &TeamCtx) {
    let m = t.model().clone();
    cli::wait_model_quiet(&m, 2.0, 20.0).await;
    if m.served() % 2 == 1 {
        let upto = m.served() + 1;
        cli::hand_over(t, "Go on.", 60.0, None, Some(upto)).await;
    }
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t, Boot::default()).await?;
    let state = t.team().state();
    let landed = fantastic_e2e::fswatch::until(&state, || set_up_on_disk(t), 60.0).await;
    v.check("the records the setup wrote are on disk before the first kill", landed, "");
    let first_life = cli::ids(t.team()).await;
    let m = t.model().clone();
    for (round, point) in POINTS.iter().enumerate() {
        // read before the ask: the lead is woken before the send is acked, so its work
        // turn may reach the model before `ask` returns
        let at = m.served();
        let sent = match point {
            Point::AtBoot => true,
            _ => ask(t, round).await,
        };
        let reached = match point {
            Point::AfterPull => t.forge.until(|f| !f.pulls().is_empty(), 60.0).await,
            Point::AfterComment => t.forge.until(|f| f.comments().iter().any(|(_, j)| j["body"] == BODY), 60.0).await,
            Point::AfterPass => {
                let played = m.until(|m| m.served() >= at + 2, 60.0).await;
                cli::settle(t, 0.8, 2.0).await;
                played
            }
            Point::AtBoot => true,
        };
        let seen = format!("served {} · POST /pulls {} · comments {} · tasks {}", m.served(), t.forge.pulls().len(), ours(t), t.team().result("tasks", json!({"type": "list"})).await["tasks"].as_array().map_or(0, Vec::len));
        v.check(format!("round {round}: the kill point {point:?} was reached"), sent && reached, seen.clone());
        let code = t.team_mut().kill().await;
        v.check(format!("round {round}: killed with SIGKILL at {point:?} ({seen})"), code == Some(-9), format!("{code:?}"));
        let booted = t.team_mut().start_headless().await;
        let log = t.team().log();
        let back = if booted.is_ok() { cli::ids(t.team()).await } else { Default::default() };
        v.check(
            format!("round {round}: a clean boot after the kill (every agent back, no panic)"),
            booted.is_ok() && back == first_life && !log.contains("panicked"),
            format!("{:?} · {} agents of {} · {}", booted.as_ref().err().map(ToString::to_string), back.len(), first_life.len(), cut(&tail(&log, 300), 300)),
        );
        if booted.is_err() {
            return Ok(());
        }
        realign(t).await;
        v.check(format!("round {round}: at most one pull request, one comment and one task after the restart"), t.forge.prs().len() <= 1 && ours(t) <= 1 && t.team().result("tasks", json!({"type": "list"})).await["tasks"].as_array().map_or(0, Vec::len) <= 1, format!("prs {} · comments {}", t.forge.prs().len(), ours(t)));
    }
    // the last round runs to its end
    let at = m.served();
    let sent = ask(t, POINTS.len()).await;
    let played = cli::wait_served(t, 120.0, Some(at + 2)).await;
    v.check("the last round played its work turn and its done", sent && played, format!("served {} from {at}", m.served()));
    v.check("the forge got exactly one POST /pulls", t.forge.pulls().len() == 1, format!("{}", t.forge.pulls().len()));
    v.check("the forge holds one pull request, from team/issue-1", t.forge.prs().len() == 1 && t.forge.prs().values().all(|p| p.head == "team/issue-1"), format!("{:?}", t.forge.prs().keys().collect::<Vec<_>>()));
    v.check("the issue holds exactly one comment of the round", ours(t) == 1, format!("{}", ours(t)));
    let rows = t.team().result("tasks", json!({"type": "list"})).await["tasks"].as_array().cloned().unwrap_or_default();
    v.check("the registry holds exactly one task, the issue", rows.len() == 1 && rows[0]["id"] == "acme/widgets#1", format!("{rows:?}"));
    let numbers = pr_numbers(t).await;
    v.check("every pr_create reply the lead read names the one pull request", !numbers.is_empty() && numbers.iter().all(|n| Some(n) == numbers.first()), format!("{numbers:?}"));
    v.check("no request ran past the script", m.overrun() == 0, format!("overrun {}", m.overrun()));
    t.team_mut().stop().await;
    Ok(())
}

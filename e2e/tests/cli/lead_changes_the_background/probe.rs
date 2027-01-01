//! cli/lead_changes_the_background (#587): the person asks the lead for another background of the
//! page, then for the stock one back.

use fantastic_team_e2e::prelude::*;

const ANOTHER: &str = "isoline-ember";
/// What the scripted model plays for the first request: the list, the change, the answer.
const FIRST: usize = 3;

fantastic_team_e2e::probe!("lead_changes_the_background", body);

async fn picked(t: &TeamCtx) -> Value {
    t.team()
        .result("background", json!({"type": "reflect"}))
        .await
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::start(t, Start::default()).await?;
    let m = t.model().clone();
    let before = picked(t).await;
    let stock = before["list"][0]["name"].clone();
    v.check(
        "a new team shows the stock background",
        before["background"].is_null() && stock.is_string(),
        cut(&before.to_string(), 300),
    );
    t.team().send(LEAD, json!({"type": "send", "client_id": "cli", "text": "Put another background on the page."})).await;
    let ok = cli::wait_served(t, 45.0, Some(FIRST)).await;
    let now = picked(t).await;
    v.check(
        "the background the person asked for is set",
        ok && now["background"] == ANOTHER,
        cut(&now.to_string(), 120),
    );
    v.check(
        "the lead's model read the list",
        m.raw_bodies().get(1).is_some_and(|b| b.contains(ANOTHER)),
        format!("served {}", m.served()),
    );
    t.team()
        .send(
            LEAD,
            json!({"type": "send", "client_id": "cli", "text": "Put the stock background back."}),
        )
        .await;
    let ok = cli::wait_served(t, 45.0, None).await;
    let back = picked(t).await;
    v.check(
        "the stock background, the first of the list, is back",
        ok && back["background"] == stock,
        cut(&back.to_string(), 120),
    );
    v.check(
        "the scripted model played every turn, none past the end",
        m.consumed(),
        format!("served {} of {}", m.served(), m.turn_count()),
    );
    // the replies stand in the conversation; the card's own text speaks of refusals too
    let chat = |raw: &String| {
        serde_json::from_str::<Value>(raw).unwrap_or_default()["messages"].to_string()
    };
    let refused: Vec<String> = m
        .raw_bodies()
        .last()
        .map(chat)
        .into_iter()
        .filter(|c| c.contains("holds no") || c.contains("not_allowed"))
        .map(|c| tail(&c, 300))
        .collect();
    v.check(
        "no call of the lead was refused",
        refused.is_empty(),
        format!("{refused:?}"),
    );
    t.team_mut().stop().await;
    Ok(())
}

//! A lead whose pass has no model is asked once by the cadencer, then left alone until it has
//! one (team #524).

use fantastic_team_e2e::prelude::*;

fantastic_team_e2e::probe!("no_model_quiet", body);

const QUESTION: &str = "Check: is everything that was pending completed";
const NO_MODEL: &str = "No model id for this chat";

/// The cadencer's `status`.
async fn cadencer(t: &TeamCtx) -> Value {
    t.team().result("cadencer", json!({"type": "status"})).await
}

/// Wait until the cadencer has made `n` beats; whether it did.
async fn beats(t: &TeamCtx, n: u64) -> bool {
    for _ in 0..120 {
        if cadencer(t).await["ticks"].as_u64().unwrap_or(0) >= n {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    false
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t).await?;
    let lead = t.lead.clone();
    let db = t.run_dir.join(".fantastic").join("memory.db");
    let held = |needle: &str| scenarios::stored_holding(&db, &lead, needle);
    // while its setup asks, the setup would answer in place of a model
    v.check("the lead's chat is cleared, its setup over", cli::clear_the_lead(t).await, "");
    let model = t.team().agents().await[&lead]["model"].clone();
    v.check("the lead was set up with a model", model.as_str().is_some_and(|m| !m.is_empty()), model.to_string());
    let mut none = Map::new();
    none.insert("model".into(), json!(""));
    let cleared = team::update(t.team(), &lead, none).await;
    v.check("the lead's record names no model now", cleared.is_ok(), format!("{cleared:?}"));
    v.check("nothing asked the lead yet", held(QUESTION) == 0 && held(NO_MODEL) == 0, format!("{} {}", held(QUESTION), held(NO_MODEL)));

    let r = t.team().send("cadencer", json!({"type": "set", "cadence": 1})).await;
    v.check("the operator sets the cadence to 1s", r["status"] == "completed", r.to_string());
    v.check("the cadencer made six beats", beats(t, 6).await, cadencer(t).await.to_string());
    let st = t.team().result(&lead, json!({"type": "status"})).await;
    v.check("the lead's status says it has no model", st["no_model"] == true, st.to_string());
    let after = cadencer(t).await["ticks"].as_u64().unwrap_or(0) + 3;
    v.check("and three beats more", beats(t, after).await, cadencer(t).await.to_string());
    v.check("the lead was asked once", held(QUESTION) == 1, format!("{} questions stored", held(QUESTION)));
    v.check("one pass ended for want of a model", held(NO_MODEL) == 1, format!("{} failed passes stored", held(NO_MODEL)));
    let m = t.model().clone();
    v.check("the model got no request", m.served() == 0 && m.raw_bodies().is_empty() && m.notice_bodies().is_empty(), format!("served {}", m.served()));
    let st = cadencer(t).await;
    v.check("the cadencer sent one message in all those beats", st["digests_sent"] == 1 && st["delivery_errors"] == 0, st.to_string());

    // a model is set and the person writes: the lead answers, and the cadencer asks it again
    let mut set = Map::new();
    set.insert("model".into(), model);
    let back = team::update(t.team(), &lead, set).await;
    v.check("the model is set again", back.is_ok(), format!("{back:?}"));
    let played = cli::hand_over(t, "Say hello.", 120.0, None, None).await;
    v.check("the lead answered the person", played && m.consumed(), format!("served {} of {}", m.served(), m.turn_count()));
    let st = t.team().result(&lead, json!({"type": "status"})).await;
    v.check("the lead's status no longer says so", st.get("no_model").is_none(), st.to_string());
    let after = cadencer(t).await["ticks"].as_u64().unwrap_or(0) + 3;
    v.check("three beats later", beats(t, after).await, cadencer(t).await.to_string());
    v.check("the cadencer asked the lead again", held(QUESTION) >= 2, format!("{} questions stored", held(QUESTION)));
    v.check("no further pass failed for want of a model", held(NO_MODEL) == 1, format!("{}", held(NO_MODEL)));
    v.check("no request ran past the script", m.overrun() == 0, format!("overrun {}", m.overrun()));
    t.team_mut().stop().await;
    Ok(())
}

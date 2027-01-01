//! lead_set_up_in_its_chat: a fresh team's lead is put on its model by fantastic's setup, in its own
//! conversation; the workers it starts run on the same provider.

use fantastic_e2e::mocks::{Mock, Provider};
use fantastic_team_e2e::prelude::*;
use std::time::Duration;

fantastic_team_e2e::probe!("lead_set_up_in_its_chat", body);

/// The model the test server serves (no real model's name).
const MODEL: &str = "set-up-model";
/// What the setup's own try, the lead and the worker are answered.
const ANSWERS: [&str; 3] = ["ready", "LEAD-OK", "WORKER-OK"];
const WORKER: &str = "w_one";

/// The question `who` shows that is newer than `last`: its number, text and options.
async fn question(t: &TeamCtx, who: &str, last: i64) -> Option<(i64, String, Vec<String>)> {
    for _ in 0..150 {
        let r = t.team().result(who, json!({"type": "inquiries"})).await;
        let open = r["inquiries"].as_array().cloned().unwrap_or_default();
        let newest = open.iter().max_by_key(|q| q["re"].as_i64());
        if let Some(q) = newest.filter(|q| q["re"].as_i64() > Some(last)) {
            let options = q["options"].as_array().cloned().unwrap_or_default();
            return Some((
                q["re"].as_i64()?,
                q["text"].as_str().unwrap_or("").to_string(),
                options
                    .iter()
                    .filter_map(|o| o.as_str().map(str::to_string))
                    .collect(),
            ));
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    None
}

/// Whether `who`'s conversation holds `text` within half a minute.
async fn says(t: &TeamCtx, who: &str, text: &str) -> bool {
    for _ in 0..150 {
        let rows = cli::whole_rows(t.team(), who).await;
        if rows.iter().any(|r| r.to_string().contains(text)) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    false
}

async fn say(t: &TeamCtx, who: &str, text: &str, re: Option<i64>) -> Value {
    let mut p = json!({"type": "send", "client_id": "cli", "text": text});
    if let Some(re) = re {
        p["re"] = json!(re);
    }
    t.team().send(who, p).await
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let mock = Mock::start(Provider::Vllm, MODEL).await?;
    let dialect = fantastic_ai::dialect::for_model(MODEL, None);
    cli::start(t, Start::default()).await?;

    // 1. it asks, and the cadencer leaves it alone
    let first = question(t, LEAD, -1).await;
    v.check(
        "the setup speaks first in the lead's own chat",
        first
            .as_ref()
            .is_some_and(|q| q.1.contains("This chat has no AI yet")),
        format!("{first:?}"),
    );
    let on = json!({"type": "set", "enabled": true, "cadence": 1, "quiet": false});
    t.team().send("cadencer", on).await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    let beats = t.team().result("cadencer", json!({"type": "status"})).await;
    let rows = cli::whole_rows(t.team(), LEAD).await;
    let status = t.team().result(LEAD, json!({"type": "status"})).await;
    v.check(
        "the cadencer beats and sends the lead nothing while its setup asks",
        beats["ticks"].as_u64() >= Some(2)
            && status["no_model"] == json!(true)
            && !rows.iter().any(|r| r.to_string().contains("cadencer")),
        cut(&format!("{beats} {status} {rows:?}"), 1500),
    );
    t.team()
        .send("cadencer", json!({"type": "set", "enabled": false}))
        .await;

    // 2. the answers
    mock.reply(&[&dialect.render_text(ANSWERS[0])?]);
    let url = mock.url();
    let mut last = -1;
    let mut asked = Vec::new();
    for (wants, with) in [
        ("This chat has no AI yet", "I do it here"),
        ("Which provider?", "OpenAI-compatible server"),
        ("address of the server", url.as_str()),
        ("need a key", "1"),
        ("Which model?", MODEL),
        ("Settings?", "Keep as they are"),
        ("model", "Apply"),
    ] {
        let Some(q) = question(t, LEAD, last).await else {
            v.check(format!("it asks {wants:?}"), false, format!("{asked:?}"));
            return Ok(());
        };
        last = q.0;
        v.check(
            format!("it asks {wants:?}"),
            q.1.contains(wants),
            format!("{q:?}"),
        );
        let took = say(t, LEAD, with, Some(last)).await;
        if took["status"] != "completed" {
            v.check(
                format!("it takes {with:?}"),
                false,
                cut(&took.to_string(), 400),
            );
            return Ok(());
        }
        asked.push(q);
    }
    v.check(
        "the shipped provider, which has no address, is no choice",
        asked
            .get(1)
            .is_some_and(|q| !q.2.iter().any(|o| o.starts_with("Use "))),
        format!("{:?}", asked.get(1)),
    );
    let done = says(t, LEAD, "Done: `lead` runs on OpenAI-compatible server").await;
    let live = t.team().agents().await;
    v.check(
        "the lead runs on the provider the setup made",
        done && live[LEAD]["provider_id"] == "lead_provider"
            && live[LEAD]["model"] == MODEL
            && live
                .get("lead_provider")
                .is_some_and(|p| p["endpoint"] == url.as_str()),
        cut(&live[LEAD].to_string(), 600),
    );

    // 3. the lead's model answers from here on
    mock.reply(&[&dialect.render_text(ANSWERS[1])?]);
    say(t, LEAD, "Say that you are there.", None).await;
    v.check("the lead answers", says(t, LEAD, ANSWERS[1]).await, "");

    // 4. a worker of the lead's
    let create = fantastic_team_e2e::scripted::render_call(
        &json!({"target": "bundles", "type": "create", "args": {"bundle": "worker", "id": WORKER}}),
    )?;
    mock.reply(&[&create, &dialect.render_text("started")?]);
    say(t, LEAD, "Start a worker.", None).await;
    // the create ends after its reply, and maybe after the lead's word: its end is a message
    let up = says(t, LEAD, "started").await && says(t, LEAD, "[bundles create done]").await;
    let live = t.team().agents().await;
    let worker = live.get(WORKER).cloned().unwrap_or_default();
    v.check(
        "the worker takes the lead's provider, its line on it and the setup, and has its own robot",
        up && worker["provider_id"] == "lead_provider"
            && worker["can"].get("lead_provider").is_some()
            && worker["setup_aibackend_id"] == "setup"
            && worker["ui"]["robot"] == "worker",
        cut(&worker.to_string(), 900),
    );
    mock.reply(&[&dialect.render_text(ANSWERS[2])?]);
    say(t, WORKER, "Say that you are there.", None).await;
    v.check("the worker answers", says(t, WORKER, ANSWERS[2]).await, "");
    let again = t.team().send(WORKER, json!({"type": "setup"})).await;
    let q = question(t, WORKER, -1).await;
    v.check(
        "the setup opens in the worker's chat too",
        again["status"] == "completed" && q.is_some(),
        format!("{} {q:?}", cut(&again.to_string(), 300)),
    );
    t.team_mut().stop().await;
    mock.stop();
    Ok(())
}

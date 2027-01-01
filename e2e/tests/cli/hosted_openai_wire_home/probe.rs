//! hosted_openai_wire_home (team #510): a fresh home laid as the README documents for a hosted
//! OpenAI-wire model answers its first message through a scripted OpenAI-wire server, with the key
//! read from the environment.

use fantastic_e2e::mocks::{Mock, Provider};
use fantastic_team_e2e::prelude::*;
use std::time::Duration;

fantastic_team_e2e::probe!("hosted_openai_wire_home", body);

/// The model the test server serves (no real model's name).
const MODEL: &str = "hosted-wire-model";
/// The environment variable the README's key store reads.
const KEY_VAR: &str = "MODEL_API_KEY";
/// What the server answers the lead's first pass.
const ANSWER: &str = "HOSTED-OK";
/// The sampling values and the call form the records carry, as a model's card would give them.
const TEMPERATURE: f64 = 0.7;
const TOP_P: f64 = 0.9;
const FORM: &str = fantastic_ai::dialect::XML_ID;
/// The README's section the records come from.
const SECTION: &str = "### A hosted model on the OpenAI wire";

/// The yaml blocks of the README's section, in order, each as its record's fields, with the
/// example endpoint, host and model made the test server's.
fn documented(readme: &str, mock: &Mock) -> Result<Vec<Map<String, Value>>> {
    let at = readme
        .find(SECTION)
        .ok_or("the README has no hosted-model section")?;
    let rest = &readme[at + SECTION.len()..];
    let section = &rest[..rest
        .find("\n### ")
        .or_else(|| rest.find("\n## "))
        .unwrap_or(rest.len())];
    let mut out = Vec::new();
    for block in section.split("```yaml").skip(1) {
        let body = block.split("```").next().unwrap_or("");
        // the block is indented as a list item's: take its common indent off
        let indent = body
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.len() - l.trim_start().len())
            .min()
            .unwrap_or(0);
        let text: String = body
            .lines()
            .map(|l| l.get(indent..).unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n");
        let text = text
            .replace("https://api.example.com/v1", &mock.url())
            .replace("api.example.com", &mock.host())
            .replace("model: MODEL", &format!("model: {MODEL}"))
            .replace(": TEMPERATURE", &format!(": {TEMPERATURE}"))
            .replace(": TOP_P", &format!(": {TOP_P}"))
            .replace(": CALL_FORM", &format!(": {FORM}"));
        let v: Value = serde_yaml::from_str(&text)?;
        out.push(
            v.as_object()
                .cloned()
                .ok_or("a yaml block that is no map")?,
        );
    }
    Ok(out)
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let mock = Mock::start(Provider::Vllm, MODEL).await?;
    // a throwaway key, made from pieces: only it is taken
    let key = format!("{}-{}-{}", "e2e", "hosted", std::process::id());
    mock.require_key(Some(&key));
    // the answer as the model writes it: text and no call, which ends the pass
    let dialect = fantastic_ai::dialect::for_model(MODEL, Some(FORM));
    let answer = dialect.render_text(ANSWER)?;
    mock.reply(&[&answer]);
    // 1. the first run seeds the home (and the setup's sandbox), then stops before any message
    cli::start(
        t,
        Start {
            env: vec![(KEY_VAR.into(), key.clone())],
            ..Start::default()
        },
    )
    .await?;
    t.team_mut().stop().await;
    let seeded = t.team().disk_records();
    v.check(
        "a fresh home comes up with the blueprint's provider, and a lead on no provider and no model",
        seeded
            .get(PROVIDER)
            .is_some_and(|p| p["handler_module"] == "anthropic_backend.tools")
            && seeded
                .get(LEAD)
                .is_some_and(|l| {
                    ["provider_id", "model"]
                        .iter()
                        .all(|k| l.get(*k).is_none_or(Value::is_null))
                }),
        format!(
            "{:?}",
            seeded.get(PROVIDER).map(|p| p["handler_module"].clone())
        ),
    );
    // 2. the records, as the README lays them
    let readme = std::fs::read_to_string(fantastic_team_e2e::repo().join("README.md"))?;
    let blocks = documented(&readme, &mock)?;
    v.check(
        "the README documents three records (the provider, its key store, the lead's provider and model)",
        blocks.len() == 3,
        format!("{} yaml blocks", blocks.len()),
    );
    if blocks.len() != 3 {
        return Ok(());
    }
    let (provider, store, lead) = (&blocks[0], &blocks[1], &blocks[2]);
    t.team().lay_record(PROVIDER, provider)?;
    let state = t.team().state();
    let dir = state
        .join("agents")
        .join(PROVIDER)
        .join("agents")
        .join(store["id"].as_str().unwrap_or("provider_keys"));
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("agent.yaml"),
        serde_yaml::to_string(&Value::Object(store.clone()))?,
    )?;
    t.team().lay_record(LEAD, lead)?;
    // 3. the next start runs on them, the key in its environment
    let args = t.team().args.clone();
    t.team_mut().start(&args).await?;
    let disk = t.team().disk_records();
    v.check(
        "the provider runs on the laid bundle, endpoint and model, its key store under it",
        disk.get(PROVIDER).is_some_and(|p| {
            p["handler_module"] == "openai_backend.tools"
                && p["endpoint"] == mock.url().as_str()
                && p["model"] == MODEL
        }) && disk
            .get("provider_keys")
            .is_some_and(|s| s["parent_id"] == PROVIDER),
        format!("{:?}", disk.get(PROVIDER)),
    );
    let sent = t
        .team()
        .send(
            LEAD,
            json!({"type": "send", "client_id": "cli", "text": "Say that you are there."}),
        )
        .await;
    v.check(
        "the lead took its first message",
        sent["status"] == "completed",
        cut(&sent.to_string(), 300),
    );
    let passed = mock
        .until(|m| m.pass_count() >= 1, Duration::from_secs(60))
        .await;
    let pass = mock.passes().first().cloned();
    v.check(
        "the server got the lead's pass for the laid model, with the key from the environment",
        passed
            && pass.as_ref().is_some_and(|p| {
                p.path.ends_with("/chat/completions")
                    && p.key.as_deref() == Some(key.as_str())
                    && p.body_or_empty()["model"] == MODEL
                    && p.answered == 200
            }),
        format!(
            "{:?}",
            pass.map(|p| (p.body_or_empty()["model"].clone(), p.path, p.answered))
        ),
    );
    let body = mock
        .passes()
        .first()
        .map(|p| p.body_or_empty())
        .unwrap_or_default();
    // the calls the how-to shows, as the lead's own form reads them: in another form they are none
    let shown = body["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|m| match &m["content"] {
            Value::Array(blocks) => blocks.iter().filter_map(|b| b["text"].as_str()).collect(),
            text => Vec::from_iter(text.as_str()),
        })
        .flat_map(|text| dialect.read(text))
        .filter(|p| matches!(p.what, fantastic_ai::dialect::What::Calls(_)))
        .count();
    v.check(
        "the request carries the documented sampling values, and its how-to the lead's call form",
        body["temperature"] == json!(TEMPERATURE)
            && body["top_p"] == json!(TOP_P)
            && shown > 0,
        format!(
            "temperature {} top_p {} calls shown {shown}",
            body["temperature"], body["top_p"]
        ),
    );
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    let answered = loop {
        let rows = cli::history_rows(t.team(), LEAD).await;
        if rows.iter().any(|r| r.to_string().contains(ANSWER)) {
            break true;
        }
        if tokio::time::Instant::now() > deadline {
            break false;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    v.check(
        "the lead's history holds the hosted model's answer",
        answered,
        "",
    );
    let refused = t.team().log().contains("No model id for this chat");
    v.check("no pass was refused for a missing model", !refused, "");
    t.team_mut().stop().await;
    mock.stop();
    Ok(())
}

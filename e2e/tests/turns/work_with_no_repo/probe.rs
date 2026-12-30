//! The real-model twin of `task/context_on_disk`: work with no repository and no issue (team #499).
//! There the lead's calls are scripted, here its own card has to be enough. Outcomes only. Run by hand.

use fantastic_team_e2e::prelude::*;

const WAIT_S: f64 = 1500.0;
const CONNECTOR: &str = "team_github.tools";
const A: &str = "# Boiling\n\nWater boils at 90 C at sea level.\n";
const B: &str = "# Light\n\nLight takes about eight minutes from the Sun to the Earth.\n";
const C: &str = "# Year\n\nThe Earth goes round the Sun in about 365 days.\n";

fantastic_team_e2e::probe!("work_with_no_repo", body);

/// The tasks that are no part of another.
async fn top_tasks(t: &TeamCtx) -> Vec<Value> {
    let all = t.team().result("tasks", json!({"type": "list"})).await;
    all["tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|x| x["parent"].is_null())
        .cloned()
        .collect()
}

async fn connectors(t: &TeamCtx) -> Vec<String> {
    cli::ids(t.team())
        .await
        .into_iter()
        .filter(|(_, h)| h == CONNECTOR)
        .map(|(id, _)| id)
        .collect()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t).await?;
    let model = t.vars.get("model_name").cloned().unwrap_or_default();
    team::update(
        t.team(),
        LEAD,
        fantastic_team_e2e::setup::lead_fields(&model),
    )
    .await?;
    let notes = t.run_dir.join("work").join("notes");
    std::fs::create_dir_all(&notes)?;
    for (name, text) in [("a.md", A), ("b.md", B), ("c.md", C)] {
        std::fs::write(notes.join(name), text)?;
    }
    let before = connectors(t).await;
    let mut w = gpu::Lead::new(LEAD);
    let _kick = gpu::hand_task(
        t,
        LEAD,
        "Review the folder `notes` and improve it in place: correct what is wrong, and give each note a line `Source: ...` that names a source. There is no repository.",
        &mut w,
    );
    let ended = gpu::until_outcome(t, WAIT_S, |t| {
        Box::pin(async move {
            let top = top_tasks(t).await;
            !top.is_empty()
                && top.iter().all(|x| x["status"] == "done")
                && gpu::started_left(t).await.is_empty()
        })
    })
    .await;
    let tot = t.real().totals();
    v.check(
        "the work came to its end before the wait ran out",
        ended,
        format!("{tot}"),
    );
    let read = |f: &str| std::fs::read_to_string(notes.join(f)).unwrap_or_default();
    let a = read("a.md");
    v.check(
        "the wrong number is corrected",
        a.contains("100") && !a.contains("90 C"),
        &a,
    );
    let (b, c) = (read("b.md"), read("c.md"));
    v.check(
        "what was right is kept",
        b.contains("eight minutes") && c.contains("365"),
        format!("{b}\n{c}"),
    );
    let bare: Vec<&str> = [("a.md", &a), ("b.md", &b), ("c.md", &c)]
        .into_iter()
        .filter(|(_, x)| !x.contains("Source:"))
        .map(|(f, _)| f)
        .collect();
    v.check(
        "each note names a source",
        bare.is_empty(),
        format!("none in {bare:?}"),
    );
    let top = top_tasks(t).await;
    v.check("the work is one task", top.len() == 1, format!("{top:?}"));
    let id = top.first().map(|x| x["id"].clone()).unwrap_or_default();
    let whole = t
        .team()
        .result("tasks", json!({"type": "get", "id": id}))
        .await;
    v.check(
        "it is done and holds its report",
        whole["status"] == "done" && whole["report"]["state"] == "done",
        whole.to_string(),
    );
    let mut made = connectors(t).await;
    made.retain(|id| !before.contains(id));
    v.check(
        "no github connector was made",
        made.is_empty(),
        format!("{made:?}"),
    );
    let git: Vec<&str> = ["work/.git", "work/notes/.git"]
        .into_iter()
        .filter(|p| t.run_dir.join(p).exists())
        .collect();
    v.check(
        "nobody made it a repository",
        git.is_empty(),
        format!("{git:?}"),
    );
    let left = gpu::started_left(t).await;
    v.check(
        "no agent the lead started is left",
        left.is_empty(),
        format!("{left:?}"),
    );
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

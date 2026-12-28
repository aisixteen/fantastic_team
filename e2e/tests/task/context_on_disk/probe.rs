//! Work with no repository and no issue (team #499): a folder in the work folder and what the
//! person wants of it.
//!
//! The shipped tree and a provider; no forge is set up and no GitHub key is named. The person
//! puts a folder with two files in the work folder and asks the lead for a review of it. The
//! scripted lead looks at the folder, adds the work to `tasks` itself (the person's line as its
//! `source`, itself as holder, `running`), adds a part per file, starts two workers and takes a
//! part for each; asked by the cadencer whether everything pending is completed, it goes on and
//! hands the parts out. Each worker reads and writes its file through `worker_files`, runs its
//! check through `worker_exec` and reports; the lead reads the file, records the part and deletes
//! the worker, then records the whole task `done` with its report.

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::scripted::digest_holds;

fantastic_team_e2e::probe!("context_on_disk", body);

const TASK: &str = "notes-review";
const SOURCE: &str = "folder notes: review it and name a source for each note";
const CHECK: &str = "Check: is everything that was pending completed, by you and by your workers?";
const END: &str = "ALL-COMPLETED";
const A: &str = "# Boiling\n\nWater boils at 100 C at sea level.\n\nSource: a physics handbook.\n";
const B: &str = "# Light\n\nLight takes about eight minutes from the Sun to the Earth.\n\nSource: an astronomy handbook.\n";

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t).await?;
    // the person's part: the lead's model, the folder with its two files, a short cadence
    let model = t.vars.get("model_name").cloned().unwrap_or_default();
    team::update(
        t.team(),
        LEAD,
        fantastic_team_e2e::setup::lead_fields(&model),
    )
    .await?;
    let notes = t.run_dir.join("work").join("notes");
    std::fs::create_dir_all(&notes)?;
    std::fs::write(
        notes.join("a.md"),
        "# Boiling\n\nWater boils at 90 C at sea level.\n",
    )?;
    std::fs::write(
        notes.join("b.md"),
        "# Light\n\nLight takes about eight minutes from the Sun to the Earth.\n",
    )?;
    let before = cli::ids(t.team()).await;
    let set = t
        .team()
        .send("cadencer", json!({"type": "set", "cadence": 1}))
        .await;
    v.check(
        "the person sets the cadence to 1s",
        set["result"]["cadence"] == 1,
        set.to_string(),
    );
    let played = cli::hand_over(
        t,
        "Review the folder `notes` and improve it: correct what is wrong, and name a source for each note. There is no repository.",
        180.0,
        None,
        None,
    )
    .await;
    let m = t.model().clone();
    v.check(
        "the scripted model played every turn, none past the end",
        played && m.consumed(),
        format!("served {} of {}", m.served(), m.turn_count()),
    );
    let team = t.team();
    let seen = log_calls(&team.log());
    let wanted = [
        ("tasks", "add"),
        ("bundles", "create"),
        ("worker_files", "write"),
        ("worker_exec", "run"),
        ("tasks", "status"),
        ("tasks", "report"),
        ("kernel_state", "delete_agent"),
    ];
    v.check(
        "the rows show the calls in order",
        team::in_order(&seen, &wanted),
        format!("{:?}", &seen[seen.len().saturating_sub(40)..]),
    );
    // no repository: the lead and its workers call no agent on a git or github connector and
    // make none (the log names each call's caller: `[n] <agent> call <verb> by <caller>`)
    let after = cli::ids(team).await;
    let connectors: Vec<&String> = after
        .iter()
        .filter(|(_, h)| h.as_str() == "team_git.tools" || h.as_str() == "team_github.tools")
        .map(|(id, _)| id)
        .collect();
    let log = team.log();
    let theirs: Vec<(&str, &str, &str)> = log
        .lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            match w.as_slice() {
                [_, to, "call", verb, "by", who] if [LEAD, "w_a", "w_b"].contains(who) => {
                    Some((*to, *verb, *who))
                }
                _ => None,
            }
        })
        .collect();
    let called: Vec<&(&str, &str, &str)> = theirs
        .iter()
        .filter(|(to, verb, _)| {
            connectors.iter().any(|c| c.as_str() == *to) || *verb == "create_agent"
        })
        .collect();
    v.check(
        "the lead and its workers called no git or github connector and made no `create_agent`",
        theirs
            .iter()
            .any(|(to, verb, who)| (*to, *verb, *who) == ("tasks", "add", LEAD))
            && called.is_empty(),
        format!("{} calls of theirs; {called:?}", theirs.len()),
    );
    let made: Vec<&String> = connectors
        .iter()
        .copied()
        .filter(|id| !before.contains_key(*id))
        .collect();
    v.check(
        "no connector was made",
        made.is_empty(),
        format!("{made:?}"),
    );
    // the files, changed in place
    let read = |f: &str| std::fs::read_to_string(notes.join(f)).unwrap_or_default();
    v.check(
        "notes/a.md holds what its worker wrote",
        read("a.md") == A,
        read("a.md"),
    );
    v.check(
        "notes/b.md holds what its worker wrote",
        read("b.md") == B,
        read("b.md"),
    );
    // the work, in `tasks`
    let whole = team
        .result("tasks", json!({"type": "get", "id": TASK}))
        .await;
    v.check(
        "the task is done, its source the person's line",
        whole["status"] == "done" && whole["source"] == SOURCE,
        whole.to_string(),
    );
    v.check(
        "it holds its report and the lead in its history",
        whole["report"]["state"] == "done"
            && whole["report"]["from"] == LEAD
            && whole["history"].to_string().contains("\"lead\""),
        whole.to_string(),
    );
    let parts = team
        .result("tasks", json!({"type": "list", "parent": TASK}))
        .await;
    let parts = parts["tasks"].as_array().cloned().unwrap_or_default();
    let part = |id: &str, w: &str| {
        parts.iter().any(|p| {
            p["id"] == id
                && p["status"] == "done"
                && p["report"]["from"] == w
                && p["history"].to_string().contains(w)
        })
    };
    v.check(
        "both parts are under it, done, each reported for its worker",
        parts.len() == 2 && part("notes-review/a", "w_a") && part("notes-review/b", "w_b"),
        format!("{parts:?}"),
    );
    // the cadencer's question: while the parts ran (the turn it played), and after all was done
    let asked = m
        .raw_bodies()
        .iter()
        .any(|b| digest_holds(b, CHECK) && !b.contains(END));
    v.check(
        "the lead was asked the check while its parts ran, and went on",
        asked,
        "",
    );
    let later = |m: &fantastic_team_e2e::scripted::Scripted| {
        m.notice_bodies()
            .iter()
            .any(|b| digest_holds(b, CHECK) && b.contains(END))
    };
    m.until(later, 30.0).await;
    v.check(
        "the lead is asked the check after everything is done too",
        later(&m),
        "",
    );
    let workers = team.runs_on(&["worker"]).await;
    v.check(
        "no worker is left",
        workers.is_empty(),
        format!("{workers:?}"),
    );
    let st = team.result("cadencer", json!({"type": "status"})).await;
    v.check(
        "no delivery of the cadencer failed",
        st["delivery_errors"] == 0,
        st.to_string(),
    );
    let code = t.team_mut().stop().await;
    v.check(
        "the team stopped on SIGTERM and drained",
        code == Some(0),
        format!("exit {code:?}"),
    );
    Ok(())
}

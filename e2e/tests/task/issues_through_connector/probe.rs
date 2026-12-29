//! The github connector's issue verbs, run in the built team against the fake forge, as the app
//! (#121, #28): `issue_create` posts the issue and adds it to the board; `issue_state` closes
//! and reopens it; `issue_edit` replaces exactly one line of its body; `project_field_set` sets a
//! board field with one GraphQL mutation; closing an issue labelled `epic` is refused before any
//! write. Then `staleness` (#194) tells the lead whether a mark it holds still stands: a commit of
//! main and the issue's time, before and after a person moves both. Last, the team is killed and
//! the lead asks for the same issue again: it is answered the one it made (#450).

use fantastic_team_e2e::prelude::*;
use fantastic_team_e2e::scripted::newest;

const TITLE: &str = "Docs pass";
const BODY: &str = "# Docs\n- [ ] guide\n- [ ] faq\n";
const EDITED: &str = "# Docs\n- [ ] guide\n- [x] faq\n";
/// The script's turns of the first message (the walk through the board).
const WALK: usize = 7;
/// What a person lands on main after the lead's mark: (file, subject).
const LANDED: [(&str, &str); 2] = [
    ("guide.md", "Write the guide"),
    ("faq.md", "Answer the faq"),
];

fantastic_team_e2e::probe!("issues_through_connector", body);

/// The newest message of each request the model got from the `from`th on, with no space after a
/// key's colon: what the lead was told since then.
fn told(t: &TeamCtx, from: usize) -> String {
    let news: Vec<String> = t
        .model()
        .raw_bodies()
        .iter()
        .skip(from)
        .map(|b| newest(b).replace("\": ", "\":"))
        .collect();
    news.join("\n")
}

/// A person's two commits on main, pushed from a clone of their own.
fn land_on_main(t: &TeamCtx) -> Result<()> {
    let bare = t.forge.bare().display().to_string();
    cli::git_ok(&t.run_dir, &["clone", "-q", &bare, "person"])?;
    let clone = t.run_dir.join("person");
    for (file, subject) in LANDED {
        std::fs::write(clone.join(file), format!("# {subject}\n"))?;
        cli::git_ok(&clone, &["add", "-A"])?;
        cli::git_ok(&clone, &["commit", "-q", "-m", subject])?;
    }
    cli::git_ok(&clone, &["push", "-q", "origin", "HEAD:main"])?;
    Ok(())
}

/// Whether the records the setup wrote are on disk: the kernel writes a record behind its reply
/// to the update, so a kill -9 can land first (as in task/kill_mid_pr_create).
fn set_up_on_disk(t: &TeamCtx) -> bool {
    let disk = t.team().disk_records();
    let rec = |id: &str| disk.get(id).cloned().unwrap_or_default();
    let var = |k: &str| t.vars.get(k).cloned().unwrap_or_default();
    let endpoint = t
        .plug
        .ai_record()
        .get("endpoint")
        .cloned()
        .unwrap_or_default();
    let (provider, github, lead) = (rec(PROVIDER), rec("github"), rec(LEAD));
    !endpoint.is_null()
        && provider["endpoint"] == endpoint
        && github["api_url"] == var("forge_url").as_str()
        && github["repos"]
            .as_array()
            .is_some_and(|r| r.iter().any(|x| x == REPO))
        && lead["model"] == var("model_name").as_str()
}

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t).await?;
    let played = cli::hand_over(
        t,
        "Open the docs issue on acme/widgets and walk it through the board.",
        90.0,
        None,
        Some(WALK),
    )
    .await;
    let m = t.model().clone();
    v.check(
        "the scripted model played every turn of the walk, none past it",
        played && m.served() == WALK,
        format!("served {} of {}", m.served(), m.turn_count()),
    );
    let seen = log_calls(&t.team().log());
    let wanted = [
        ("github", "issue_create"),
        ("github", "issue_state"),
        ("github", "issue_state"),
        ("github", "issue_edit"),
        ("github", "project_field_set"),
        ("github", "issue_state"),
    ];
    v.check(
        "the rows show the connector's calls in order",
        team::in_order(&seen, &wanted),
        format!("{:?}", &seen[seen.len().saturating_sub(30)..]),
    );
    let issues = format!("/repos/{REPO}/issues");
    let n = forge::FIRST_MADE_ISSUE;
    let one = format!("{issues}/{n}");
    let token = t.forge.token.clone();
    let as_app = |r: &forge::Rec| r.header("authorization").ends_with(&token);
    // #121: created as the app, added to the board
    let posts = t.forge.to("POST", &issues);
    v.check(
        "exactly one POST of the issue, with its title and body, as the app",
        posts.len() == 1
            && posts[0].json() == json!({"title": TITLE, "body": BODY})
            && as_app(&posts[0]),
        format!(
            "{:?}",
            posts.iter().map(forge::Rec::json).collect::<Vec<_>>()
        ),
    );
    let board = t.forge.board();
    v.check(
        "the new issue is added to the board named in the call",
        board.first().is_some_and(|(q, vars)| {
            q == "addProjectV2ItemById"
                && vars["project"] == "PVT_1"
                && vars["content"] == format!("I_{n}")
        }),
        format!("{board:?}"),
    );
    // #121: closed then reopened; #28: one line edited
    let patches: Vec<Value> = t
        .forge
        .to("PATCH", &one)
        .iter()
        .map(forge::Rec::json)
        .collect();
    v.check(
        "its writes are: closed, reopened, then the body with one line changed",
        patches
            == vec![
                json!({"state": "closed"}),
                json!({"state": "open"}),
                json!({"body": EDITED}),
            ],
        format!("{patches:?}"),
    );
    v.check(
        "every write on the issue went as the app",
        t.forge.to("PATCH", &one).iter().all(as_app),
        "",
    );
    let now = t.forge.made_issues().get(&n).cloned().unwrap_or_default();
    v.check(
        "the issue ends open, with only the faq line ticked",
        now["state"] == "open" && now["body"] == EDITED && now["title"] == TITLE,
        now.to_string(),
    );
    // #28: one board field set
    v.check(
        "the board field is set with one mutation naming the item, the field and the value",
        board.len() == 2
            && board[1].0 == "updateProjectV2ItemFieldValue"
            && board[1].1 == json!({"p": "PVT_1", "i": "PVTI_1", "f": "PVTF_9", "v": "Done"}),
        format!("{board:?}"),
    );
    v.check(
        "every GraphQL call went as the app",
        t.forge.to("POST", "/graphql").iter().all(as_app) && !board.is_empty(),
        "",
    );
    // #121: an epic is the maintainer's to close
    let epic = format!("{issues}/{}", forge::EPIC_NUMBER);
    v.check(
        "closing the epic wrote nothing to it",
        t.forge.to("PATCH", &epic).is_empty(),
        "",
    );
    v.check(
        "the lead was told only the maintainer closes the epic",
        m.raw_bodies()
            .iter()
            .any(|b| b.contains("only the maintainer closes it")),
        "",
    );
    staleness(t, v).await?;
    asked_again_after_a_kill(t, v).await?;
    v.check(
        "the scripted model played every turn, none past the end",
        m.consumed(),
        format!("served {} of {}", m.served(), m.turn_count()),
    );
    let code = t.team_mut().stop().await;
    v.check(
        "the team stopped on SIGTERM and drained",
        code == Some(0),
        format!("exit {code:?}"),
    );
    Ok(())
}

/// #194: the facts for reusing a mark, before and after a person moves main and the issue.
async fn staleness(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let m = t.model().clone();
    let token = t.forge.token.clone();
    let n = forge::FIRST_MADE_ISSUE;
    let marked = t.forge.rev("main");
    let version = t
        .forge
        .made_issues()
        .get(&n)
        .map(|i| i["updated_at"].clone())
        .unwrap_or_default();
    let mut vars = Map::new();
    vars.insert("mark_commit".into(), json!(marked));
    vars.insert("mark_version".into(), version);
    m.bind(&[], vars)?;
    let compare = format!("/repos/{REPO}/compare/{marked}...main");

    let from = m.raw_bodies().len();
    let text = "You marked the docs issue and main: does your mark still hold?";
    let played = cli::hand_over(t, text, 60.0, None, Some(WALK + 2)).await;
    let news = told(t, from);
    v.check(
        "nothing moved: the lead is told main is the same and the issue did not change",
        played && news.contains(r#""state":"same""#) && news.contains(r#""changed":false"#),
        tail(&news, 400),
    );
    v.check(
        "a mark on the branch's head asks the forge for no comparison",
        t.forge.to("GET", &compare).is_empty(),
        "",
    );

    land_on_main(t)?;
    let edit = json!({"type": "issue_edit", "repo": REPO, "number": n, "old": "- [ ] guide", "new": "- [x] guide"});
    let edited = t.team().send("github", edit).await;
    v.check(
        "a person ticked a line of the issue",
        edited["status"] == "completed",
        cut(&edited.to_string(), 300),
    );
    let from = m.raw_bodies().len();
    let text = "Someone worked on the docs since: does your mark still hold?";
    let played = cli::hand_over(t, text, 60.0, None, Some(WALK + 4)).await;
    let news = told(t, from);
    v.check(
        "main moved: the lead is told by how much, with each commit's subject and each file",
        played
            && news.contains(r#""state":"ahead""#)
            && news.contains(r#""ahead_by":2"#)
            && LANDED
                .iter()
                .all(|(file, subject)| news.contains(file) && news.contains(subject)),
        tail(&news, 600),
    );
    v.check(
        "the issue moved: the lead is told it changed",
        news.contains(r#""changed":true"#),
        tail(&news, 600),
    );
    let asked = t.forge.to("GET", &compare);
    v.check(
        "the forge was asked once what main holds since the marked commit, as the app",
        asked.len() == 1 && asked[0].header("authorization").ends_with(&token),
        format!("{}", asked.len()),
    );
    Ok(())
}

/// #450: a create made again after a kill -9 is answered the issue the first one made.
async fn asked_again_after_a_kill(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    let m = t.model().clone();
    let n = forge::FIRST_MADE_ISSUE;
    let state = t.team().state();
    let landed = fantastic_e2e::fswatch::until(&state, || set_up_on_disk(t), 30.0).await;
    v.check(
        "the records the setup wrote are on disk before the kill",
        landed,
        "",
    );
    let code = t.team_mut().kill().await;
    v.check(
        "the team was killed (SIGKILL, no drain)",
        code == Some(-9),
        format!("{code:?}"),
    );
    t.team_mut().start_headless().await?;
    let (from, board) = (m.raw_bodies().len(), t.forge.board().len());
    let text = "Your pass was cut by a restart: open the docs issue again.";
    let played = cli::hand_over(t, text, 60.0, None, None).await;
    let news = told(t, from);
    v.check(
        "the lead is answered the issue it made before the kill",
        played && news.contains(&format!(r#""number":{n}"#)),
        tail(&news, 400),
    );
    let posts = t.forge.to("POST", &format!("/repos/{REPO}/issues"));
    let made: Vec<u64> = t.forge.made_issues().keys().copied().collect();
    v.check(
        "the forge still holds one issue, from one POST",
        posts.len() == 1 && made == [n],
        format!("{} posts, issues {made:?}", posts.len()),
    );
    let since = t.forge.board().split_off(board);
    v.check(
        "that issue is what goes on the board again",
        since.len() == 1 && since[0].1["content"] == format!("I_{n}"),
        format!("{since:?}"),
    );
    Ok(())
}

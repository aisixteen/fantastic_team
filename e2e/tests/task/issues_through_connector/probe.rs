//! The github connector's issue verbs, run in the built team against the fake forge, as the app
//! (#121, #28): `issue_create` posts the issue and adds it to the board; `issue_state` closes
//! and reopens it; `issue_edit` replaces exactly one line of its body; `project_field_set` sets a
//! board field with one GraphQL mutation; closing an issue labelled `epic` is refused before any
//! write.

use fantastic_team_e2e::prelude::*;

const TITLE: &str = "Docs pass";
const BODY: &str = "# Docs\n- [ ] guide\n- [ ] faq\n";
const EDITED: &str = "# Docs\n- [ ] guide\n- [x] faq\n";

fantastic_team_e2e::probe!("issues_through_connector", body);

async fn body(t: &mut TeamCtx, v: &mut V) -> Result<()> {
    cli::boot(t, Boot::default()).await?;
    let played = cli::hand_over(
        t,
        "Open the docs issue on acme/widgets and walk it through the board.",
        90.0,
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
    let code = t.team_mut().stop().await;
    v.check(
        "the team stopped on SIGTERM and drained",
        matches!(code, Some(0 | -15)),
        format!("exit {code:?}"),
    );
    Ok(())
}

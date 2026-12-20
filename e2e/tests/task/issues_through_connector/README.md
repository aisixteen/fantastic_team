# task/issues_through_connector (free)

Team #121 and #28: the github connector's issue verbs in the built team, against the fake forge,
as the app. The scripted lead calls `github` (which it reaches by position): `issue_create`
with a board (`project`), `issue_state` closed then open, `issue_edit` of one checklist line,
`project_field_set`, and `issue_state` closed on issue 47, which is labelled `epic`.

Asserts: every scripted turn played and the rows show the six calls in order; exactly one
`POST .../issues` with the title and body, as the app (the minted installation token); the new
issue added to the board named in the call (`addProjectV2ItemById` with its node id); its writes
are, in order, `state: closed`, `state: open`, then the body with only the one line changed, all
as the app, and the issue ends open with that body; the board field set with one
`updateProjectV2ItemFieldValue` naming the project, item, field and value, as the app; the epic
got no write, and the lead's next request holds the refusal ("only the maintainer closes it");
the team stops on SIGTERM.

# task/issues_through_connector (free)

Team #121, #28, #194 and #450: the github connector's issue verbs in the built team, against the
fake forge, as the app. The scripted lead calls `github` (which it reaches by position):
`issue_create` with a board (`project`), `issue_state` closed then open, `issue_edit` of one
checklist line, `project_field_set`, and `issue_state` closed on issue 47, which is labelled
`epic`.

Asserts: every scripted turn played and the rows show the six calls in order; exactly one
`POST .../issues` with the title and body, as the app (the minted installation token); the new
issue added to the board named in the call (`addProjectV2ItemById` with its node id); its writes
are, in order, `state: closed`, `state: open`, then the body with only the one line changed, all
as the app, and the issue ends open with that body; the board field set with one
`updateProjectV2ItemFieldValue` naming the project, item, field and value, as the app; the epic
got no write, and the lead's next request holds the refusal ("only the maintainer closes it").

Then `staleness` (#194), on a mark the lead holds: main's commit and the issue's `updated_at`.
Nothing moved: the lead reads `same` and `changed: false`, and the forge is asked for no
comparison. A person lands two commits on main and ticks a line of the issue: the same call reads
`ahead` by 2, with both subjects and both files, and `changed: true`, from one compare request
made as the app.

Last, the repeat check (#450): the team is killed (SIGKILL) and started again, and the lead makes
the same `issue_create`. The forge still holds one issue from one `POST`, the lead is answered its
number, and that issue is what goes on the board. The team stops on SIGTERM.

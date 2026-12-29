# task/github_pr_through_connector (free)

The one-issue task: the lead pulls the issue, makes a worktree, commits, pushes and sends `pr_create` through the github connector.

Asserts: the fake forge gets one draft PR from the work branch, opened with the minted installation token (the app); the worker's env, every model request, the team's output and `.git/config` never held the token or a key.

First the push with no git agent (#440): the operator clears `git` on the connector's record, as the record ships. The lead's `push` of its committed branch is refused, the refusal names `git` as the field to set, and the forge gets no push and no branch. The operator sets the field and the same push goes through.

Mutation: in `crates/github_connector/src/push.rs` take the agent named `git` when the record names none, or drop the field's name from the refusal's text (`push_no_git` in `res/refusals.txt`).

The `pr_create` carries a lane's usage: the PR body ends with the usage footer and the SHA-256 of the team binary the run ran on (#10, #137).

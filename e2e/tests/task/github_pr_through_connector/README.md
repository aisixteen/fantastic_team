# task/github_pr_through_connector (free)

The one-issue task: the lead pulls the issue, makes a worktree, commits, pushes and sends `pr_create` through the github connector.

Asserts: the fake forge gets one draft PR from the work branch, opened with the minted installation token (the app); the worker's env, every model request, the team's output and `.git/config` never held the token or a key.

First the push from a clone made over ssh (#440): the clone's `origin` is an ssh address. The lead's `push` of its committed branch is refused, the refusal names `origin` and says it must be an https URL, the connector asks the forge nothing for it, and the forge gets no push and no branch. The operator gives the clone its https address and the same push goes through.

Mutation: in `crates/github_connector/src/push.rs` take an ssh address, or drop `origin` from the refusal's text (`remote_not_https` in `res/refusals.txt`).

The `pr_create` carries a lane's usage: the PR body ends with the usage footer and the SHA-256 of the team binary the run ran on (#10, #137).

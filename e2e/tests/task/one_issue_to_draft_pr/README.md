# task/one_issue_to_draft_pr (free)

An open issue, end to end, on the scripted model and the fake forge.

Asserts, in order: the task registry's `pull` took the open issue as the waiting task `acme/widgets#1` (source `gh:acme/widgets#1`, no holder; a second pull skips it); the scripted model played every turn; the rows show `issue_view`, `worktree_add`, write, `worker_exec run`, `commit`, `push`, `pr_create`, `worktree_remove` in order; the worktree is removed after the pull request and the work branch holds the file; the commit on the work branch is by the team bot and signed off; the forge's `main` is untouched and the branch reached it; git over HTTP carried the minted token; then the PR request of the model's `pr_create` (sent in the routing form, its `title` inside `<payload>`): exactly one `POST /pulls`, `draft: true`, head the work branch, base `main`, the task's title and body, the installation token in `Authorization`; the team stops on SIGTERM.

Before the push the lead writes the work's whole diff to a file and starts a `spec_reviewer` through the registry (#441), as its card says. The reviewer, on its own lane, reads that file and the worktree's file through `worker_files`, and the worktree's `status` and `diff_stat` through `git`; then it tries one write of each kind (`worker_files write`, `worker_exec run`, `git commit`).

Asserts: each read holds the change; each write is refused by the kernel's gate, naming the call the reviewer does not hold; the file on disk, the branch and the worktree are as the lead left them; the review reaches the lead.

Mutation: in the registry's rules of `crates/team/blueprint.yaml` (`lines`, `spec_reviewer`) take the `bundle:file_bridge.tools` line or the `lead` line out and a read fails; add `write` to the first and its refusal and the file on disk fail.

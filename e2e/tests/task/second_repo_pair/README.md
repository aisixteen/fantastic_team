# task/second_repo_pair (free)

Team #414: one github connector per repo, made by the lead. The team starts with the first repo's
connector (`github` on `acme/widgets`, setup `team_forge`). The person has put a clone of a second
repo, `acme/gadgets`, in the team's work folder, its `origin` the forge's address (the fake forge
serves that repo's git, installation and pull requests). The scripted lead makes the second repo's
connector under itself with `create_agent` on the root: `github_gadgets` (`team_github.tools`,
`repos: [acme/gadgets]`), the line on `github_credentials` set inside that create call. It fetches
through it, opens a worktree with plain git (`run` on `worker_exec`), its commit author in the
worktree's own config, starts a worker through `bundles` that writes and commits `NOTES.md` there
and reports, then pushes and opens the draft pull request through `github_gadgets`, removes the
worktree and deletes the worker.

Asserts: every scripted turn played; the rows show the `create_agent`, the `fetch`, the worktree's
`run`, the worker's `create`, write and `run`, `push`, `pr_create`, the removal's `run` and
`delete_agent` in order; the new connector sits under the lead with the second repo only, and the
first one is unchanged; the worker is deleted and the worktree removed; the work branch of the
second clone holds the worker's file on the second repo's own main, and the worker's plain
`git commit` carries the author the lead gave the worktree; the branch reached the second repo on
the forge, whose `main` is untouched, and the first repo got no branch; every git request to the
second repo that got through carried the minted token, in the fetch and in the push; no pull
request went to the first repo and the second got exactly one `POST /pulls`: a draft, head the
work branch, base `main`, the lead's title and body, the minted installation token; the team stops
on SIGTERM.

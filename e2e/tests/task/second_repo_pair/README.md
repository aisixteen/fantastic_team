# task/second_repo_pair (free)

Team #414: one git and github pair per repo, made by the lead. The team starts with the first
repo's pair (`git` and `github` on `acme/widgets`, setup `team_forge`). The person has put a
clone of a second repo, `acme/gadgets`, in the team's work folder (the fake forge serves that
repo's git, installation and pull requests). The scripted lead makes the folder for its worktrees
with a command of the worker's exec (`run` on `worker_exec`: `mkdir -p`, team #499), then makes
the second repo's pair under itself with `create_agent` on the root: `git_gadgets`
(`team_git.tools` on the clone) and `github_gadgets` (`team_github.tools`, `repos:
[acme/gadgets]`, `git: git_gadgets`), the line on `github_credentials` set inside that create
call. It opens a worktree on `git_gadgets`, starts a worker through `bundles` that writes and
commits `NOTES.md` there and reports, then pushes and opens the draft pull request through
`github_gadgets`, removes the worktree and deletes the worker.

Asserts: every scripted turn played; the rows show the lead's `run`, the two `create_agent` calls, `worktree_add`,
the worker's `create`, write and `run`, `push`, `pr_create`, `worktree_remove` and
`delete_agent` in order; both new connectors sit under the lead with the second repo's clone,
remote, repo and git agent, the worktrees folder is there, and the first pair is unchanged; the worker is deleted and the
worktree removed; the work branch of the second clone holds the worker's file on the second
repo's own main, and the worker's plain `git commit` carries the author set on `git_gadgets`; the branch reached the second repo on the forge,
whose `main` is untouched, and the first repo got no branch; every git request to the second
repo that got through carried the minted token; no pull request went to the first repo and the
second got exactly one `POST /pulls`: a draft, head the work branch, base `main`, the lead's
title and body, the minted installation token; the team stops on SIGTERM.

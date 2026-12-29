# task/kill_mid_commit_worktree (free)

Team #450, git work cut by a kill: the lead makes the worktree `work/wt/one` of `team/issue-1`
with plain git (`run` on `worker_exec`), and the team is killed with SIGKILL once the records the
setup wrote are on disk (a file event ends that wait). A kill cannot be timed inside one git
process, so the probe then lays, while the team is down, the state such a kill leaves: the file the
lead wrote and had not committed, the worktree's `index.lock` of the commit it cut, and a half-made
worktree `work/wt/half` (its admin entry and its branch `team/half`, no folder) of a
`git worktree add` it cut. A plain `git add` in the worktree is refused on the lock. The team is
started again from the same folder, and the lead does what its card says of a cut git command
(After a restart or a refused key): git refuses its commit and names the lock's file, it deletes
that one file and commits again, and it makes both worktrees again, the half-made one after a
`git worktree prune`. Last, the probe lays a lock (a live git's) and the lead commits once more.

Asserts: the commit on the stale lock is refused with a reply that names the lock's file; that file
is gone and the next commit lands on `team/issue-1`; the half-made worktree's dead entry is pruned;
a second worktree at `work/wt/one` is refused naming the path that already exists, and
`work/wt/half` opens again on its branch; the live lock is left in place, the commit it blocks is
refused with a reply that names `index.lock`, and no commit is made past it.

A free test: `cargo run --manifest-path e2e/Cargo.toml -- --free --no-model --group task --id kill_mid_commit_worktree`.

# task/kill_mid_commit_worktree (free)

Team #450, git work cut by a kill: the lead makes the worktree `work/wt/one` of `team/issue-1`
through the git agent (`worktree_add`), and the team is killed with SIGKILL once the records the
setup wrote are on disk (a file event ends that wait). A kill cannot be timed inside one git
process, so the probe then lays, while the team is down, the state such a kill leaves: the file the
lead wrote and had not committed, the repo's and the worktree's `index.lock` of the commit it cut,
and a half-made worktree `work/wt/half` (its admin entry and its branch `team/half`, no folder) of
a `worktree_add` it cut. A plain `git add` in the worktree is refused on the lock. The team is
started again from the same folder, and the lead, as a lead whose pass was cut does, commits the
work and makes both worktrees again. Last, the probe lays a lock after the boot (a live git's) and
the lead commits once more.

Asserts: the commit after the restart goes through and lands on `team/issue-1`; both stale locks
are gone; the half-made worktree's dead entry is pruned; the repeated `worktree_add` of `work/wt/one` is refused
naming the path that already exists, and the one of `work/wt/half` opens it again on its branch; the lock made after the boot is left in place, the commit it blocks is refused with a
reply that names `index.lock`, and no commit is made past it.

The repair is the git connector's (#485, `crates/git_connector/src/git.rs::repair`); its units
are `a_lock_and_a_gone_worktree_left_by_a_killed_run_are_repaired_before_a_write` and
`a_lock_made_after_boot_is_left_alone`.

A free test: `cargo run --manifest-path e2e/Cargo.toml -- --free --no-model --group task --id kill_mid_commit_worktree`.

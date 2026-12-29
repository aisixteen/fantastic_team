# task/gitflow_from_scratch (free)

Team #499, a repo with no clone yet and a project that exists nowhere. The team starts with the
first repo's connector (setup `team_forge`). The person has made a second repo on the forge,
`acme/gadgets`, with its first commit; the work folder holds no clone of it. A third project,
`fresh`, exists nowhere.

The scripted lead clones `acme/gadgets` with a command of the worker's exec (`run` on
`worker_exec`: `git clone`, from a remote that needs no key, here the bare repo's path, so it then
sets `origin` to the forge's address), makes its connector (`github_gadgets`), fetches, opens a
worktree, starts a worker that commits `NOTES.md` there, pushes and opens the draft pull request,
removes the worktree and deletes the worker. Then it starts `fresh`: `git init -b main` and a first
commit with the author on the command line, and no connector (it has no remote). A worktree from
the local branch, a worker that commits `PLAN.md` there, `git status`, the worktree removed, the
worker deleted. Every git step but `fetch` and `push` is plain git through `worker_exec`.

Asserts: before the lead starts the work folder holds neither repository; every scripted turn
played; the rows show the calls in order; the clone is at the forge's main and the new repository
has its first commit by the author the person named; the lead made one github connector, under
itself; the second repo's work branch reached the forge at the clone's commit with the worker's
file, the forge's main untouched, and exactly one draft pull request went to it; the new
repository's work branch holds the worker's file with the author the lead gave its worktree; the
one `fetch` and the one `push` were `github_gadgets`', and the new repository has no remote;
neither clone's config holds the forge's token; both workers are deleted and both worktrees
removed; the team stops on SIGTERM.

A free test: `cargo run --manifest-path e2e/Cargo.toml -- --free --no-model --group task --id gitflow_from_scratch`.

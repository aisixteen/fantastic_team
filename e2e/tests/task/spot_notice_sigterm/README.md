# task/spot_notice_sigterm (free)

Team #450, the notice a spot host gives before it is taken: a SIGTERM. The lead starts a worker
through `bundles` (the cards are on) and hands it its task; while the worker's pass on the task
waits on the model (its scripted turn is held), the team gets a SIGTERM (`Team::stop`, which kills
it when it has not exited 30 s later). Then the team is started again from the same folder.

Asserts: the team exits 0 within the 30 s window; the state folder's lock (`.fantastic/lock.yaml`)
is gone; `memory.db` has no WAL left (no `memory.db-wal`, or one of 0 bytes: every row folded into
the file); after the cold start every agent of the first life is back on its own bundle, and the
lead's history is whole.

The graceful stop is base's (the daemon's stop on SIGINT/SIGTERM: every row flushed, then each
`sqlite_store` folds its WAL into its file and closes, then the lock is released).

A free test: `cargo run --manifest-path e2e/Cargo.toml -- --free --no-model --group task --id spot_notice_sigterm`.

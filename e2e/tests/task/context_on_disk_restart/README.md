# task/context_on_disk_restart (free)

Team #499, the job of `task/context_on_disk` killed in the middle. The scripted lead adds the
work to `tasks` (the whole, held by itself, and a part per file), starts two workers and hands
the first part out; the probe has set the cadencer's cadence to 2 s and let its first beat go by.
While the worker's pass on its part is in flight (its scripted turn is held), after a digest told
the lead its worker holds the part and two more beats went by, and once the cadence and both
workers' records are on disk, the team is killed with SIGKILL and started again from its folder.

After the restart the first beat wakes each idle holder: the lead (`wake: you hold notes-review,
continue`, in one message with the cadencer's `Check:` line), which reads `tasks` whole, and the
worker on part a, which does its part again from the file and reports. The lead records the
part, deletes the worker, hands part b out, records it too, and ends the whole task.

Asserts: before the kill the task and part a are running and part b waits; after the restart the
three entries are there as they were; every scripted turn played, none past the end; the lead's
wake came in one message with the check; the worker that holds part a was woken; each task ended
`done` once, each reported, and no part was added twice; the task kept the person's line as its
`source`; both files hold the result; no worker is left.

A free test: `cargo run --manifest-path e2e/Cargo.toml -- --free --no-model --group task --id context_on_disk_restart`.

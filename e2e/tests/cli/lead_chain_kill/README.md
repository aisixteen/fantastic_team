# cli/lead_chain_kill (free)

Team #450, a lead's chain cut by a kill: the lead starts a worker through `bundles` (the cards are
on), the probe sets the cadencer's cadence to 2 s, and the lead hands the worker its task, then runs
a slow call of its own (`worker_exec run sleep 120`). While that call is out and the worker's pass
on the task waits on the model, and once the cadencer's cadence, the worker's record and the row of
the lead's call are on disk (a file event ends each wait), the team is killed with SIGKILL and started
again from the same folder.

The wait for the call's row (#501): the kernel prints a call as it goes out and writes its row to
`kernel_memory.db` behind it. A kill between the two, which a loaded machine makes likely, leaves the
restart no row to name the call from. The notice then says only that the last answer made a call of
which nothing was stored (fantastic #1318, tested there).

Asserts: after the restart the lead's model gets the kernel's `[restart]` notice, and it names the
lead's cut call to `worker_exec`; the lead's tree comes back from its records (the worker and the
cadencer under the lead, every agent of the first life); the cadencer's timer comes back from its
record (cadence 2, it ticks with no `tick` call from the probe); no request runs past the script.

The `[restart]` notice is base's (fantastic #726, `fantastic-ai` `route.restart`): a call an agent
made that the kill cut is told to it at its boot as a dead letter whose outcome is unknown. The
issue's "dispatcher groups come back from their records" has no subject any more: #457 removed the
groups (a lead's tree is its group), so the test checks the lead's tree instead.

A free test: `cargo run --manifest-path e2e/Cargo.toml -- --free --no-model --group cli --id lead_chain_kill`.

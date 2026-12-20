# bundles/kill_running_task (free)

Team #450, a task running when the host is gone: the registry takes the forge's issue (`pull`), the
lead starts a worker through `bundles`, takes the task for it (`assign`, `status running`) and
hands it out; the probe sets the cadencer's cadence to 2 s. While the worker's pass on the task is
in flight (its scripted turn is held), and once the cadencer's cadence and the worker's record are
on disk (a file event ends that wait), the team is killed with SIGKILL and started again from the
same folder.

Asserts: after the restart the registry holds the one task, with the same holder, status and
history; a second `pull` creates nothing and skips the task; the worker comes back from its record;
the first beat after the restart wakes the worker that holds the task (`wake: you hold
acme/widgets#1, continue`, a model request of the worker); the cadencer's timer comes back from its
record (cadence 2, it ticks with no `tick` call); no request runs past the script.

The registry has no lease (owner decisions of 2026-12-18 and 2026-12-20): the lead tracks its tasks
(its card says to put back a task whose holder died or stopped working on it), and the cadencer's
first beat after a restart wakes every idle agent that holds a task
(`crates/team/src/cadencer.rs`, unit
`the_first_beat_after_a_restart_wakes_every_idle_agent_holding_a_task_once`).

A free test: `cargo run --manifest-path e2e/Cargo.toml -- --free --no-model --group bundles --id kill_running_task`.

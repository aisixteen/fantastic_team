# cli_ssh/precreated_tree

**Shape:** 4 agents: the lead, one sub-lead `s1`, and its two workers `w1` (adder.py) and `w2` (muler.py).

The ssh twin of `cli/precreated_tree` (#242): one task split across this host and a clean box reached over ssh.

The lead, `s1` with `w1`, `w2` under `s1`: all here (made before the task). `s1` has `w1` fix adder.py; the lead makes the box's clone and sends `s1` the box task for `w2` with the ssh line, and `s2` has `w2` run every command on the box with ssh through its host exec (pull, fix muler.py, push from the box). The lead reads `w2`'s history back.

Checks: the local checks of `cli/precreated_tree`; every agent told a task asked the model, all here; `w2`'s runs on the box came back with their exit codes, the last 0; `w2`'s history (its ssh runs) came back; the box clone's last commit is `w2`'s fix.

The box and the shared checks (`BoxRun::end` in `e2e/src/ssh.rs`: both sides' commits on the git server, the fixture solved there, no exec job left here, nothing left running on the box, no fantastic and no model key on the box, the container removed) are in `e2e/README.md`. Needs Podman with a running machine (else `SKIP`). Free: the scripted plug (`script.json`), the fake forge, no network.

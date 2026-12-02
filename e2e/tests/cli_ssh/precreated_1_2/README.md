# cli_ssh/precreated_1_2

The ssh twin of `cli/precreated_1_2` (#242): one task split across this host and a clean box reached over ssh.

The lead, `w1` and `w2` here (made before the task). `w1` fixes adder.py and pushes. The lead makes the box's clone and sends `w2` its task with the ssh line: `w2` runs every command on the box with ssh through its host exec (pull, fix muler.py, push from the box). With message 2 the lead reads `w2`'s history back and pulls.

Checks: the local checks of `cli/precreated_1_2`; each worker asked the model, both here; `w2`'s runs on the box came back with their exit codes, the last 0; the box clone's last commit is `w2`'s fix; `w2`'s history (its ssh runs) came back.

The box and the shared checks (`BoxRun::end` in `e2e/src/ssh.rs`: both sides' commits on the git server, the fixture solved there, no exec job left here, nothing left running on the box, no fantastic and no model key on the box, the container removed) are in `e2e/README.md`. Needs Podman with a running machine (else `SKIP`). Free: the scripted plug (`script.json`), the fake forge, no network.

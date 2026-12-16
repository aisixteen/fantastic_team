# cli_ssh/lead_creates_two

The ssh twin of `cli/lead_creates_two` (#242): one task split across this host and a clean box reached over ssh.

The lead creates `w1` and `w2` here, on the bundles registry. `w1` fixes adder.py, pushes and reports to the lead with a plain `send` (the last turn of its lane). The lead makes the box's clone and sends `w2` its task with the ssh line: `w2` runs every command on the box with ssh through its host exec (pull, fix muler.py, commit, push from the box). The lead reads the box clone's last commit over ssh and deletes both.

Checks: the checks of `cli/lead_creates_two`: 2 creates, both here, the registry counts nothing running at the end; `w1`'s report reached the lead and gave it a turn (#247, #264); `w2`'s runs on the box came back with their exit codes, the last 0; the box clone's last commit is `w2`'s fix.

The box and the shared checks (`BoxRun::end` in `e2e/src/ssh.rs`: both sides' commits on the git server, the fixture solved there, no exec job left here, nothing left running on the box, no fantastic and no model key on the box, the container removed) are in `e2e/README.md`. Needs Podman with a running machine (else `SKIP`). Free: the scripted plug (`script.json`), the fake forge, no network.

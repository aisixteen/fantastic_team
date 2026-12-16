# cli_ssh/leads_create_leads

**Shape:** 4 agents at most: the lead creates one sub-lead `s1`; `s1` creates one worker per file (`w1` adder.py, `w2` muler.py) and deletes both; the lead deletes `s1`.

The ssh twin of `cli/leads_create_leads` (#242): one task split across this host and a clean box reached over ssh.

The lead creates `s1` here, on the bundles registry. `s1` creates its worker, which fixes adder.py, pushes and reports to `s1`. The lead makes the box's clone and sends `s2` its task with the ssh line; `s2` creates its worker and passes it on: the worker runs every command on the box with ssh through its host exec (pull, fix muler.py, push from the box) and reports to `s2`. Each sub-lead deletes its worker, the lead deletes both sub-leads.

Checks: the checks of `cli/leads_create_leads`: 4 creates, all here, none left, no orphan; `w2`'s runs on the box came back with their exit codes, the last 0; the box clone's last commit is the worker's fix.

The box and the shared checks (`BoxRun::end` in `e2e/src/ssh.rs`: both sides' commits on the git server, the fixture solved there, no exec job left here, nothing left running on the box, no fantastic and no model key on the box, the container removed) are in `e2e/README.md`. Needs Podman with a running machine (else `SKIP`). Free: the scripted plug (`script.json`), the fake forge, no network.

# cli_ssh/single_lead

The ssh twin of `cli/single_lead` (#242): one task split across this host and a clean box reached over ssh (sshd, git, python3; no fantastic, no agent, no key).

One lead, on this host like every agent, its workspace split: here it fixes adder.py, commits and pushes; on the box, every command with `ssh -F <config> box '<command>'` through its own exec agent, it clones, pulls, fixes muler.py, tests, commits and pushes from there. Part A (the lead laid as a record file); B (fantastic's recipe, the root AI `ai`) waits for fantastic#518.

Checks: the local checks of `cli/single_lead`; the box clone's last commit is the lead's fix, made there.

The box and the shared checks (`BoxRun::end` in `e2e/src/ssh.rs`: both sides' commits on the git server, the fixture solved there, no exec job left here, nothing left running on the box, no fantastic and no model key on the box, the container removed) are in `e2e/README.md`. Needs Podman with a running machine (else `SKIP`). Free: the scripted plug (`script.json`), the fake forge, no network.

Folds (team #323): as in `cli/single_lead`, after the box's work: a thought and a large reply (message 1, up to its answer of text alone), the two recalled by id (message 2, then the close).

# cli_ssh/checkins_busy_stuck

The ssh twin of `cli/checkins_busy_stuck` (#284): a lead's check-ins leave a generating sub-lead alone and stop an idle one, with part of the work on a clean box reached over ssh.

The lead fixes `muler.py` on the box itself (ssh through its host exec: clone, pull, fix, test, commit, push from the box), then creates `s1` and `s2` here, on the bundles registry. `s1`'s first turn is slow, so it is `generating` the whole time; then it pulls, fixes `adder.py`, pushes and reports to the lead with a plain `send`. `s2` awaits with nothing in flight. The lead's two check-ins each read `status` of both and `history` of `s2`; `s1` is left alone, `s2` is stopped, and the lead deletes both and says `task failed: …`.

Checks: the `cli/checkins_busy_stuck` ones; both sub-leads asked the model here; the box clone's last commit is the lead's fix, made there.

The box and the shared checks (`BoxRun::end` in `e2e/src/ssh.rs`: both sides' commits on the git server, the fixture solved there, no exec job left here, nothing left running on the box, no fantastic and no model key on the box, the container removed) are in `e2e/README.md`. Needs Podman with a running machine (else `SKIP`). Free: the scripted plug (`script.json`), the fake forge, no network.

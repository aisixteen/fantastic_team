# driver/rulebook_reply_and_escalation (free)

Bundles mode, as `dispatcher/digest_reaches_driver`. The probe spawns a `project_lead` (the
driver of its group) through the registry, as the operator; its scripted turns start one worker
and add a `running` task held by it to the task registry. The probe sets the cadencer's cadence to
2s and `stall_after` to 0, so the worker that holds a task and stays idle is stalled; it never
sends a `tick`.

The driver's answer to the digest is a script turn of its own (`"digest": "STALLED"`, played only
by a digest that shows the stall): it sends the stalled worker the rulebook's reply (finish what it
stopped half-done) and escalates the case one level up, to its parent `lead`.

Asserts: the request the driver answered holds the digest with the worker `busy` on `half_done`
and `STALLED`; the worker's model gets the finish reply from the driver; the `lead`'s model gets
the escalation from the driver, and the escalation reaches no other agent (one level, not two);
the driver's parent is the `lead`; the cadencer counted the digest with no delivery error; every
turn is played, none past the end; the team log has no `cadencer call tick`.

The scripted driver plays the rulebook: which case is routine and which escalates is the model's
judgement (the `turns` tier). What this test pins is the path: a stall in the digest wakes the
driver, its reply reaches the worker, its escalation reaches the next level and stops there.

Mutation: drop the ` · STALLED` mark from `node_line` (`crates/team/src/cadencer.rs`) and the test
fails (the digest turn is never played).

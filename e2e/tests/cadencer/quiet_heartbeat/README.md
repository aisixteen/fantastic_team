# cadencer/quiet_heartbeat (free)

Quiet mode is on (the default). Bundles mode as in `cadencer/digest_reaches_driver`: a created `project_lead` whose scripted turns create two workers through `bundles`, both idle. The probe adds one waiting task to the task registry (`tasks add`, no holder) and sets the cadence to 1s.

Asserts: no heartbeat before the cadence is set; the first beat is a regular digest naming both workers; `heartbeat: 2 idle, 1 queued` reaches the lead after at least four ticks (three quiet beats), and the regular digest is not a heartbeat; `digests_sent` is at least 2 and `delivery_errors` 0.

Mutation: drop the `heartbeat(...)` call in `beat` (`crates/team/src/cadencer.rs`) and the test fails.

A member that works on an inquiry (#115): the project lead then starts a sub-lead (`sub_docs`), which holds no task in the registry, and asks it something with `inquiry`. The sub-lead's scripted turn answers nothing yet, so the inquiry stays open (its `status` names the asker).

Asserts: a digest shows `sub_docs: busy` and not `idle`, its load line counts one busy and two idle, and the next heartbeat still says `2 idle` (the workers), not 3.

Mutation: drop `n.open_inquiry` from `holds_task` in `crates/team/src/cadencer.rs` and the heartbeat says 3 idle. The two digest checks fail when a member's state comes from the task registry alone.

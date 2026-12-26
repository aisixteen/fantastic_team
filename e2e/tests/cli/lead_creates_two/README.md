# cli/lead_creates_two

A lead with a bundles registry (`agentic_resources`, switched on by
`FANTASTIC_AGENTIC_RESOURCES=1`) and the shipped `worker` card creates two workers.
They solve the shared fixture, one bug each (`adder.py`, `muler.py`) with a commit apiece, and the
lead deletes each with `delete_agent` as soon as it has reported (#264, lead-side: the registry frees nothing on its own).

Start: the lead and its bundles registry made by calls, then rehydrated by a restart of `--headless`,
under the fixed ids `lead` and `bundles`. The probe writes the test's bundles under the team's
`.fantastic/bundles/`, which the kernel's bundle watch loads. A created worker runs on the lead's backend (its
handler and provider fields) with the lead's model: the create names none.

The plug is one script with lanes (`backends/scripted.py`): `main` is the lead, `w1`/`w2` the
workers (the lead's `send` after each create carries `[lane:w1]`); w2 waits for w1. A worker's last turn is its report to
the lead, a plain `send` (#247: no `report` verb; it gives the parent a turn, which answers it) and the lead
awaits (held until both lanes are served), then deletes both. The lead's kick-off `send` to a child is a plain one: the child's whole first answer reaches the lead later as its next turn, which the script takes as the next step; the lead's `git log` waits for both lanes; `{{id:1}}` / `{{id:2}}` in its delete calls are the minted ids from the create replies.

Checks: solved; two `create` calls; both workers asked the model; each report reached the lead and gave it a turn; the record set after is the record
set before (both workers deleted); the registry counts none running.

The team notice (#539): the lead got none for the two workers it made and deleted itself. The probe, as the
coding CLI, adds a worker under the lead and deletes it: the cadencer names it to the lead both times, and the
worker gets its own notice, which says whom to report to.

Mutation: drop the lead's two `delete_agent` turns from `script.json` and the record set differs.

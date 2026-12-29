# cli/worker_reaches_its_tools_by_id

Free, scripted. Team #508 and #509: a worker the lead starts through the registry on the STOCK
worker card (no test card is laid) reads the ids its `can` holds:

- its brief names its exec and its file bridge by id (`worker_exec`, `worker_files`), in its list
  and in its calls, and no agent it holds no line on (`bundles`, `tasks`, `github`, `kernel_state`);
- it shows the report's payload form once: `{"type": "send", "text": "done TASK: RESULT"}`.

The scripted worker then calls its exec (`run true`) and its file bridge (`write note.txt`) by
exactly those ids: the run answers exit code 0 and the file is in the work folder. It sends a
report in another form (`message`) as its last call of the pass, as a hosted model did: the
lead refuses it, and the refusal wakes the worker at once (base: a refusal wakes, an ack does
not), naming the verb to use. Its report in the form the card shows then reaches the lead in one
call, and the lead reads it and deletes the worker.

Between its `run` and its `write` it waits as its card says (#399): it starts a command (`start`: a second's
sleep, then a line) and ends its pass with no further call. Its next turn plays only for a message
(`on_message`), so an exec that sends no end leaves the script unplayed. Checks: the request it
wakes to holds `[exec job N ended]` and the line the command printed; no `status`, `tail` or
`output` reached the exec.

Mutation: give the worker's turn after the `start` a `status` call, and the last check fails.

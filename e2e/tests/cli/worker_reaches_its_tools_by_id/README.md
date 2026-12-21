# cli/worker_reaches_its_tools_by_id

Free, scripted. Team #508 and #509: a worker the lead starts through the registry on the STOCK
worker card (no test card is laid) reads its directive with the ids of its own `can`:

- its brief names its exec and its file bridge by id (`worker_exec`, `worker_files`), in its list
  and in its calls, never by a role's name (`EXEC`, `FILES`), and offers no role it is not
  granted (`BUNDLES`, `TASKS`, `ROOT`, `GITHUB`); the card's role line is gone;
- it shows the report's payload form once: `{"type": "send", "text": "done TASK: RESULT"}`.

The scripted worker then calls its exec (`run true`) and its file bridge (`write note.txt`) by
exactly those ids: the run answers exit code 0 and the file is in the work folder. It sends a
report in another form (`message`) with the `done` that ends its pass, as a hosted model did: the
lead refuses it, and the refusal wakes the worker at once (base: a refusal wakes, an ack does
not), naming the verb to use. Its report in the form the card shows then reaches the lead in one
call, and the lead reads it and deletes the worker.

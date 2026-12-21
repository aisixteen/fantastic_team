# cli/worker_reaches_its_tools_by_id

Free, scripted. Team #508 and #509: a worker the lead starts through the registry on the STOCK
worker card (no test card is laid) reads its directive with the ids of its own `can`:

- its brief names its exec and its file bridge by id (`worker_exec`, `worker_files`), in its list
  and in its calls, never by a role's name (`EXEC`, `FILES`), and offers no role it is not
  granted (`BUNDLES`, `TASKS`, `ROOT`, `GITHUB`); the card's role line is gone;
- it shows the report's payload form once: `{"type": "send", "text": "done TASK: RESULT"}`.

The scripted worker then calls its exec (`run true`) and its file bridge (`write note.txt`) by
exactly those ids: the run answers exit code 0 and the file is in the work folder. Its report,
in the form the card shows, reaches the lead in one call: one `send`, no refusal, and the lead
reads it and deletes the worker.

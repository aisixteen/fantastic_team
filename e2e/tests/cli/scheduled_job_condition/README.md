# cli/scheduled_job_condition

Free, scripted. Team #447: a scheduled job, set up with the four calls the README gives (a
scheduler `scheduler_coverage` under the lead with its two lines, its task, its schedule every
2 s behind a command on `worker_exec`). The command prints one line while the file `flag` is in
the worker exec's folder.

- No `flag`: three ticks, no fire, no failed check in the scheduler's history and no request at
  the model server.
- `flag` written: the lead gets the job's message. The scripted lead pauses the job's scheduler,
  sets the task running, runs the command that removes `flag` (the work), reports, sets the task
  done and resumes the scheduler. The check that runs at the resume prints nothing.

Checks: every scripted turn was played and none was asked past the end; exactly one job message
is in the lead's conversation and one fire in the scheduler's history; the scheduler is not
paused at the end; the task is `done` again and holds the run's report.

Mutation: drop the turn that removes `flag` and the check at the resume fires a second message:
"none past the end" and "exactly one job message" fail.

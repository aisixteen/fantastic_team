# cli/checkin_unchanged_quiet

The check-in text carries the sentence "If the status is unchanged since your last check-in, answer "unchanged" and make no call." (#415); a lead that follows it sends no status message on a check-in with nothing new.

The scripted lead gets a task, makes one worker that reports at once and stays idle (its report gives the lead its next turn: a `send`'s ack gives the sender none; its lane lets the check-in ticks drive the lead's later turns), makes its own scheduler (`lead_checkins`) and schedules its check-in with the exact text. It answers the task with a status (`say`) and no call. First check-in: one status and no call. Second check-in (nothing changed): the answer "unchanged" and no call. Then it deletes its scheduler and ends with a text and no call.

Checks: every scripted turn was played; the check-in request the lead received carries the sentence exactly; the person got the task answer and exactly one check-in status (the second check-in added none); a check-in reached the lead, no schedule is left.

Mutation: give the second check-in turn a `say` and "exactly one check-in status" fails.

The check-in only while a task runs (#482): the schedule carries the card's condition (`only_if`: `tasks` lists a task `running`). The lead records its worker's task as running before it schedules, and a third check-in has it set the task done. The probe then counts the scheduler's own ticks (`run_count`): three ticks with no running task bring no check-in to the model server. The probe adds a second running task, and the next check-in comes; it is the one that ends the script.

Mutation: drop `only_if` from the script's `schedule` call, or the `bundle:task_registry.tools` line of `scheduler.tools` in `crates/team/blueprint.yaml` (the condition is then refused and no check-in comes at all).

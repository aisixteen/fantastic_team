# cli/checkin_unchanged_quiet

The check-in text carries the sentence "If the status is unchanged since your last check-in, answer "unchanged" and make no call." (#415); a lead that follows it sends no status message on a check-in with nothing new.

The scripted lead gets a task, makes one worker that reports at once and stays idle (its report gives the lead its next turn: a `send`'s ack gives the sender none; its lane lets the check-in ticks drive the lead's later turns), makes its own scheduler (`lead_checkins`) and schedules its check-in with the exact text. It answers the task with a status (`say`) and no call. First check-in: one status and no call. Second check-in (nothing changed): the answer "unchanged" and no call. Then it deletes its scheduler and ends with a text and no call.

Checks: every scripted turn was played; the check-in request the lead received carries the sentence exactly; the person got the task answer and exactly one check-in status (the second check-in added none); a check-in reached the lead, no schedule is left.

Mutation: give the second check-in turn a `say` and "exactly one check-in status" fails.

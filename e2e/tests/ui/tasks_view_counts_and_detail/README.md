# ui/tasks_view_counts_and_detail (free)

The task registry's view (`crates/task_registry/src/view.html`), opened from the agent list of the
team page in a real Chrome (#377, the Rust twin of the Python UI test of #351). Function only.

Twelve tasks are added with the registry's `add` before the browser opens, as the CLI leg (`mcp`, its
line on `tasks`): 2 waiting, 2 running, 1 blocked, 5 done, 1 failed, 1 paused; held by agents
(`lead`, `github`), a subtree (`lead`) and nobody; one carries a version.

Checks on the page: the head line and the key figures counted from the registry; the status legend
equals the seeded tasks per state, failed and paused included; the done group shows three and "2 more
done"; the two running tasks, and no other, show how long they have been worked on (since they were
first held); the status filter and the holder filter change the rows (alone and cleared), and each
is then picked as a person does on the part the view declares (`filter.status`, `filter.holder`, read back by
the first row's `task.id`: aisixteen/fantastic#923, one wiring check per control); a click on a task
shows its tracker, holder and version; a task added outside the page (operator `add`) shows in the
counts without a reload (the view follows the registry's `task_changed`, never a timer; its one
timer writes the shown times again once a minute and reads nothing). No page error.

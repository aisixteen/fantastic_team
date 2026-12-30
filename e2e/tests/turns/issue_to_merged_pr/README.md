# turns/issue_to_merged_pr

Costs model passes; run by hand, on any `BACKEND` (anthropic by default). The whole way of an issue,
which `turns/worker_finishes_small_spec` stops at the pushed branch and `task/one_issue_to_draft_pr`
plays from a script.

The person says which issue, where its clone is and who the commits are by, no more. That the work is
a task, is reviewed, goes out as a pull request, is merged, that the issue is closed and what is
cleaned up afterwards stands in the lead's own card.

Scored (hard), from the fake forge, the clone and `tasks`; the order of the model's calls is not:
- one pull request was opened, and it is merged;
- the issue was closed, after the merge;
- the forge's `main` has the new greeting file (the issue names no file name);
- every commit of the work branch is by the author the person named;
- the task `acme/widgets#1` is `done` and holds its report;
- no agent the lead started is left (a scheduler may stay), and the clone has no worktree left.

# turns/work_with_no_repo

Costs model passes; run by hand, on any `BACKEND` (anthropic by default). The real-model twin of the
free `task/context_on_disk` (team #499).

The person puts a folder with three notes in the work folder, one of them wrong, and asks the lead to
review and improve it. There is no repository, no issue and no GitHub key. That such work is a task
too, and when it is done, stands in the lead's own card.

Scored (hard), from the files, `tasks` and the tree:
- the wrong number is corrected, what was right is kept, each note names a source;
- the work is one task (its parts sit under it), `done`, with its report;
- no github connector was made and nobody turned the folder into a repository;
- no agent the lead started is left (a scheduler may stay).

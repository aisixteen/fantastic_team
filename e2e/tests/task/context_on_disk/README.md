# task/context_on_disk (free)

Team #499, work with no repository and no issue: the shipped tree and a provider, no forge set up,
no GitHub key named. The person puts the folder `notes` with two files in the team's work folder,
sets the cadencer's cadence to 1 s and asks the lead to review the folder.

The scripted lead looks at the folder (`run` on `worker_exec`), adds the work to `tasks` itself
(`add`: the person's line as `source`, itself as holder, `running`) and a part per file under it,
starts two workers through `bundles` and takes a part for each (`assign`, `status running`). Its
next turn is its answer to the cadencer's `Check:` line: not completed, so it goes on and hands
the first part out. Each worker reads and writes its file through `worker_files`, runs its check
through `worker_exec` and reports; on each report the lead reads the file, records the part
(`status done`, `report`) and deletes the worker with `keep_memory`; then it records the whole
task `done` with its `report` and answers the person.

Asserts: every scripted turn played, none past the end; the rows show `add`, `create`, the
worker's `write` and `run`, `status`, `report` and `delete_agent` in order; the lead and its workers
called no agent on `team_git.tools` or `team_github.tools` and made no `create_agent` (the log
names each call's caller), and no connector exists that the shipped tree did not have; both files hold what their workers wrote; `tasks`
shows the task `done` with the person's line as `source`, its report and the lead in its
history, and both parts under it, done, each reported for its worker; the lead was asked the
check while its parts ran and again after everything was done; no worker is left; no delivery
of the cadencer failed; the team stops on SIGTERM.

A free test: `cargo run --manifest-path e2e/Cargo.toml -- --free --no-model --group task --id context_on_disk`.

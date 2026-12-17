# fresh_team_has_its_folders

Free. A team started in an EMPTY folder (the harness makes nothing in it: no `work`, no
`sandbox`) must make, at its first start, the folders its seeded tools point at:
`worker_exec`'s `cwd` (`work`), its `HOME` (`sandbox/home`) and `worker_files`'s `root`
(`work`). Seen live on a new box: the worker's first `run` failed with
`spawn failed: No such file or directory: <team>/work` until a person made the folder.

The other cli tests make these folders themselves before the start (`cli::boot`), so they
never saw it.

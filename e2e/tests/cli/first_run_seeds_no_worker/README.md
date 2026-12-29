# cli/first_run_seeds_no_worker (free)

Team #192: nothing coding is made by default. A first run in an EMPTY folder, by the CLI
(`--headless`) and by the app (`fantastic_team_app --port N --dir FOLDER`, the kernel in the
app's own process), seeds the blueprint's lead and its tool agents only. Workers are created
through the registry; another repo's github connector is made by the lead (#414).

Asserts, for each of the two first runs: the lead is the one agent running a team card (a name
the registry's `reflect` lists), and it sits under the root; no agent runs the chat base
(`ai_chat.tools`); one github connector (`team_github.tools`) is seeded; under the lead sit exactly its
seven tools (`bundles`, `tasks`, `cadencer`, `github`, `worker_exec`, `worker_files`,
`github_credentials`), each a tool bundle. And the registry offers the `worker` card. Without the
app built next to the team binary only the CLI half runs (it says so in the log).

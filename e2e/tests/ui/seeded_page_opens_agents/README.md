# ui/seeded_page_opens_agents (free)

The page of a never-used folder: the product's own seed (`crates/team/blueprint.yaml`), no record
written by the test (#377, the Rust twin of #351's Python UI test). Function only.

The first `webui --port` start seeds the folder and serves the base canvas page. Checks: the agent
list holds the seeded `lead`, `tasks`, `github` and `bundles`; a click on each opens that agent's own
view: the lead's chat with its composer and its name; the task registry's view with no task yet; the
connector's view with its auth mode (`local`: the seed holds no credential); the bundles registry's
view listing the shipped bundles (`lead`, `project_lead`, `worker`). `worker_exec` and `exec` open stopped;
their start button opens a shell, and a typed command runs there and shows its answer. No page error.

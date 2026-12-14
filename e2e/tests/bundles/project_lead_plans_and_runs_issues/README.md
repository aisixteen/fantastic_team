# bundles/project_lead_plans_and_runs_issues (free)

The coder `project_lead` (#185, extended) over 4 fake issues, on the scripted model and the fake forge: "do your best choice", a proposed tree, then "yes", two workers are started through the registry, each opens its PR, and the tree stays.

How it runs: the team has a lead (unused). The probe copies the repo's `bundles/` folder into the run dir, then `create`s `project_lead` through the bundles agent as the operator, names it on the credential store, the connector and the task registry, and chats to it.

## Ordering assumptions (the scripted plug is ONE ordered script for all agents)

Only one agent has a model request open at a time, so the script's order is the run's order:

1. The project_lead reads (`github issues`, then who runs below it: `reflect {tree: ids, handler_modules: [worker]}` on its own id; tool calls, not model requests), then answers with the proposal and a `done` call, which ends its run. A plain text turn would not: an agent answers its own reply once more, a request that would take the next script turn. No worker exists yet.
2. After the probe says "yes" it spawns worker 1 and ends its run again. The worker's first message is refused on its key (the `small` tier names a ref the store does not hold), so it asks the model nothing. This makes the order certain: a key read refused only by a missing grant was seen to succeed now and then, and a worker that asked the model at once would take the project_lead's next script turn.
3. The probe then plays the lead's admit step: it gives the worker its own `can` line on the connector (`github: {call: ['*']}`, grant model v9: the tool keeps no list of callers), and sends it its task again. The worker opens its draft PR (`pr_create` on `github`, its `title` inside `<payload>`) and sends its parent a message (`send` to the project_lead, which `create` lets it make, team#247; the script names the project_lead as `{{pl}}`, bound once it is spawned). That message starts the project_lead's turn while the worker waits for the reply (one request open at a time), then the worker plays its closing line.
4. The probe sends the project_lead "continue"; it spawns worker 2 the same way; a last "continue" gets the plan updated in place.

## Asserts

Before "yes": two model requests, no worker in the root's reflect, only the project_lead running. The proposal names all four issues and is still in the project_lead's next request. A worker asked the model nothing before it was admitted. After: the fake forge holds two draft PRs from `team/issue-1` and `team/issue-2`, the root's reflect lists both workers by id, each worker's `send` to its parent started a project_lead turn (that request holds the worker's text and the proposal), the project_lead and both workers are still in the tree, no `delete_agent` was sent, and the last answer ticks the plan in place. The project_lead's reads show in the team's log.

## Skipped, with a note

The chat entry in the dispatcher, the plan shown and updated in place, and the approval gate are LATER (UI) items of #185: the probe chats through the agent's own `send`, and the plan is the project_lead's reply text.

## Known gaps this test works around

- Spawn gives the new agent no `can` line on the tools, and only an agent holding an `update` (or `create`) line on it, or the operator, can write one. The project_lead has no `kernel` grant, so a sub-lead cannot admit its own workers: the probe does it as the operator.
- The worker card (the old worker text) grants no connector; a team whose workers open PRs gives them `github` on its own worker card.

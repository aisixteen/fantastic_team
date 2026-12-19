# web/lead_create_shows_in_chat (free)

A click test in the team page (#462, the lead's create in its chat: #457, #461). It reuses base's
`fantastic-e2e` UI layer (`Ui::agents_list`, `Ui::chat_of`, `Chat::say`, `rows_until`, `sequence`) and
adds nothing to base. The model is the team's scripted plug: no key, no network.

Start: the shipped team (`setup: cli_base provider_{{provider_shape}} lead_create`, the bundles registry
on) served by `webui --port`, opened in a real Chrome on the main canvas.

The person clicks `lead` in the agent list and writes to it in its chat. The script: turn 1 the lead
calls `bundles` `create` (bundle `worker`); turn 2 `done`, played once the create's end is in
(`scripted::create_pending`).

Checks:
- the chat's tool row shows the `create` call (the run titled by its verbs, `create, done`; opened, it
  names `bundles`);
- the create's reply, in its opened tool row, shows the ack `{id, bundle: "worker", status: "running"}`;
- a later row from `bundles` shows `[bundles create done] {id, bundle, provider, model}`;
- the new id (`scenarios::creates_of`) is a row in the agent list;
- the script is consumed, and the worker, created with no task, made no model request (every request is
  the lead's lane);
- the page logs no error.

Chrome lanes: base's launcher caps browser tests by its own `CHROME_GROUPS` (`canvas`, `home`,
`canvas_user`); the team's `web` group is not in that list, so its tests take ordinary lanes. The group
holds a handful of tests, under the Chrome lane ceiling, so no cap is set here.

Mutation: drop turn 1 from `script.json`; no create row, no end and no new agent-list row.

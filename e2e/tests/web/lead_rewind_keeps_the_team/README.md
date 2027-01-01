# web/lead_rewind_keeps_the_team (free)

A click test in the team page (fantastic#1355, the rewind of a chat to an earlier message). It reuses
base's `fantastic-e2e` UI layer and adds nothing to base. The model is the team's scripted plug: no key,
no network.

Start: the shipped team (`setup: cli_base provider_{{provider_shape}} lead_create`, the bundles registry
on) served by `webui --port`, opened in a real Chrome on the main canvas.

The person writes to the lead; the scripted lead makes one worker through `bundles` and ends its pass
once the create's end is in. The person then presses "back to here" on the chat's first message, which the lead's setup wrote, and confirms.
The page's leg holds `stop` and `context_fold` on the lead (`blueprint.yaml`), so the rewind happens in
the lead's own chat.

Checks:
- the press asks first; confirmed, the chat shows what it showed before the person wrote and one line
  "N rows set aside · show";
- a press on the line shows the rows set aside, the `[bundles create done]` message among them;
- the lead and its worker are still rows in the agent list, and the tree holds exactly the agents it held;
- the rewind made no model request;
- the page logs no error.

It needs the chat page of fantastic#1355 in the pinned fantastic commit: on an older pin the chat has no
"back to here" and the first press fails.

Mutation: take `context_fold` out of the page leg's line on `lead` in `blueprint.yaml`; the confirm is
refused at the gate, the chat keeps every row and no line shows.

# lead_creates_program_agent

Free, scripted. The team's lead makes a PROGRAM agent (`py_agent.tools`, custom code) through
the registry, as on the live box (a web search tool the lead was asked to build):

1. `bundles create {bundle: py_agent.tools, id, fields: {starter: python_agent, folder,
   exec_bridge_id, file_bridge_id, agents: [exec agent, file agent]}}`: all three are made in
   one call (fantastic #1325); the shipped starter writes its program into a new folder under
   the work folder and runs it; the lead calls its `hello`.
2. The lead rewrites `agent.py` there through `worker_files` (its own code: one verb, `echo`),
   deletes the first agent and makes a new one on that folder (`command`, `args`, `verbs`),
   then calls `echo`.

Checked: both makes end `done` and each agent sits under the lead with no line handed out
(`can` empty), its exec agent and its file agent below it, the exec agent with the one line
`result` on it, and both gone with it when it is deleted; each verb's answer reaches the lead's model; and THE PAGE SEES IT LIVE: on the
registry's own stream, watched through the web host as the team page does, each make's
`agent_done` (`done`) and a `fleet_changed` `added` for each new agent, and one `fleet_changed`
`removed`, naming its bundle, for the starter agent the lead deletes (#474).

Mutation: have `fleet_bundles` in `crates/agentic_resources/src/lib.rs` return the cards alone and
no `fleet_changed` comes; drop the `removed` arm of `lifecycle_of` and the `removed` check fails.

Seen live: the registry refused it (`'lead' holds no create of 'py_agent.tools' under
'lead'`): the shipped rules name no `py_agent.tools` for the lead, and no lines for it.

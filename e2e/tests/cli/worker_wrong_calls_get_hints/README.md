# cli/worker_wrong_calls_get_hints

Free, scripted. The wrong calls a real worker made on the live box, each answered with its fix
in the refusal the worker reads next, so a model can correct itself in one step:

| the worker's call | seen live | the refusal must say |
|---|---|---|
| `message` to its lead | `unknown verb 'message'` | the verbs the lead answers (`send`) |
| a JSON call with a stray `}` after it | (live: the xml form refused it, naming the `}`) | nothing: the call runs |
| `run` with `timeout` | `run takes command/args/tail/pty` | the args `run` takes |
| `run` with a shell line as `command` | a spawn failure | nothing: the line runs |
| `tail` with `lines: 1000` | `max 500` | the cap |
| a call cut before its end | | that it is malformed and nothing ran; the call written next runs |

Then the worker's corrected `send` reaches the lead (`done: HINTS-OK …`).

The same worker then gets its next task as the lead's card says (#102, #114): the lead sends
`context_clear` alone in one turn, reads the clear's answer, and sends the task in its next turn.
The worker says it is half done and ends its pass; the lead nudges it with no clear, and it reports
`done count: COUNTED-OK`. Checks: the lead's turn that hands the task out read the clear's reply;
the worker's first request of the new task holds that task and nothing of the first one; the
request the nudge woke still holds the task.

That a real lead decides to do so only a real model can show; the card's words are guarded by
`crates/team/src/bundles.rs::cards_keep_their_key_text`.

Mutation: put a `send` in place of the `context_clear` in `script.json` and the clear's checks fail;
clear before the nudge and the nudge's check fails.

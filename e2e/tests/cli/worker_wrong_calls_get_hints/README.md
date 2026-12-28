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

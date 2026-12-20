# cadencer/refused_key_set_again (free)

Team #450, a key refused and then set again on the RUNNING team. Bundles mode, as
`driver/rulebook_reply_and_escalation`. While the plug takes the run's key, the lead starts a
`project_lead` that starts one worker and puts it on `half_done` (running), and a second
`project_lead` with no member: the probe gives it a scheduler of its own (a tool, like a lead's
check-in scheduler) and the task `lone_task` (running). Then the plug takes only a new key
(`Scripted::accept_only`): every request with the team's key is answered 401
`authentication_error` and takes no turn. The operator sends the lone lead and the worker one
message each (both passes are refused) and sets the cadence to 1s and `stall_after` to 0.

The provider's key store names an environment variable (the `env` backend, as `cli::add_provider`
makes it). The operator sets the key again with the existing verbs only: `set` on the env store is
refused; `update_agent` moves the ref to a store (`backend: file`, its host kept); `set` stores a
key the plug still refuses (the next request reads it from the store and is refused); `set` stores
the new key. Nothing is restarted and no message is sent after that.

Asserts: both passes were refused; while the key is refused the lone lead is woken again
(`wake: you hold lone_task`, twice at least) and the project lead's digest shows the worker
`STALLED`, and no turn is played; an env store takes no `set`; the ref moves to a store; the store's
refused key is read at the next request; once the new key is set every turn is played, none past
the end: the lone lead on its wake, the project lead on its digest (it sends the worker on), the
worker on its lead's message; every request played after it carries the new key; no delivery
failed.

Mutation: make `is_lone` in `crates/team/src/cadencer.rs` count every child again
(`children_of(tree, &n.id).is_empty()`): the lone lead, which has a tool under it, is never woken
and the test fails.

# gpu_cli/precreated_1_2

The gpu twin of `cli/precreated_1_2` (#237): a lead and two workers (`w1`, `w2` under `lead`) made by calls
under fixed ids, then rehydrated by a restart, each worker able to call the exec agent. The lead is asked, in plain words,
to have `w1` fix adder.py and `w2` muler.py, committed, and to check the test. A real model answers; there
is no script.

Waits for the lead's `done` (or the test's `timeout`), then checks, as the cli test does: solved; the same
3 agents under the same parents, nothing extra. No agent is created, so this test does not depend on
aisixteen/fantastic#467.

Then a second task for a worker that already had one (team #114): the lead is asked to have `w1` add a
function `sub` to adder.py. Its card tells it to clear a worker's context first and to hand the new task out in
a later answer, because the calls of one answer run at the same time; the ask does not say so. Read from the
lead's stored rows: a `context_clear` to `w1` in an answer before the one that sends it the task. Then `sub` is
committed and right, `add` still is, and the work tree is clean. Both tasks share the test's `timeout`.

Needs `VLLM_ENDPOINT`, `FANTASTIC_AI_MODEL`, `VLLM_KV_SLOTS` (1 or 2) and `VLLM_KV_OVERFLOW`; without one
the test is `SKIP`. See `e2e/README.md`, "The gpu tier".

Request knobs: the plug's knobs (`max_tokens`, sampling) are the shipped provider's (fantastic#632), set with its other fields; the CLI's leg sets the lead's `provider_id`, `model` and `call_form` (its shipped line), and a chat carries no knob.

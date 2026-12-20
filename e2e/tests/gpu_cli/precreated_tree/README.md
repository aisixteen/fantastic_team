# gpu_cli/precreated_tree

**Shape:** 4 agents: the lead, one sub-lead `s1`, and its two workers `w1` (adder.py) and `w2` (muler.py).

The gpu twin of `cli/precreated_tree` (#237): a lead, sub-leads `s1`, and a worker under each
(`w1` and `w2` under `s1`), all made by calls under fixed ids, then rehydrated by a restart. The lead is asked, in
plain words, to have the sub-leads get adder.py and muler.py fixed through their workers, committed. A real
model answers; there is no script.

Waits for the lead's `done` (or the test's `timeout`), then checks, as the cli test does: solved; the tree
is unchanged. No agent is created, so this test does not depend on aisixteen/fantastic#467.

Needs `VLLM_ENDPOINT`, `FANTASTIC_AI_MODEL`, `VLLM_KV_SLOTS` (1 or 2) and `VLLM_KV_OVERFLOW`; without one
the test is `SKIP`. Five agents share at most 2 live conversations on the shared GPU: see `e2e/README.md`,
"The gpu tier".

Request knobs: the plug's knobs (`max_tokens`, sampling) are the shipped provider's (fantastic#632), set with its other fields; the CLI's leg sets the lead's `provider_id`, `model` and `call_form` (its shipped line), and a chat carries no knob.

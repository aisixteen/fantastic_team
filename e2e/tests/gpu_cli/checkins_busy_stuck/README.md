# gpu_cli/checkins_busy_stuck

The real-model twin of `cli/checkins_busy_stuck` (#284), around the outcome a real model can show. A lead with a bundles registry (the `sublead` bundle of `cli/checkins_busy_stuck/bundles/`, the `worker` bundle of `cli/create_bundles/`) is asked, in plain words, to fix `muler.py` itself, to create one sub-lead for `adder.py`, to commit, to look at the sub-lead on each of its check-ins and to delete it when it has reported. A real model answers; there is no script.

**What is not twinned.** The scripted test forces a verdict: one sub-lead is made slow (a scripted `delay`) so that it reads `generating` on both check-ins, the other is made to sit idle so that it reads not generating with no new row twice, and the checks assert that the lead left the first alone and stopped the second. A real model cannot be made to hang on cue, and the test must not fake it (no stuck agent is planted, no verdict is asserted). The busy-is-never-stuck rule itself is in the lead's check-ins paragraph, the same text the scripted lead's record carries.

Checks (outcomes only): the lead answered `done`; solved (the test passes on HEAD, the fix is committed); at least one sub-lead was created; no created agent is left; no orphans; the records are the ones it started with (a lead's scheduler may stay); the registry counts only what ran at start; the lead made its check-in scheduler and was woken by it. The `stop` calls the lead made are printed, not asserted.

Needs `VLLM_ENDPOINT`, `FANTASTIC_AI_MODEL`, `VLLM_KV_SLOTS` (1 or 2) and `VLLM_KV_OVERFLOW`; without one the test is `SKIP`. See `e2e/README.md`, "The gpu tier".

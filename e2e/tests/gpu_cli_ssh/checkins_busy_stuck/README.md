# gpu_cli_ssh/checkins_busy_stuck

`cli_ssh/checkins_busy_stuck` on a real model (the gpu tier, #284): the vllm plug, no script. How the lead is told, the SKIP rules and the box are in `e2e/README.md` ("The twins"). The lead is asked in plain words to fix `muler.py` on the clean box over ssh, to create one sub-lead here (the `sublead` bundle of `cli/checkins_busy_stuck/bundles/`) for `adder.py`, to look at it on each of its check-ins, and to delete it when it has reported.

**What is not twinned.** The scripted test plants a slow sub-lead (it reads `generating` on both check-ins and must be left alone) and an idle one (not generating, no new row twice: it must be stopped, `task failed: …`). That verdict depends on scripted timing; a real model cannot be made to hang on cue and the test does not fake it. The checks are those of `gpu::ssh_create_run`: solved, no created agent left, the records are the ones it started with, something was created, both sides' commits landed on the git server, the box clean and removed.

```
BACKEND=vllm cargo run --manifest-path e2e/Cargo.toml -- --group gpu_cli_ssh --id checkins_busy_stuck
```

Request knobs: the plug's knobs (`max_tokens`, sampling) are the shipped provider's (fantastic#632), set with its other fields; the CLI's leg sets the lead's `provider_id`, `model` and `call_form` (its shipped line), and a chat carries no knob.

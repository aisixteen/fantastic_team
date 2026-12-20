# gpu_cli_ssh/precreated_tree

**Shape:** 4 agents: the lead, one sub-lead `s1`, and its two workers `w1` (adder.py) and `w2` (muler.py).

`cli_ssh/precreated_tree` on a real model (the gpu tier, #237, #242, #252): the vllm plug, no script. How the lead is told, the SKIP rules and the box are in `e2e/README.md` ("The twins").

```
BACKEND=vllm cargo run --manifest-path e2e/Cargo.toml -- --group gpu_cli_ssh --id precreated_tree
```

Request knobs: the plug's knobs (`max_tokens`, sampling) are the shipped provider's (fantastic#632), set with its other fields; the CLI's leg sets the lead's `provider_id`, `model` and `call_form` (its shipped line), and a chat carries no knob.

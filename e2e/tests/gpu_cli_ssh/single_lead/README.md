# gpu_cli_ssh/single_lead

`cli_ssh/single_lead` on a real model (the gpu tier, #237, #242, #252): the vllm plug, no script. Part A (the lead laid as a record file), with a box of its own; part B (fantastic's recipe, the root AI `ai`) is gone with the recipe (base#1165). How the lead is told, the SKIP rules and the box are in `e2e/README.md` ("The twins").

```
BACKEND=vllm cargo run --manifest-path e2e/Cargo.toml -- --group gpu_cli_ssh --id single_lead
```

Request knobs: the plug's knobs (`max_tokens`, sampling) are the shipped provider's (fantastic#632), set with its other fields; the CLI's leg sets the lead's `provider_id`, `model` and `call_form` (its shipped line), and a chat carries no knob.

# gpu_cli_ssh/lead_creates_two

`cli_ssh/lead_creates_two` on a real model (the gpu tier, #237, #242, #252): the vllm plug, no script. How the lead is told, the SKIP rules and the box are in `e2e/README.md` ("The twins").

```
BACKEND=vllm cargo run --manifest-path e2e/Cargo.toml -- --group gpu_cli_ssh --id lead_creates_two
```

Request knobs: the CLI's leg sets the lead's `provider_id`, `model` and `max_tokens` only (its shipped line); the plug's other knobs come from the lead card or the backend's defaults, not from the setup.

# gpu_cli_ssh/single_lead

`cli_ssh/single_lead` on a real model (the gpu tier, #237, #242, #252): the vllm plug, no script. Parts A (the lead laid as a record file) and B (fantastic's recipe, the root AI `ai`), each with a box of its own. How the lead is told, the SKIP rules and the box are in `e2e/README.md` ("The twins").

```
BACKEND=vllm cargo run --manifest-path e2e/Cargo.toml -- --group gpu_cli_ssh --id single_lead
```

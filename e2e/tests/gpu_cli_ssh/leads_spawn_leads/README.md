# gpu_cli_ssh/leads_spawn_leads

**Shape:** 4 agents at most: the lead spawns one sub-lead `s1`; `s1` spawns one worker per file (`w1` adder.py, `w2` muler.py) and deletes both; the lead deletes `s1`.

`cli_ssh/leads_spawn_leads` on a real model (the gpu tier, #237, #242, #252): the vllm plug, no script. How the lead is told, the SKIP rules and the box are in `e2e/README.md` ("The twins").

```
BACKEND=vllm cargo run --manifest-path e2e/Cargo.toml -- --group gpu_cli_ssh --id leads_spawn_leads
```

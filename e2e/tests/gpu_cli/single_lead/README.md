# gpu_cli/single_lead

The gpu twin of `cli/single_lead` (#237): one lead solves the shared fixture (a git repo with one
failing test; solved = the test fails on the start commit, passes on HEAD, the work tree is clean) on
a real model, the shared vLLM server, with no script.

- A, the lead laid as a record file under the fixed id `lead`, with the vllm record, before the first
  start of `fantastic_team --headless`.
- B, fantastic's recipe (`--headless ai vllm …`, the root AI `ai`): gone with the recipe (base#1165);
  it waited for fantastic#518 and never ran.

The probe hands the lead the task in plain words (`helpers/gpu_cli.py TASKS`), waits for the lead to
answer `done` (or the test's `timeout`), then checks: solved, and the records are the ones the run
started with. Which tool it called first and how many turns it took are not asserted; the log has a
`report:` line for them.

Needs `VLLM_ENDPOINT`, `FANTASTIC_AI_MODEL`, `VLLM_KV_SLOTS` (1 or 2) and `VLLM_KV_OVERFLOW`; without
one the test is `SKIP`. `VLLM_API_KEY` is optional. See `e2e/README.md`, "The gpu tier".

Run: `BACKEND=vllm cargo run --manifest-path e2e/Cargo.toml -- --group gpu_cli --id single_lead`

Request knobs: the plug's knobs (`max_tokens`, sampling) are the shipped provider's (fantastic#632), set with its other fields; the CLI's leg sets the lead's `provider_id`, `model` and `call_form` (its shipped line), and a chat carries no knob.

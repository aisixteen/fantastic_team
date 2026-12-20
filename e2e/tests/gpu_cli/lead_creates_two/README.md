# gpu_cli/lead_creates_two

The gpu twin of `cli/lead_creates_two` (#237): a lead with a bundles registry (fantastic's
`agentic_resources`, `FANTASTIC_AGENTIC_RESOURCES=1`; the bundle `cli/create_bundles/worker/bundle.yaml`,
its model the lead's) is asked, in plain words, to fix the failing test with two workers (one file each),
to commit, and to delete the workers it created. A real model answers; there is no script.

Start: the shipped lead and `bundles`, set up by calls under the fixed ids
`lead` and `bundles` before the first start of `--headless`. The tier carries the model's `credentials`, like any AI that needs a key.

Waits for the lead's `done` (or the test's `timeout`), then checks, as the cli test does: solved; two
`create` calls; the records are the ones it started with (both workers deleted); the registry counts none
running. The model's own path (turn counts, which call first) is only reported.

**Depends on aisixteen/fantastic#467 (reach race).** Until it merges, the workers this test creates
carry the tier's `credentials` and are expected to fail their first turn, so `solved` fails: that is
the open bug, not this test. A run is not a regression for the suite until #467 is in the binary.

Needs `VLLM_ENDPOINT`, `FANTASTIC_AI_MODEL`, `VLLM_KV_SLOTS` (1 or 2) and `VLLM_KV_OVERFLOW`; without one
the test is `SKIP`. See `e2e/README.md`, "The gpu tier".

Request knobs: the plug's knobs (`max_tokens`, sampling) are the shipped provider's (fantastic#632), set with its other fields; the CLI's leg sets the lead's `provider_id`, `model` and `call_form` (its shipped line), and a chat carries no knob.

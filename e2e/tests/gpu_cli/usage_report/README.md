# gpu_cli/usage_report

The real-model twin of `cli/usage_report` (#272): after one lead has solved the fixture on a real model (the `single_lead` task, in plain words, no script), the usage report is read from the team with the surface that exists, the provider's `usage` verb. No verb is added.

Checks (outcomes, never the model's own path or its turn count): the report has `by_model` and `by_agent`; the one model the run used has at least one request and input and output tokens; with no `prices` on the record there is no `cost_usd` (never $0); `by_agent` holds the lead's chat id; the team total's requests and tokens are the sum of the models and of the agents; the same report read twice is unchanged while no turn runs; a `prices` map that names other models only leaves the model `unpriced`; a `prices` map that names the model gives `cost_usd` per model, per agent and in total, equal to its tokens at those prices.

The real plug's own request count is printed, not asserted: a failed request may be counted by one side only.

Needs `VLLM_ENDPOINT`, `FANTASTIC_AI_MODEL`, `VLLM_KV_SLOTS` (1 or 2) and `VLLM_KV_OVERFLOW`; without one the test is `SKIP`. See `e2e/README.md`, "The gpu tier".

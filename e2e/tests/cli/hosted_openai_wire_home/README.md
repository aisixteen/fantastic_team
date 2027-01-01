# cli/hosted_openai_wire_home

Free. Team #510: a fresh team home comes up with the blueprint's provider, unconfigured, and a lead
that names no provider and no model. The README's "A hosted model on the OpenAI wire" documents the records to lay for a hosted
model on the OpenAI chat-completions wire. This test lays exactly those records, read from the
README's own yaml blocks (the example endpoint, host and model replaced by the test server's, the sampling values and the call form by the test's), so
the README and the test cannot drift apart:

1. the first run seeds the home and stops before any message;
2. the provider's record gets `handler_module: openai_backend.tools`, `endpoint`, `model`, `temperature`,
   `top_p` and `credentials`; a key store `provider_keys` (the `env` backend, the key in `MODEL_API_KEY`) is
   written under it; the lead's record gets `provider_id`, `model` and `call_form`;
3. the team starts again with `MODEL_API_KEY` in its environment and gets its first message.

Base's scripted OpenAI-wire server (`fantastic_e2e::mocks`, the vLLM wire) takes only that key and
answers the one pass with `HOSTED-OK` and no call, which ends it. Asserts: the provider runs on the laid
bundle, the server got one chat-completions pass for the laid model with the key from the
environment and the laid sampling values, and the lead's history holds the answer. No paid model, no network.

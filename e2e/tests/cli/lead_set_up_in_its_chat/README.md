# cli/lead_set_up_in_its_chat

Free. A fresh team home: the lead names no provider, so fantastic's setup backend (the stock agent
`setup`, a script) asks in the lead's own conversation.

1. The first question stands while the cadencer beats every second: no message of its reaches the
   lead, and the lead's `status` says `no_model`.
2. The questions are answered for an OpenAI-wire server (`fantastic_e2e::mocks`). The shipped,
   unconfigured `provider` is not among the choices. `Apply` makes `lead_provider`, tries it and puts
   the lead on it.
3. The lead answers a message through it.
4. The lead's next pass starts a worker with `create`: the worker takes the lead's provider and its
   line, answers its own message through it, and `setup` on it asks what to change.

No paid model, no network.

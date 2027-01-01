# cadencer/no_model_quiet (free)

Team #524, a lead whose pass has no model: the cadencer's question would only end one more pass with an error row every beat.

The lead's chat is cleared, so its setup is over (a team nobody has set up yet is asked by the setup: `cli/lead_set_up_in_its_chat`). Then its record loses its `model`, and the cadence is set to 1 s. The first beat asks the lead; its pass ends for want of a model, and from then on the lead's `status` says `no_model` and the cadencer sends it nothing. Then the model is set again and the person writes to the lead.

Asserts: after six beats and more the lead's history holds one question of the cadencer and one failed pass, the model got no request, and the cadencer counts one message sent; once the model is set and the person wrote, the lead answers (the scripted turn) and the cadencer's question reaches it again.

A free test: `cargo run --manifest-path e2e/Cargo.toml -- --free --no-model --group cadencer --id no_model_quiet`; CI runs it with the other free tests.

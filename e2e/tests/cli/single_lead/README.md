# cli/single_lead

One lead solves the shared fixture (a git repo with one failing test; solved = the test
passes on HEAD and the fix is committed), started the two ways #219 allows:

- A, the lead laid as a record file under the fixed id `lead`, before the first start of `fantastic_team --headless`.
- B, with fantastic's recipe (`--headless ai anthropic …`, the root AI `ai`): gone with the recipe
  (base#1165, its wizards and the `ai` word); it waited for fantastic#518 and never ran.

Checks, each variant: the test passes on HEAD and fails on the start commit, the work tree is
clean, and the record set after is the record set before the task (nothing was added).

Mutation: drop the commit turn from `script.json` and "solved" fails; make the lead
`create_agent` something in a turn and "the records are the ones it started with" fails.

Folds (team #323), as fantastic's context machine decides them (fantastic #868: a row's state is decided before its first send):
after the commit the lead makes a thought and prints a large reply (an exec `run` of ~70k characters, over fantastic's autofold
at 16000 tokens); message 1 ends with an answer of text alone, the probe reads the two rows from the lead's history and binds their ids (`bind`:
`{{row_big}}`, `{{row_thought}}`), and message 2 recalls both. Checks, from the request bodies the plug recorded
(`e2e/src/folds.rs`): the large reply is never whole in a request, only its anchor, from the request right after its call; the
thought never reaches the model whole, only its anchor, from the first request that carries its row; a recall reply is whole in
the next request and stays whole (a recall reply is never refolded); every anchor is byte-identical in every later request; the
store keeps both rows whole.

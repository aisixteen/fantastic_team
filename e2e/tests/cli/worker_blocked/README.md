# cli/worker_blocked

A worker meets a blocker and says so at once (aisixteen/fantastic_team#402). The lead (the shipped
`lead` bundle, with the bundles registry) creates one worker from the shared test card
(`tests/cli/create_bundles/worker`) and hands it a build task. The worker's first command is a tool
the sandbox does not have (`esbuild-e2e-absent`, run through `sh -c`): it fails with exit code 127. In its next pass the
worker sends the lead one message whose first line is
`blocked: esbuild-e2e-absent is not installed — …` and ends its pass. The lead, woken by that
message, relays the line to the person who sent its first message (here the CLI's `mcp` leg): the
line heads its answer's text, above its calls, and the same answer goes on (it deletes the worker
and ends).

The plug is one script with lanes: `main` is the lead, `w1` the worker; the lead's relay waits for
w1 (`after`).

Checks: the worker's command failed as a missing tool (exit code 127 in the reply the worker read);
the worker made exactly two model requests, so its `blocked:` report came in its first pass after
the failure; the report reached the lead and gave it a turn; the lead's stored answer (what the
person reads in its chat) starts with the `blocked:` line; the worker is deleted and the records are
the ones the run started with.

Mutation: drop the `say` of the lead's relay turn in `script.json`, and the relay check fails.

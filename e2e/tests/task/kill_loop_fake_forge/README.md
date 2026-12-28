# task/kill_loop_fake_forge (free)

Team #450, the kill -9 loop against the fake forge. A round is one message to the lead: its work
turn takes the issue (`tasks pull`), opens the draft pull request of `team/issue-1` (`pr_create`)
and tells the issue (`comment`), the three calls in one turn, then a text with no call. Four rounds each end in
a SIGKILL at another point, and the team is started again from the same folder after each:

1. once the forge recorded the first `POST /pulls` (the round's other calls may still be out);
2. once the forge holds the comment (the round's message may not even be read yet);
3. once the round's pass ended;
4. right after the boot, before any message.

A fifth round runs to its end. After a restart the lead's cut pass may run again by itself (the
kernel re-asks a model request the kill cut, and a message the kill left unread is read); the probe
lets it settle, then ends a pass left between the work turn and its closing text, so each round starts on
a work turn. The kernel's `[restart]` notice takes no scripted turn (`src/scripted.rs`).

The work turn is a message turn (`"on_message": true`, team #506): it is played only for a pass that
reads a message (a round's, or the probe's `Go on.`). Each reply of its three calls that lands after
its pass ended wakes the lead again; the first such wake plays the closing text, and the others take no
turn. Before, every wake took the next turn: how many wakes a round made depended on how the replies
landed (one pass or three), so a slow machine played a work turn on a reply, its calls woke more
turns, and the script ran out of step (round 2 saw one request of its pass, and the last round
never played).

Asserts: every kill point is reached and every kill is a SIGKILL; every boot is clean (the start
succeeds, every agent of the first life is back, no panic in the log); after each restart there is
at most one pull request, one comment and one task; at the end the forge got exactly one
`POST /pulls` and holds one pull request from `team/issue-1`, the issue holds exactly one comment
of the round, the registry holds exactly one task, every `pr_create` reply the lead read names the
one pull request, and no request runs past the script.

The repeat check is the github connector's (#492, `crates/github_connector/src/repeat.rs`): a
comment counts as a first try's when it was made through this app before this process started. The
fake forge writes a posted comment as GitHub does for an installation token: the app it was made
through (`performed_via_github_app`) and the time it was made. With the app left off, rounds 1 to 3
and the end fail on the comments (8 comments where there should be 1).

A free test: `cargo run --manifest-path e2e/Cargo.toml -- --free --no-model --group task --id kill_loop_fake_forge`.

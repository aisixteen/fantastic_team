# cli_ssh/git_credentials

The git credentials twin of the ssh twins (#253): the box never holds the git server's token. The github connector runs HERE and reads the token from this host's credential store, per operation; the box does the work and its commit comes back over ssh.

The setup gives the connector's store under the lead (`github_credentials`) the token as its one ref (`github`), bound to the git server's host (its `env` backend keeps no value at rest). The lead makes the repo's connector (`github_widgets`, `team_github.tools`) as its card says: its `app.credentials` name the store and the ref, and the create gives it the store's line (`github_credentials: {call: [get]}`). The box has **no** token: no git config, nothing in a file or its environment, from start to end.

Three messages to the lead:

1. Setup: the box's repository (`git init`, the git server as `origin`, no credential), the connector here.
2. The work: the connector's `fetch` and, with plain git, a worktree of `origin/main` (branch `work/muler`); the branch pushed to the box over ssh (`git -c core.sshCommand='ssh -F <config>' push box:repo`), checked out, fixed and committed THERE (the box's author); pulled back over ssh; the connector's `fetch` and `push`. It lands on the git server: one commit on top of main, main untouched, the box's author. Outside its git endpoint the server got the token in one request only, the push's question for the repo's default branch.
3. The connector's store line revoked (`update_agent`, `can` down to a line on the lead only (its `send`)): its push is refused, naming the store and the ref; the line given back (`update_agent` again): the same push lands (`work/revoked`); the box's own push to the git server is refused (it has no credential: `terminal prompts disabled`); the lead deletes the connector. The store was read once per operation that reached it (2 fetches, 2 pushes) and the git server saw exactly two authorized pushes.

The box and the shared checks (`BoxRun::end` in `e2e/src/ssh.rs`: both sides' commits on the git server, the fixture solved there, no exec job left here, nothing left running on the box, no fantastic and no model key on the box, the container removed) are in `e2e/README.md`. Needs Podman with a running machine (else `SKIP`). Free: the scripted plug (`script.json`), the fake forge, no network.

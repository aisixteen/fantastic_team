# app/attach_remote (free)

The app (`fantastic_team_app`) attaches to a team on another box through the user's own `ssh -L`, and nothing secret goes through the app or into a log (#49).

The team is the real binary serving `webui --port REMOTE` (a fake model key in ITS environment only). A fake `ssh` (a shell script) stands in for the user's ssh: it records its argv and its pid, then waits; the probe plays the forward the argv asks for (`-L 127.0.0.1:LOCAL:127.0.0.1:REMOTE`) for as long as that ssh lives. The app runs `--tunnel fakehost:REMOTE --ssh fake_ssh`.

Asserts: the app prints a loopback URL (`http://127.0.0.1:LOCAL/canvas_page/file/index.html`); the page answers through the tunnel; ssh's argv is exactly `-N -o ExitOnForwardFailure=yes -L 127.0.0.1:LOCAL:127.0.0.1:REMOTE fakehost` (bound to loopback only, no key, token, URL or user info); ssh is the app's child; the model key and the app key text are in no file of the run (outside `secrets/`), in no output of the app and not in the page; SIGINT makes the app exit 0, ssh is gone, the tunnel's port is closed and the team is still running. `--attach http://user:PASSWORD@...` exits 2, starts nothing and never echoes the password; `--tunnel -oProxyCommand=...` (a host ssh would read as an option) exits 2 and runs no ssh.

Needs `fantastic_team_app` next to the team binary (a Skip otherwise) and a Unix host (a Skip on Windows).

Mutation: make the fake ssh record `-i KEY` in its argv, or the app pass any other option; the argv checks fail.

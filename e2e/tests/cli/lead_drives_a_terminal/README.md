# cli/lead_drives_a_terminal (free)

The scripted lead on a freshly seeded team, its shipped lines and rules alone (team #540). It creates a terminal
through `bundles` (`create` with `bundle` `exec_bridge.tools`), waits for `[bundles create done]`, starts its shell
(`start` with `pty`, no command), types a command with `write`, reads it with `tail` (twice, the shell runs beside it),
types a last one with `; exit` and is woken by `[exec job N ended]`. The team stops and starts again; the lead starts
a shell on the same terminal, types, reads, stops it and deletes the terminal.

The team is started with `SHELL=/bin/sh` and a variable of the test's own.

Asserts: one agent was made, under the lead, with the work folder, the whole environment and the login shell in its
record; the printed line holds the inherited variable and the work folder; the shell's end reaches the lead with its last
lines; the terminal is there after the restart and starts a shell again; it is gone after the delete and nothing else
changed; no call was refused; every scripted turn was played, none past the end.

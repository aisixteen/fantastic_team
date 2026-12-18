# cli/worker_drives_a_terminal (free)

The scripted agent holds the same `worker_exec` line a worker does. It starts `sh` on a terminal (`start` with `pty`), types `echo hi` with `write`, reads the screen with `output` (twice, the echo is asynchronous), stops the job with `stop` and reads `status`.

Asserts: every call is answered, `output` shows `hi`, and the last `status` lists the job as stopping or stopped (the exit lands asynchronously), none running.

# app/window_per_platform (free)

The packaged window: the app built with `--features tauri` opens on the web UI, with the team's kernel running in the app's own process; closing the window ends the app.

Needs the app built with `--features tauri` (`E2E_APP_TAURI_BIN` names it, absolute) and a screen: on Linux a display (`DISPLAY`, Xvfb is fine; over ssh start it under `dbus-run-session`, or the window waits for a desktop that is not there) with WebKitGTK and `xdotool`; on macOS a logged-in session (the system's `osascript` finds the app's window and quits the app; nothing is installed and no right is asked for). Without them it is a Skip, never a failure. Windows is by hand.

By hand, one probe in this process: `E2E_APP_TAURI_BIN=<absolute path>/fantastic_team_app RUNTIME=rust <target>/debug/fantastic-team-e2e probe e2e/tests/app/window_per_platform` (the team binary built first, `E2E_RUN_DIR` for the run folder).

Asserts: the app prints the web UI URL and it answers; the app has its window (Linux: titled `Fantastic Team`; macOS: on screen, the app's own by its pid, since a title is not readable there without the screen recording right); closing it (Linux: the message a window's close button sends; macOS: the app's Quit, since a click on another program's window needs the accessibility right) ends the app, the folder's lock is released and the port refuses connections. Started again in the folder and sent a SIGTERM, the app exits with 0 and leaves neither the lock nor the port. The window's own close on macOS, and what the window shows, are checked by `cargo test -p fantastic-team-app --features tauri --test window`.

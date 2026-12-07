# app/window_per_platform (free)

The packaged window: the app built with `--features tauri` opens on the web UI, and closing the window stops the headless child.

Needs what only the maintainer's machines have: the app built with `--features tauri` (`E2E_APP_TAURI_BIN` names it, absolute), a Linux display (`DISPLAY`, Xvfb is fine) with WebKitGTK, and `xdotool`. Without them it is a Skip, never a failure. The real window run on macOS, Windows and Linux, by hand, is the maintainer's; this is the scripted Linux leg.

Asserts: the app prints the web UI URL and it answers; the app has one headless child; a window titled `Fantastic Team` belongs to the app; closing it (`xdotool windowquit`) ends the app, the child is gone and the port refuses connections.

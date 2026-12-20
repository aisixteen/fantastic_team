# app/shell_serves_the_page (free)

Team #180: the app's launcher is ready when the page path answers. The app shell
(`fantastic_team_app --port N --dir FOLDER`, no window) runs in an empty folder; it boots the
team's kernel in its own process and serves the page, with no wait loop. No display is needed;
without the shell built next to the team binary it is a Skip.

Asserts: the app prints `web UI at http://127.0.0.1:<port><page path>?canvas=<canvas>`; that page
answers 200 when it is first asked, right after the line; the folder's state lock is held by the
app itself (the kernel is in its own process, read as base's app harness reads it); its kernel is
the team's, reached on the folder's MCP channel and seeded with the lead; a stop ends the app
and its port refuses connections after.

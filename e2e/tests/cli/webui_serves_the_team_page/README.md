# cli/webui_serves_the_team_page (free)

Team #224: the `webui` recipe word serves the team page from the binary; `webui` with `canvas`
is refused before anything is written, as is a flag no program takes (#16). No browser is needed.

Asserts: `webui --port N canvas` and `canvas --port N webui` each exit 2 with "`webui` and
`canvas` cannot run together" and write no state folder; `webui --port N --no-such-flag` exits 2
naming the flag and writes none either. `webui --port N` in an empty folder
serves the page (`/canvas_page/file/index.html`, HTML, 200) and prints its address; the page's
kernel is the team's own, reached on the folder's MCP channel and seeded with the lead, its tools
and the web host; the team stops on SIGTERM and the port refuses connections after. A start on
a port another process holds (#325) serves the page on a port picked anew.

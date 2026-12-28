# ui/team_views_resume (free)

The team's four views show what changed while the page could not hear of it (aisixteen/fantastic#1251):
the task registry's, the cadencer's, the GitHub connector's and the bundles registry's, on the team page
in a real Chrome. Each view reads its agent again when the page's connection comes back and when the
server says that it dropped events, and is made anew when it is opened again; only a real page over the
real team shows that these meet.

Start: the shipped team on `webui --port`, the scripted plug (no turn is played). The connector's api url
is a closed local address, so no GitHub call leaves the machine. The cadencer is switched off: a beat of
its own clock would have its view read again and hide a missing read.

Each view is opened from the agent list. A change is made from outside the page, by the CLI
leg, with a call the agents take today:

| view | a change |
|---|---|
| task registry (`tasks`) | a task added (`add`): its row |
| cadencer (`cadencer`) | its cadence set (`set`): the seconds field |
| GitHub connector (`github`) | one more repo on its record's list: the allowlist |
| bundles registry (`bundles`) | one more line for the `worker` bundle in its rules: the grants of that kind |

Checks, for each view:

- it opens with what its agent holds;
- a change made while the page's connection is down shows once the connection is back;
- a change whose event the page never got stays unseen, and shows once the page is told that events were
  dropped;
- a change made while another agent's view is open in its place shows when the view is opened again.

No page error at the end. The connection is cut and the events are held back by base's
`browser::resume` (`hook`, `cut`, `down`, `back`, `deafen`, `notice`), as in base's `E306_views_resume`.

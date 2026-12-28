# ui/worker_view_opens (free)

A worker opens in its own chat (#377, the Rust twin of the Python worker-view test; the worker view
went with #377: a worker is drawn by base's chat renderer, the team draws nothing of its own).

Start: the shipped team; the scripted lead makes `w1` and `w2` under itself through `bundles`
(`setup: … lead_one_two`, the script's first three turns). The page is served by `webui --port` and
opened in a real Chrome.

Checks: the lead, asked, embeds `w1` in its own chat; `w1` and `w2` are rows in the agent list; a click on `w1` opens its chat, titled with its
name; what the person writes there (`[lane:w1] …`) reaches the scripted model as `w1` only (its lane;
the lead and `w2` ask nothing), and the answer shows in `w1`'s chat; `w2`'s chat, opened next, does not
show it; the lead's chat shows `w1` as a card, and the card's ✕ takes it out (the page's `unembed` on the
lead, base #1327: the card goes and the lead's chat holds the `unembed`). No page error.

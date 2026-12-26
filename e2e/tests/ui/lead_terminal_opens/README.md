# ui/lead_terminal_opens (free)

The terminal a lead made, in the team page in a real Chrome (team #540). The team starts with `SHELL=/bin/sh`; the page
is open while the scripted lead creates the terminal through `bundles`, starts its shell and types
`echo LEAD-$((40+2))`. The page calls the terminal as its own leg, on the lines the first run wrote.

Asserts: the terminal is a row under the lead's and opens on a click; it shows the lead's command and its
output; `echo PERSON-$((50+5))`, typed with the keyboard, runs in the same shell and shows its answer; the lead's next
`tail` holds it; the page logged no error.

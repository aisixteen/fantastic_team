# turns/lead_makes_a_terminal

Costs model passes; run by hand, on any `BACKEND` (anthropic by default). The real-model twin of
the free `cli/lead_drives_a_terminal` (team #540): there the calls are scripted, here the lead's
own text has to be enough.

The person asks in plain words for a terminal and for one command run in it, and wants to be told
what it printed. The command prints the SHA-256 hex digest of a token minted at test time, so the
answer cannot be known without running it. The task names no verb, no agent and no bundle.

Scored (hard), from the lead's rows and the team's own call log:
- the registry made the lead a terminal (`exec_bridge.tools`); whether the lead deletes it after
  use is its own choice;
- the lead never tried a direct `create_agent` on the kernel;
- the lead started a shell on that terminal and typed into it;
- the lead's answer carries the digest.

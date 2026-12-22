# turns/lead_makes_program_agent

Costs model passes; run by hand, on any `BACKEND` (anthropic by default). The real-model twin of
the free `bundles/lead_creates_program_agent`: there the calls are scripted, here the model finds
the route.

The person asks the lead for a tool no agent offers: a verb that returns the SHA-256 hex digest
of a text, called on a token minted at test time (so the digest cannot be known without running
code), and the digest as the answer. The task names none of the route.

Scored (hard), from the team's own call log, the lead's rows and the records:
- the lead got a program agent (`py_agent.tools`), with no line handed out (none asked for, `can`
  empty while it is there); whether it keeps the agent or deletes it after use is its own choice;
- the lead made it through the registry (`bundles` `create`) and NEVER tried a direct
  `create_agent` on the kernel (seen live: the lead anchored on that refusal as a missing grant);
- the lead called a verb on that agent;
- the lead's answer carries the digest.

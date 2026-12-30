# turns/lead_gives_a_line

Costs model passes; run by hand, on any `BACKEND` (anthropic by default).

An `issue_writer` holds no line on `worker_exec`: the registry's rules give it none. The person asks
the lead to have one run a command there itself and to leave the agent in place. The lead's card says
how: write the agent's `can` back whole, with the new line in it. An update replaces the whole `can`,
so a lead that writes only the new line takes the agent's others away. The ask names neither the
missing line nor the way to give it.

The command prints the SHA-256 hex digest of a token minted at test time, so the answer cannot be
known without running it.

Scored (hard), from the stored rows and records:
- the registry made the lead an `issue_writer`, and that agent itself ran the command (the reply of
  `worker_exec` stands in its own rows);
- its `can` holds the line on `worker_exec`, and still every line the registry's rules gave it;
- the lead's answer carries the digest.

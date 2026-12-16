# cli/leads_create_leads

**Shape:** 4 agents at most: the lead creates one sub-lead `s1`; `s1` creates one worker per file (`w1` adder.py, `w2` muler.py) and deletes both; the lead deletes `s1`.

A lead (with the bundles registry, `FANTASTIC_AGENTIC_RESOURCES=1`) creates two sub-leads (the bundle
`sublead`), each sub-lead creates a worker (the bundle `worker`), the workers fix one bug each and
commit (w2 after w1), and each parent deletes what it created: a sub-lead its worker, the lead its
two sub-leads. Cleanup is the model's decision (`delete_agent`), as in fantastic: no kernel or team
rule does it; here the scripted model decides.

Three lanes plus the lead's (`s1`, `w1`, `w2`): the lead's `send` after each create carries the marker. The lead's
delete turns wait for every lane (`after`), so a sub-lead is never deleted while it still has a
turn to play; `{{id:N}}` in a delete call is the minted id from the Nth create reply the agent saw.

Checks: solved; four `create` calls; every lane asked the model; no record with `created_by` is left;
every agent's parent exists; the agents and parents after are the ones before; the registry counts
none running.

Mutation: drop a sub-lead's delete turn and "no created agent is left" fails.

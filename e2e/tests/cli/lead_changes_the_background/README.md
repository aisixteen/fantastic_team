# cli/lead_changes_the_background (free, scripted)

#587: the person asks for another background; the lead reads the list (`reflect` on `background`) and sets one of it. The person asks for the stock one back; the lead sets the first of the list.

Checks: the list the lead read reached its model; after the first request the background agent's record names the one asked for, after the second the stock one, the first of the list; no call of the lead was refused. That an open page follows the record is fantastic's own test.

Mutation: drop `background` from the lead's `can` in `crates/team/blueprint.yaml` and the first change is refused.

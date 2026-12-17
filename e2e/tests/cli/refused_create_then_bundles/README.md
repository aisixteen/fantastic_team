# cli/refused_create_then_bundles

A lead with a bundles registry (`tests/cli/create_bundles/worker/bundle.yaml`) first calls the kernel's
`create_agent` for a bundle the registry offers. The team's root does not let a position create, so the
kernel refuses it. The lead reads the refusal and starts the bundle through `bundles` `create`, which
succeeds. It then deletes what it made.

Checks: the refusal reached the lead; one agent was made by the registry; the refusal came before the
registry's create end; the record set after is the record set before.

Mutation: drop the lead's `bundles` `create` turn from `script.json` and the registry made no agent.

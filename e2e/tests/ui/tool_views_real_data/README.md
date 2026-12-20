# ui/tool_views_real_data (free)

The cadencer, the GitHub connector and the bundles registry, each opened from the agent list of the
team page in a real Chrome (#377, the Rust twin of #351's Python UI test). Function only.

Start: the shipped team on `webui --port`; a cadencer under the lead (a lead makes it under itself;
here the CLI leg makes it, with `enabled`, `cadence` 60, `stall_after` 300 and `quiet` false on its
record: its own settings, for its whole scope, team #491 E9), and the connector's allowlist and api url set by the CLI leg (`update`).

- cadencer: its switch reads on and its fields the record's (cadence 60 s, stall after 300 s, quiet
  off); a click on Quiet and a typed cadence each change the cadencer (its `set`), read back from its own `status` as the view redraws on the cadencer's
  `settings_changed` (no timer); its stalled count is the cadencer's own load figure; then each
  control on the part the view declares (aisixteen/fantastic#923, one wiring check per control):
  `field.cadence` and `field.stall_after` typed and left, each read back from the redrawn field, and
  `switch.enabled` clicked off, read back from the redrawn switch;
- GitHub: the auth mode (`local`, no credential), the record's allowlist and api url; a pull request
  looked up in the view is a call the connector serves (refused: local only), and the call shows as
  the newest row of its recent calls without a reload (`call_served`); then `field.repo` and
  `field.number` typed (another repo and number) and `button.look_up` pressed: the connector's newest
  call names them (`call.target`);
- bundles: the kinds the registry lists (the shipped bundles), a picked kind's purpose and directive.

The CLI leg holds no `set` on the cadencer and no call on the connector, so the outside writes the
Python test made through the operator are made here through the page's own controls.

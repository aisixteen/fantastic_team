# ui/tool_views_real_data (free)

The cadencer, the GitHub connector and the bundles registry, each opened from the agent list of the
team page in a real Chrome (#377, the Rust twin of #351's Python UI test). Function only.

Start: the shipped team on `webui --port`; a cadencer under the lead (a lead makes it under itself;
here the CLI leg makes it, with `enabled`, `cadence` 60, `stall_after` 300, `quiet` false and `off: [m_ads]`
on its record), and the connector's allowlist and api url set by the CLI leg (`update`).

- cadencer: its switch reads on and its fields the record's (cadence 60 s, stall after 300 s, quiet
  off, `m_ads` switched off); a click on Quiet, on `m_ads ×` and a typed cadence each change the
  cadencer (its `set`), read back from its own `status` as the view redraws on the cadencer's
  `settings_changed` (no timer); its stalled count is the cadencer's own load figure;
- GitHub: the auth mode (`local`, no credential), the record's allowlist and api url; a pull request
  looked up in the view is a call the connector serves (refused: local only), and the call shows as
  the newest row of its recent calls without a reload (`call_served`);
- bundles: the kinds the registry lists (the shipped bundles), a picked kind's purpose and directive.

The CLI leg holds no `set` on the cadencer and no call on the connector, so the outside writes the
Python test made through the operator are made here through the page's own controls.

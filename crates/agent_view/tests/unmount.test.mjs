// A VIEW THAT GOES LETS ITS AGENT GO: the page calls what `mount` returned when it takes a view down,
// and from then on the view holds no watch on its agent, so an event reads nothing. Each of the team's
// four views, run whole (the team's renderer harness). `node --test crates/agent_view/tests`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { deliver, runView, watched } from "./views.mjs";

/** Each view: its file, its agent, the event it reads again on, the reply to its read, its placeholders. */
const VIEWS = [
  ["../../task_registry/src/view.html", "tasks", { type: "task_changed", change: "add", task: "a" }, { tasks: [], usage: {} }, {}],
  ["../../team/src/cadencer/view.html", "cadencer", { type: "ticked", ticks: 1 }, { settings: { enabled: true, quiet: false, cadence: 60 }, ticks: 0, digests_sent: 0, delivery_errors: 0, load: {} }, {}],
  ["../../github_connector/src/view.html", "github", { type: "call_served", verb: "issues" }, { auth: { mode: "local" }, repos: [], recent_calls: [] }, { verbs: "[]" }],
  ["../../agentic_resources/src/view.html", "bundles", { type: "fleet_changed" }, { bundles: [], rules: {} }, {}],
];

for (const [rel, id, event, reply, fill] of VIEWS) {
  test(`${rel}: taken down, the view watches nothing and reads nothing more`, async () => {
    const v = runView(fileURLToPath(new URL(rel, import.meta.url)), id, () => reply, fill);
    await v.settle();
    assert.deepEqual(watched(v), [[id, 1]], "it watches its own agent while it is shown");
    // the watch is a live one: its event is read
    const shown = v.sends.length;
    deliver(v, id, event);
    await v.settle();
    assert.ok(v.sends.length > shown, "the event is read while the view is shown");
    v.unmount();
    assert.deepEqual(watched(v), []);
    const before = v.sends.length;
    deliver(v, id, event);
    await v.settle();
    assert.equal(v.sends.length, before);
  });
}

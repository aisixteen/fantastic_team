// THE BUNDLES REGISTRY VIEW FOLLOWS ITS AGENT (team#351): run whole (the team's renderer harness, `ctx.agent`), it
// watches the registry and re-reads its kinds and their cards (the registry's `reflect`: `bundles`, and
// `rules` for their lines) on each `fleet_changed` the registry publishes, and on nothing else: no timer.
// Run: `node --test crates/agentic_resources/tests`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { runView, verbsSince, watched, sendsOnOthers, ownCopiesReadNothing } from "../../agent_view/tests/views.mjs";

const VIEW = fileURLToPath(new URL("../src/view.html", import.meta.url));
const ME = "bundles";
let kinds = [{ name: "worker", purpose: "Works", directive: "work" }];
const reply = (_t, p) => (p.type === "reflect"
  ? { id: ME, bundles: kinds, rules: { lines: { worker: { files: { call: ["read"] } } } } }
  : {});

test("the view watches its own registry once and sets no timer", async () => {
  const v = runView(VIEW, ME, reply);
  await v.settle();
  assert.deepEqual(watched(v), [[ME, 1]]);
  assert.deepEqual(v.intervals, [], "a view that sets a timer polls");
  assert.deepEqual(verbsSince(v, 0, ME), ["reflect"], "one read when it opens");
});

test("a fleet_changed re-reads the kinds and their cards", async () => {
  kinds = [{ name: "worker", purpose: "Works", directive: "work" }];
  const v = runView(VIEW, ME, reply);
  await v.settle();
  let text = v.document.getElementById("pg").textContent;
  assert.match(text, /workerWorks/);
  assert.match(text, /grantsfiles/, "the picked kind's lines are the registry's rules");
  assert.doesNotMatch(text, /scout/);
  kinds = [...kinds, { name: "scout", purpose: "Looks around", directive: "look" }];
  const before = v.sends.length;
  await v.publish(ME, { type: "fleet_changed", change: "added", agent: "w1", bundle: "worker" });
  assert.deepEqual(verbsSince(v, before, ME), ["reflect"]);
  text = v.document.getElementById("pg").textContent;
  assert.match(text, /scoutLooks around/);
});

test("a mirrored call (create among them) or a refusal reads nothing", async () => {
  const v = runView(VIEW, ME, reply);
  assert.equal(await sendsOnOthers(v, [
    [ME, { type: "reflect", tree: "ids", handler_modules: ["worker"] }],
    [ME, { type: "create", bundle: "worker" }],
    [ME, { error: "the view may not call bundles watch", reason: "denied" }],
  ]), 0);
});

test("copies of its own calls, and another client's reads, read nothing (the kernel mirrors every call to a watcher)", async () => {
  const v = runView(VIEW, ME, reply);
  await v.settle();
  assert.deepEqual(verbsSince(v, 0, ME), ["reflect"], "its own read's copy reads nothing more");
  await ownCopiesReadNothing(v);
  assert.equal(await sendsOnOthers(v, [[ME, { type: "status" }], [ME, { type: "reflect", tree: "ids", handler_modules: ["worker"] }], [ME, { type: "reflect", tree: "none", bundles: "all", bundle_names: ["worker"] }], [ME, { type: "create", bundle: "worker" }]]), 0);
  // a published event is one read, and that read's copy is no more
  const before = v.sends.length;
  await v.publish(ME, { type: "fleet_changed", change: "added", agent: "w1", bundle: "worker" });
  const n = v.sends.length - before;
  assert.ok(n > 0, "the event is read");
  await v.settle();
  assert.equal(v.sends.length - before, n, "no read on the copies of that read");
});

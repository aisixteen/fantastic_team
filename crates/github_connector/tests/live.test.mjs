// THE CONNECTOR VIEW FOLLOWS ITS AGENT (team#351): run whole (the team's renderer harness, `ctx.agent`), it watches
// the connector and re-reads `reflect` on each `call_served` the connector publishes, and on
// nothing else: no timer. Run: `node --test crates/github_connector/tests`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { runView, verbsSince, watched, sendsOnOthers, ownCopiesReadNothing } from "../../agent_view/tests/views.mjs";

const VIEW = fileURLToPath(new URL("../src/view.html", import.meta.url));
const ME = "github";
let calls = [];
const reply = (_t, p) => (p.type === "reflect"
  ? { id: ME, auth: { mode: "local" }, repos: ["acme/widgets"], api_url: "https://api.github.com", recent_calls: calls }
  : { state: "open" });
const run = () => runView(VIEW, ME, reply, { verbs: JSON.stringify(["issues", "pr_status"]) });

test("the view watches its own connector once and sets no timer", async () => {
  const v = run();
  await v.settle();
  assert.deepEqual(watched(v), [[ME, 1]]);
  assert.deepEqual(v.intervals, [], "a view that sets a timer polls");
  assert.deepEqual(verbsSince(v, 0, ME), ["reflect"]);
});

test("a call_served re-reads the connector: its new call is drawn", async () => {
  calls = [];
  const v = run();
  await v.settle();
  assert.match(v.document.getElementById("pg").textContent, /No calls yet\./);
  calls = [{ verb: "issues", target: "acme/widgets", result: "ok" }];
  const before = v.sends.length;
  await v.publish(ME, { type: "call_served", verb: "issues", target: "acme/widgets", result: "ok" });
  assert.deepEqual(verbsSince(v, before, ME), ["reflect"]);
  const text = v.document.getElementById("pg").textContent;
  assert.doesNotMatch(text, /No calls yet\./);
  assert.match(text, /issuesacme\/widgetsok/);
});

test("a mirrored call (its own reflect or pr_status) or a refusal reads nothing", async () => {
  const v = run();
  assert.equal(await sendsOnOthers(v, [
    [ME, { type: "reflect" }],
    [ME, { type: "pr_status", repo: "acme/widgets", number: 7 }],
    [ME, { error: "the view may not call github watch", reason: "denied" }],
  ]), 0);
});

test("copies of its own calls, and another client's reads, read nothing (the kernel mirrors every call to a watcher)", async () => {
  const v = run();
  await v.settle();
  assert.deepEqual(verbsSince(v, 0, ME), ["reflect"], "its own read's copy reads nothing more");
  await ownCopiesReadNothing(v);
  assert.equal(await sendsOnOthers(v, [[ME, { type: "status" }], [ME, { type: "reflect" }], [ME, { type: "pr_status", repo: "acme/widgets", number: 7 }]]), 0);
  // a published event is one read, and that read's copy is no more
  const before = v.sends.length;
  await v.publish(ME, { type: "call_served", verb: "issues", target: "acme/widgets", result: "ok" });
  const n = v.sends.length - before;
  assert.ok(n > 0, "the event is read");
  await v.settle();
  assert.equal(v.sends.length - before, n, "no read on the copies of that read");
});

test("the credentials line says what the auth read says, never a value (team#351)", async () => {
  const shown = async (auth) => {
    const v = runView(VIEW, ME, (_t, p) => (p.type === "reflect" ? { id: ME, auth, repos: [], api_url: "", recent_calls: [] } : {}), { verbs: "[]" });
    await v.settle();
    return v.document.getElementById("pg").textContent;
  };
  assert.match(await shown({ mode: "local", note: "no GitHub credential defined: local work only" }), /credentialsno GitHub credential defined: local work only/);
  assert.match(await shown({ mode: "app" }), /credentialsan app id and key \(the value is never shown\)/);
  assert.match(await shown({ mode: "personal" }), /credentialsa personal token \(the value is never shown\)/);
  assert.match(await shown({}), /credentials-/);
});

/** The element of the drawn view that carries the part `name` (`data-part`). */
function part(v, name) {
  const find = (n) => (n.dataset?.part === name ? n : (n.childNodes ?? []).map(find).find(Boolean));
  const el = find(v.document.getElementById("pg"));
  assert.ok(el, `the view draws ${name}`);
  return el;
}

test("an event while a lookup field is typed in waits until the field is left", async () => {
  const v = run();
  await v.settle();
  const field = part(v, "field.repo");
  field.focus();
  const before = v.sends.length;
  await v.publish(ME, { type: "call_served", verb: "issues", target: "acme/widgets", result: "ok" });
  assert.deepEqual(verbsSince(v, before, ME), [], "not redrawn under the cursor");
  assert.equal(part(v, "field.repo"), field, "the field typed in is still the one drawn");
  field.blur();
  v.document.getElementById("pg").dispatch("focusout");
  await v.settle();
  assert.deepEqual(verbsSince(v, before, ME), ["reflect"], "read once the field is left");
});

test("a redraw keeps what was typed in the lookup and the answer it got", async () => {
  calls = [];
  const v = run();
  await v.settle();
  const type = (name, text) => {
    const field = part(v, name);
    field.value = text;
    field.dispatch("input");
    return field;
  };
  const repo = type("field.repo", "acme/widgets");
  type("field.number", "7");
  const before = v.sends.length;
  part(v, "button.look_up").dispatch("click");
  await v.settle();
  assert.deepEqual(JSON.parse(JSON.stringify(v.since(before).map((s) => s.p))), [{ type: "pr_status", repo: "acme/widgets", number: 7 }]);
  const text = () => v.document.getElementById("pg").textContent;
  assert.match(text(), /stateopen/);
  // the call it just served redraws the view
  calls = [{ verb: "pr_status", target: "acme/widgets#7", result: "ok" }];
  await v.publish(ME, { type: "call_served", verb: "pr_status", target: "acme/widgets#7", result: "ok" });
  assert.match(text(), /pr_statusacme\/widgets#7ok/);
  assert.notEqual(part(v, "field.repo"), repo, "the fields are drawn anew");
  assert.equal(part(v, "field.repo").value, "acme/widgets");
  assert.equal(part(v, "field.number").value, "7");
  assert.match(text(), /stateopen/);
});

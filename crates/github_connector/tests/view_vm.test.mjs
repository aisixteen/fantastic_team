// THE GITHUB CONNECTOR'S VIEW-MODEL (`GithubVM`, `src/view_vm.js`; aisixteen/fantastic#923): its state
// space with no DOM, on base's fake kernel (`tests/testkit.js` of the pinned fantastic): loading, an
// answer and none; the lookup's two fields and its button, every way; the events it reads on and the
// wait while a field is typed in. Run: `node --test crates/github_connector/tests`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { kit, modelOf } from "../../agent_view/tests/views.mjs";

const { GithubVM } = await modelOf(fileURLToPath(new URL("../src/view.html", import.meta.url)), { verbs: "[]" });
const { fakeKernel, fakeAgent, fakePage, flush } = kit;
const ME = "github";

const REFLECT = {
  id: ME, auth: { mode: "personal" }, repos: ["o/widgets", "o/gadgets"], api_url: "https://api.github.com",
  recent_calls: [{ verb: "issues", target: "o/widgets", result: "ok" }, { verb: "merge", target: "o/widgets#3", result: "refused" }],
};
function make({ replies = { reflect: REFLECT }, typing, page } = {}) {
  const kernel = fakeKernel({ replies });
  const vm = new GithubVM({ agent: fakeAgent(kernel, ME), typing, page });
  return { kernel, vm };
}
const types = (kernel) => kernel.sent(ME).map((p) => p.type);

test("loading is a state: nothing is drawn until the first reflect lands", async () => {
  const { kernel, vm } = make({ replies: {} });
  assert.deepEqual(types(kernel), ["reflect"]);
  assert.equal(vm.loading.value, true);
  kernel.resolve("reflect", REFLECT);
  await flush();
  assert.equal(vm.loading.value, false);
  assert.equal(vm.answered.value, true);
});

test("an answer: the auth chip, the allowlist, the api url, the credentials, the calls newest first", async () => {
  const { vm } = make();
  await flush();
  assert.deepEqual(vm.chip.value, { text: "auth: personal", cls: "ok" });
  assert.deepEqual(vm.allowlist.value, ["o/widgets", "o/gadgets"]);
  assert.equal(vm.apiUrl.value, "https://api.github.com");
  assert.equal(vm.credentials.value, "a personal token (the value is never shown)");
  assert.deepEqual(vm.calls.value, [
    { verb: "merge", target: "o/widgets#3", result: "refused", cls: "warn" },
    { verb: "issues", target: "o/widgets", result: "ok", cls: "ok" },
  ]);
});

test("no calls yet, no allowlist and no api url are empty, never an error", async () => {
  const { vm } = make({ replies: { reflect: { id: ME, auth: {}, repos: [], recent_calls: [] } } });
  await flush();
  assert.deepEqual(vm.calls.value, []);
  assert.deepEqual(vm.allowlist.value, []);
  assert.equal(vm.apiUrl.value, "-");
  assert.deepEqual(vm.chip.value, { text: "auth: unknown", cls: "" });
});

test("no answer, or a refusal, is no answer", async () => {
  for (const reflect of [() => null, { error: "denied", reason: "denied" }]) {
    const { vm } = make({ replies: { reflect } });
    await flush();
    assert.equal(vm.loading.value, false);
    assert.equal(vm.answered.value, false);
  }
});

test("the lookup: the typed repo and number are the call's; the answer shows state, head, checks and review", async () => {
  const pr = { state: "open", draft: true, head_sha: "9f3c2abdeadbeef", checks: [{ status: "completed", conclusion: "success" }, { status: "queued" }], review_state: "changes_requested" };
  const { kernel, vm } = make({ replies: { reflect: REFLECT, pr_status: pr } });
  await flush();
  assert.equal(vm.lookup.value, null, "nothing before a lookup");
  vm.setRepo("  o/widgets ");
  vm.setNumber("12");
  await vm.lookUp();
  assert.deepEqual(kernel.sent(ME, "pr_status"), [{ type: "pr_status", repo: "o/widgets", number: 12 }]);
  assert.deepEqual(vm.lookup.value, { state: "open", draft: true, head: "9f3c2ab", checks: "1 passed, 1 pending", review: "changes requested" });
});

test("the lookup's fields both ways: an empty repo or a number that is no whole one calls nothing", async () => {
  const { kernel, vm } = make({ replies: { reflect: REFLECT, pr_status: { state: "closed" } } });
  await flush();
  for (const [repo, number] of [["", "7"], ["   ", "7"], ["o/widgets", ""], ["o/widgets", "0"], ["o/widgets", "1.5"], ["o/widgets", "x"]]) {
    vm.setRepo(repo);
    vm.setNumber(number);
    await vm.lookUp();
    assert.deepEqual(vm.lookup.value, { error: "No answer: give a repo and a pull request number" }, `${repo} ${number}`);
  }
  assert.deepEqual(kernel.sent(ME, "pr_status"), []);
  vm.setRepo("o/gadgets");
  vm.setNumber("4");
  await vm.lookUp();
  assert.deepEqual(kernel.sent(ME, "pr_status"), [{ type: "pr_status", repo: "o/gadgets", number: 4 }]);
  assert.equal(vm.lookup.value.state, "closed");
});

test("a lookup refused, or not answered, says so", async () => {
  const refused = make({ replies: { reflect: REFLECT, pr_status: { error: "local only", reason: "local" } } });
  await flush();
  refused.vm.setRepo("o/widgets");
  refused.vm.setNumber("7");
  await refused.vm.lookUp();
  assert.deepEqual(refused.vm.lookup.value, { error: "No answer: local only" });
  const silent = make({ replies: { reflect: REFLECT, pr_status: () => null } });
  await flush();
  silent.vm.setRepo("o/widgets");
  silent.vm.setNumber("7");
  await silent.vm.lookUp();
  assert.deepEqual(silent.vm.lookup.value, { error: "No answer: the connector does not answer" });
});

test("call_served reads again; a copy of a call, a refusal or another event reads nothing", async () => {
  const { kernel } = make();
  await flush();
  for (const ev of [{ type: "reflect" }, { type: "pr_status", repo: "o/widgets", number: 7 }, { error: "denied", reason: "denied" }, { type: "ticked" }]) kernel.emit(ME, ev);
  await flush();
  assert.deepEqual(types(kernel), ["reflect"]);
  kernel.emit(ME, { type: "call_served", verb: "issues", target: "o/widgets", result: "ok" });
  await flush();
  assert.deepEqual(types(kernel), ["reflect", "reflect"]);
});

test("while a field is typed in an event waits; leaving the field reads once", async () => {
  let typing = true;
  const { kernel, vm } = make({ typing: () => typing });
  await flush();
  kernel.emit(ME, { type: "call_served", verb: "issues", target: "o/widgets", result: "ok" });
  await flush();
  assert.deepEqual(types(kernel), ["reflect"]);
  typing = false;
  await vm.left();
  await flush();
  assert.deepEqual(types(kernel), ["reflect", "reflect"]);
  await vm.left();
  assert.deepEqual(types(kernel), ["reflect", "reflect"]);
});

test("the page's socket back reads again; disposed, the watches end and a late lookup lands nowhere", async () => {
  const page = fakePage();
  const { kernel, vm } = make({ page, replies: { reflect: REFLECT } });
  await flush();
  page.reconnect();
  await flush();
  assert.deepEqual(types(kernel), ["reflect", "reflect"]);
  vm.setRepo("o/widgets");
  vm.setNumber("7");
  vm.lookUp();
  vm.dispose();
  assert.equal(kernel.watching(ME), 0);
  assert.equal(page.listening(), 0);
  kernel.resolve("pr_status", { state: "open" });
  await flush();
  assert.equal(vm.lookup.value, null);
});

// THE BUNDLES REGISTRY'S VIEW-MODEL (`BundlesVM`, `src/view_vm.js`; aisixteen/fantastic#923): its state
// space with no DOM, on base's fake kernel (`tests/testkit.js` of the pinned fantastic): loading, an
// answer, no cards and no answer; a kind picked, and gone; the events it reads on. Run:
// `node --test crates/agentic_resources/tests`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { kit, modelOf } from "../../agent_view/tests/views.mjs";

const { BundlesVM } = await modelOf(fileURLToPath(new URL("../src/view.html", import.meta.url)));
const { fakeKernel, fakeAgent, fakePage, flush } = kit;
const ME = "bundles";

const REFLECT = {
  id: ME,
  bundles: [{ name: "worker", purpose: "Does one task", directive: "work" }, { name: "lead", purpose: "Leads", directive: "lead" }, { purpose: "no name" }],
  rules: { lines: { worker: { files: { call: ["read"] }, tasks: { call: ["get"] } } } },
};
function make({ replies = { reflect: REFLECT }, page } = {}) {
  const kernel = fakeKernel({ replies });
  const vm = new BundlesVM({ agent: fakeAgent(kernel, ME), page });
  return { kernel, vm };
}
const types = (kernel) => kernel.sent(ME).map((p) => p.type);

test("loading is a state: nothing is drawn until the first reflect lands", async () => {
  const { kernel, vm } = make({ replies: {} });
  assert.deepEqual(types(kernel), ["reflect"]);
  assert.equal(vm.loading.value, true);
  assert.deepEqual(vm.rows.value, []);
  kernel.resolve("reflect", REFLECT);
  await flush();
  assert.equal(vm.loading.value, false);
  assert.equal(vm.answered.value, true);
});

test("an answer: the named kinds, the first one shown with its card, its lines the registry's rules", async () => {
  const { vm } = make();
  await flush();
  assert.deepEqual(vm.rows.value, [{ name: "worker", purpose: "Does one task" }, { name: "lead", purpose: "Leads" }]);
  assert.deepEqual(vm.selected.value, { name: "worker", purpose: "Does one task" });
  assert.deepEqual(vm.card.value, { name: "worker", purpose: "Does one task", grants: { files: { call: ["read"] }, tasks: { call: ["get"] } }, directive: "work" });
  assert.deepEqual(vm.errors.value, []);
});

test("a bundle that failed to load is an error with its text, and no kind", async () => {
  const failed = [{ name: "bad", error: "bad: no base" }, { name: "lead", error: "lead: no base" }];
  const { vm } = make({ replies: { reflect: { ...REFLECT, bundles: [...REFLECT.bundles, ...failed] } } });
  await flush();
  assert.deepEqual(vm.rows.value.map((r) => r.name), ["worker", "lead"]);
  assert.deepEqual(vm.errors.value, failed);
  vm.pick("lead");
  assert.equal(vm.card.value.directive, "lead", "the live bundle of that name keeps its card");
});

test("a kind picked shows its card; a kind no longer listed falls back to the first", async () => {
  let reflect = REFLECT;
  const { kernel, vm } = make({ replies: { reflect: () => structuredClone(reflect) } });
  await flush();
  vm.pick("lead");
  assert.equal(vm.selected.value.name, "lead");
  assert.equal(vm.card.value.directive, "lead");
  assert.equal(vm.card.value.grants, undefined, "a kind with no lines has none");
  vm.pick("worker");
  assert.equal(vm.selected.value.name, "worker");
  vm.pick("lead");
  reflect = { ...REFLECT, bundles: REFLECT.bundles.filter((b) => b.name !== "lead") };
  kernel.emit(ME, { type: "fleet_changed", change: "removed", agent: "l1", bundle: "lead" });
  await flush();
  assert.equal(vm.selected.value.name, "worker");
});

test("no cards is empty; no answer or a refusal is no answer, with nothing listed", async () => {
  const empty = make({ replies: { reflect: { id: ME, bundles: [] } } });
  await flush();
  assert.equal(empty.vm.answered.value, true);
  assert.deepEqual(empty.vm.rows.value, []);
  assert.equal(empty.vm.selected.value, null);
  assert.equal(empty.vm.card.value, undefined);
  for (const reflect of [() => null, { error: "denied", reason: "denied" }]) {
    const { vm } = make({ replies: { reflect } });
    await flush();
    assert.equal(vm.loading.value, false);
    assert.equal(vm.answered.value, false);
    assert.deepEqual(vm.rows.value, []);
  }
});

test("fleet_changed reads again; a copy of a call, a refusal or another event reads nothing", async () => {
  const { kernel } = make();
  await flush();
  for (const ev of [{ type: "reflect" }, { type: "create", bundle: "worker" }, { error: "denied", reason: "denied" }, { type: "call_served" }]) kernel.emit(ME, ev);
  await flush();
  assert.deepEqual(types(kernel), ["reflect"]);
  kernel.emit(ME, { type: "fleet_changed", change: "added", agent: "w1", bundle: "worker" });
  await flush();
  assert.deepEqual(types(kernel), ["reflect", "reflect"]);
});

test("overlapping reads: only the newest lands", async () => {
  const { kernel, vm } = make({ replies: {} });
  vm.read();
  const [older, newer] = kernel.held;
  newer.resolve(REFLECT);
  await flush();
  older.resolve({ id: ME, bundles: [] });
  await flush();
  assert.equal(vm.rows.value.length, 2);
});

test("the page's socket back reads again; disposed, the watches end", async () => {
  const page = fakePage();
  const { kernel, vm } = make({ page });
  await flush();
  page.reconnect();
  await flush();
  assert.deepEqual(types(kernel), ["reflect", "reflect"]);
  vm.dispose();
  assert.equal(kernel.watching(ME), 0);
  assert.equal(page.listening(), 0);
});

// THE CADENCER'S VIEW-MODEL (`CadencerVM`, `src/cadencer/view_vm.js`; aisixteen/fantastic#923): its
// state space with no DOM, on base's fake kernel (`tests/testkit.js` of the pinned fantastic): loading,
// an answer and none; each switch and each seconds field both ways; the events it reads on, the wait
// while a field is typed in. Run: `node --test crates/team/tests`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { kit, modelOf } from "../../agent_view/tests/views.mjs";

const { CadencerVM } = await modelOf(fileURLToPath(new URL("../src/cadencer/view.html", import.meta.url)));
const { fakeKernel, fakeAgent, fakePage, flush } = kit;
const ME = "cadencer";

/** A cadencer stand-in: `status` answers what it holds, `set` changes it. */
function cadencer(init = {}) {
  const held = { enabled: true, quiet: false, cadence: 60, stall_after: 300, ...init };
  const status = () => ({
    settings: { ...held, off: [] }, ticks: 4, digests_sent: 2, digest_bytes_per_hour: 5325, delivery_errors: 1,
    load: { workers: { busy: 3, idle: 2, stalled: 1 } },
  });
  return { held, replies: { status, set: (_t, p) => { Object.assign(held, Object.fromEntries(Object.entries(p).filter(([k]) => k !== "type"))); return { ok: true }; } } };
}
function make({ replies, typing, page } = {}) {
  const kernel = fakeKernel({ replies: replies ?? cadencer().replies });
  const vm = new CadencerVM({ agent: fakeAgent(kernel, ME), typing, page });
  return { kernel, vm };
}
const types = (kernel) => kernel.sent(ME).map((p) => p.type);

test("loading is a state: nothing is drawn until the first status lands", async () => {
  const { kernel, vm } = make({ replies: {} });
  assert.deepEqual(types(kernel), ["status"]);
  assert.equal(vm.loading.value, true);
  assert.equal(vm.answered.value, false);
  kernel.resolve("status", cadencer().replies.status());
  await flush();
  assert.equal(vm.loading.value, false);
  assert.equal(vm.answered.value, true);
});

test("an answer: the settings, the chip, the key figures and the load", async () => {
  const { vm } = make();
  await flush();
  assert.deepEqual(vm.settings.value, { enabled: true, quiet: false, cadence: 60, stall_after: 300 });
  assert.deepEqual(vm.chip.value, { text: "on", cls: "ok" });
  assert.deepEqual(vm.kpis.value.map((k) => [k.label, k.value, k.note, k.cls]), [
    ["ticks", 4, "since process start", null],
    ["digests sent", 2, "bytes/h 5.2 KB", null],
    ["delivery errors", 1, "counted, never fatal", "warn"],
  ]);
  assert.deepEqual(vm.load.value.map((p) => [p.key, p.n]), [["busy", 2], ["idle", 2], ["stalled", 1]]);
});

test("no answer, or a refusal: the chip says -, nothing can be set", async () => {
  for (const status of [() => null, { error: "the view may not call cadencer status", reason: "denied" }]) {
    const { kernel, vm } = make({ replies: { status } });
    await flush();
    assert.equal(vm.loading.value, false);
    assert.equal(vm.answered.value, false);
    assert.deepEqual(vm.chip.value, { text: "-", cls: "" });
    await vm.toggle("enabled");
    assert.deepEqual(types(kernel), ["status"], "no set without an answer");
  }
});

test("the Digests switch both ways: each click sets the other value, then reads what the cadencer holds", async () => {
  const c = cadencer();
  const { kernel, vm } = make({ replies: c.replies });
  await flush();
  await vm.toggle("enabled");
  await flush();
  assert.deepEqual(kernel.sent(ME, "set"), [{ type: "set", enabled: false }]);
  assert.deepEqual(types(kernel), ["status", "set", "status"]);
  assert.deepEqual(vm.chip.value, { text: "off", cls: "warn" });
  await vm.toggle("enabled");
  await flush();
  assert.deepEqual(kernel.sent(ME, "set").at(-1), { type: "set", enabled: true });
  assert.equal(vm.settings.value.enabled, true);
});

test("the Quiet switch both ways", async () => {
  const { kernel, vm } = make();
  await flush();
  await vm.toggle("quiet");
  await flush();
  assert.equal(vm.settings.value.quiet, true);
  await vm.toggle("quiet");
  await flush();
  assert.deepEqual(kernel.sent(ME, "set"), [{ type: "set", quiet: true }, { type: "set", quiet: false }]);
  assert.equal(vm.settings.value.quiet, false);
  await vm.toggle("cadence");
  assert.equal(kernel.sent(ME, "set").length, 2, "only a switch is toggled");
});

test("each seconds field: a positive whole number is set; anything else sets nothing and reads again", async () => {
  for (const field of ["cadence", "stall_after"]) {
    const { kernel, vm } = make();
    await flush();
    await vm.setSeconds(field, " 45 ");
    await flush();
    assert.deepEqual(kernel.sent(ME, "set"), [{ type: "set", [field]: 45 }], field);
    assert.equal(vm.settings.value[field], 45);
    for (const bad of ["", "0", "-3", "1.5", "abc"]) {
      const before = kernel.sent(ME).length;
      const shown = vm.reply.value;
      await vm.setSeconds(field, bad);
      await flush();
      assert.deepEqual(kernel.sent(ME).slice(before).map((p) => p.type), ["status"], `${field} ${bad}`);
      assert.notEqual(vm.reply.value, shown, "the read redraws the field with what the cadencer holds");
    }
    assert.equal(kernel.sent(ME, "set").length, 1);
  }
});

test("settings_changed and ticked read again; a copy of a call, a refusal or another event reads nothing", async () => {
  const { kernel } = make();
  await flush();
  for (const ev of [{ type: "status" }, { type: "set", quiet: true }, { error: "denied", reason: "denied" }, { type: "task_changed" }]) kernel.emit(ME, ev);
  await flush();
  assert.deepEqual(types(kernel), ["status"]);
  kernel.emit(ME, { type: "settings_changed", settings: {} });
  kernel.emit(ME, { type: "ticked", ticks: 5 });
  await flush();
  assert.deepEqual(types(kernel), ["status", "status", "status"]);
});

test("while a field is typed in an event waits; leaving the field reads once, leaving again reads nothing", async () => {
  let typing = true;
  const { kernel, vm } = make({ typing: () => typing });
  await flush();
  kernel.emit(ME, { type: "ticked", ticks: 2 });
  kernel.emit(ME, { type: "settings_changed" });
  await flush();
  assert.deepEqual(types(kernel), ["status"], "not redrawn under the cursor");
  typing = false;
  await vm.left();
  await flush();
  assert.deepEqual(types(kernel), ["status", "status"], "read once the field is left");
  await vm.left();
  assert.deepEqual(types(kernel), ["status", "status"]);
});

test("a read already out when a field is typed in lands once the field is left; the first answer is never held", async () => {
  const kernel = fakeKernel({ replies: {} });
  let typing = true;
  const vm = new CadencerVM({ agent: fakeAgent(kernel, ME), typing: () => typing });
  const status = (cadence) => ({ settings: { enabled: true, quiet: false, cadence, stall_after: 300 } });
  kernel.held[0].resolve(status(60));
  await flush();
  assert.equal(vm.settings.value.cadence, 60, "the first answer is drawn: no field of the view is up yet");
  // the cadence is set and its field left; the next field is typed in before the read after the set lands
  typing = false;
  vm.setSeconds("cadence", "90");
  kernel.held[1].resolve({ ok: true });
  await flush();
  const drawn = vm.reply.value;
  typing = true;
  kernel.held[2].resolve(status(90));
  await flush();
  assert.equal(vm.reply.value, drawn, "nothing is redrawn under the cursor");
  typing = false;
  const left = vm.left();
  kernel.held[3].resolve(status(90));
  await left;
  assert.equal(vm.settings.value.cadence, 90, "read once the field is left");
});

test("overlapping reads: only the newest lands", async () => {
  const kernel = fakeKernel({ replies: {} });
  const vm = new CadencerVM({ agent: fakeAgent(kernel, ME) });
  vm.read();
  const [older, newer] = kernel.held;
  newer.resolve({ settings: { enabled: true } });
  await flush();
  older.resolve({ settings: { enabled: false } });
  await flush();
  assert.equal(vm.settings.value.enabled, true, "the older reply, landing last, changes nothing");
});

test("the page's socket back reads again; disposed, the watches end", async () => {
  const page = fakePage();
  const { kernel, vm } = make({ page });
  await flush();
  page.reconnect();
  await flush();
  assert.deepEqual(types(kernel), ["status", "status"]);
  vm.dispose();
  assert.equal(kernel.watching(ME), 0);
  assert.equal(page.listening(), 0);
});

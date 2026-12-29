// THE TASK REGISTRY'S VIEW-MODEL (`TasksVM`, `src/view_vm.js`; aisixteen/fantastic#923): its state
// space with no DOM, on base's fake kernel (`tests/testkit.js` of the pinned fantastic): loading, a
// list, an empty registry and a refusal; each filter both ways; the done fold; a task picked, read,
// gone; the events it reads on and those it does not; the time on a running task, minute by minute. Run: `node --test crates/task_registry/tests`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { kit, modelOf } from "../../agent_view/tests/views.mjs";

const { TasksVM } = await modelOf(fileURLToPath(new URL("../src/view.html", import.meta.url)));
const { fakeKernel, fakeAgent, fakePage, fakeClock, flush } = kit;
const ME = "tasks";

const task = (id, status, holder, extra = {}) => ({ id, source: `gh:o/r#${id}`, status, holder, ...extra });
const TASKS = [
  task("1", "running", "w1"),
  task("2", "waiting", null),
  task("3", "blocked", "lead"),
  task("4", "paused", { subtree: "sub" }),
  task("5", "done", "w1"),
  task("6", "done", "w1"),
  task("7", "done", "w1"),
  task("8", "done", "lead"),
];

/** A view-model on a fake kernel whose `list` answers `list` (a reply, or fn() of one), or is held for
 *  the test to settle (`held`); `get` answers likewise (held when not given). */
function make({ list = { tasks: TASKS }, held = false, get, page, clock = fakeClock(1_760_000_000_000) } = {}) {
  const replies = {};
  if (!held) replies.list = () => structuredClone(typeof list === "function" ? list() : list);
  if (get !== undefined) replies.get = get;
  const kernel = fakeKernel({ replies });
  const vm = new TasksVM({ agent: fakeAgent(kernel, ME), clock, page });
  return { kernel, vm, clock };
}
const ids = (vm) => vm.rows.value.filter((r) => r.kind === "item").map((r) => r.id);

test("loading is a state: before the first list lands nothing is counted and no empty note shows", async () => {
  const { kernel, vm } = make({ held: true });
  assert.deepEqual(kernel.sent(ME).map((p) => p.type), ["list"], "one read when it opens");
  assert.equal(vm.loaded.value, false);
  assert.equal(vm.note.value, null, "loading is no empty registry");
  assert.equal(vm.counts.value.total, 0);
  kernel.resolve("list", { tasks: [] });
  await flush();
  assert.equal(vm.loaded.value, true);
  assert.deepEqual(vm.note.value, { cls: "empty", text: "no tasks yet" });
});

test("a list lands: the counts, the holders, the legend, the grouped rows with the done fold", async () => {
  const { vm } = make();
  await flush();
  const c = vm.counts.value;
  assert.deepEqual([c.total, c.held, c.blocked, c.done], [8, 1, 1, 4]);
  assert.deepEqual(vm.holders.value, { total: 3, agents: 2, subtrees: 1 });
  assert.deepEqual(vm.legend.value.map((r) => r.label), ["done", "running", "blocked", "paused", "waiting"]);
  assert.deepEqual(ids(vm), ["3", "1", "4", "2", "5", "6", "7"], "blocked first, done folded past three");
  assert.deepEqual(vm.rows.value.at(-1), { kind: "more", n: 1 });
  assert.equal(vm.note.value, null);
});

test("a refusal is shown as its error, with no task", async () => {
  const { vm } = make({ list: { error: "task_registry is disabled", reason: "disabled" } });
  await flush();
  assert.deepEqual(vm.note.value, { cls: "err", text: "task_registry is disabled" });
  assert.deepEqual(vm.tasks.value, []);
  const none = make({ list: () => null });
  await flush();
  assert.deepEqual(none.vm.note.value, { cls: "err", text: "no answer" }, "no reply is no answer");
});

test("the status filter, on and off: a state keeps its tasks, any keeps all, an unknown state is any", async () => {
  const { vm } = make();
  await flush();
  vm.filterStatus("done");
  assert.equal(vm.status.value, "done");
  assert.deepEqual(ids(vm), ["5", "6", "7"]);
  vm.filterStatus("");
  assert.equal(vm.shown.value.length, 8);
  vm.filterStatus("in review");
  assert.equal(vm.status.value, "", "a state the registry does not have filters nothing");
  assert.deepEqual(vm.statusChoices.map((o) => o.key), ["waiting", "running", "blocked", "done", "failed", "paused"]);
});

test("the holder filter, on and off: a holder keeps its tasks, any keeps all, a holder no task has is any", async () => {
  const { vm } = make();
  await flush();
  assert.deepEqual(vm.holderChoices.value.map((o) => o.key), ["a:lead", "s:sub", "a:w1"]);
  vm.filterHolder("s:sub");
  assert.deepEqual(ids(vm), ["4"]);
  vm.filterHolder("a:w1");
  assert.deepEqual(vm.shown.value.map((t) => t.id), ["1", "5", "6", "7"]);
  vm.filterHolder("");
  assert.equal(vm.shown.value.length, 8);
  vm.filterHolder("a:nobody-here");
  assert.equal(vm.holder.value, "");
});

test("both filters together, and none matching says so", async () => {
  const { vm } = make();
  await flush();
  vm.filterStatus("done");
  vm.filterHolder("a:lead");
  assert.deepEqual(ids(vm), ["8"]);
  vm.filterStatus("blocked");
  vm.filterHolder("a:w1");
  assert.deepEqual(ids(vm), []);
  assert.deepEqual(vm.note.value, { cls: "empty", text: "no task matches the filters" });
});

test("a holder filter whose holder is gone after a read is dropped", async () => {
  let tasks = TASKS;
  const { kernel, vm } = make({ list: () => ({ tasks }) });
  await flush();
  vm.filterHolder("s:sub");
  tasks = TASKS.filter((t) => t.id !== "4");
  kernel.emit(ME, { type: "task_changed", change: "remove", task: "4" });
  await flush();
  assert.equal(vm.holder.value, "");
  assert.equal(vm.shown.value.length, 7);
});

test("the done fold opens once and stays open", async () => {
  const { vm } = make();
  await flush();
  assert.equal(vm.moreOpen.value, false);
  vm.showMore();
  assert.deepEqual(ids(vm).slice(-4), ["5", "6", "7", "8"]);
  assert.ok(!vm.rows.value.some((r) => r.kind === "more"));
});

test("a task picked: its row is marked, its detail read; a refusal shows none; a late reply for another changes nothing", async () => {
  const { kernel, vm } = make();
  await flush();
  vm.select("3");
  assert.equal(vm.selected.value, "3");
  assert.deepEqual(kernel.sent(ME, "get"), [{ type: "get", id: "3" }]);
  assert.equal(vm.entry.value, null, "the detail waits for its reply");
  kernel.resolve("get", {
    id: "3", source: "gh:o/r#3", status: "blocked", holder: "lead",
    versions: [{ repo: "o/r", branch: "fix", commit: "0123456789abcdef" }],
    history: [{ from: null, to: "lead", by: "main", at: 1_759_999_940 }],
    report: { from: "lead", state: "blocked", result: "needs a key" },
  });
  await flush();
  assert.equal(vm.entry.value.id, "3");
  assert.deepEqual(vm.versions.value, [{ repo: "o/r", branch: "fix", commit: "0123456789ab" }]);
  assert.deepEqual(vm.history.value.map((s) => [s.from, s.to, s.by]), [["nobody", "lead", "main"]]);
  assert.equal(vm.report.value.text, "needs a key");
  vm.select("1");
  vm.select("2");
  kernel.resolve("get", { id: "1", status: "running" });
  await flush();
  assert.equal(vm.entry.value.id, "3", "a reply for a task no longer picked changes nothing");
  kernel.resolve("get", { error: "no task 2", reason: "not_found" });
  await flush();
  assert.equal(vm.entry.value, null, "a refusal shows no detail");
});

test("a picked task is read again with the list, and dropped when it is gone", async () => {
  let tasks = TASKS;
  const { kernel, vm } = make({ list: () => ({ tasks }), get: (_t, p) => tasks.find((t) => t.id === p.id) });
  await flush();
  vm.select("1");
  await flush();
  assert.equal(vm.entry.value.id, "1");
  kernel.emit(ME, { type: "task_changed", change: "status", task: "1" });
  await flush();
  assert.deepEqual(kernel.sent(ME).map((p) => p.type), ["list", "get", "list", "get"]);
  tasks = TASKS.filter((t) => t.id !== "1");
  kernel.emit(ME, { type: "task_changed", change: "remove", task: "1" });
  await flush();
  assert.equal(vm.selected.value, "");
  assert.equal(vm.entry.value, null);
});

test("task_changed reads again; a copy of a call, a refusal or another event reads nothing", async () => {
  const { kernel, vm } = make();
  await flush();
  for (const ev of [{ type: "list" }, { type: "add", id: "x", source: "s" }, { error: "denied", reason: "denied" }, { type: "ticked" }]) kernel.emit(ME, ev);
  await flush();
  assert.deepEqual(kernel.sent(ME).map((p) => p.type), ["list"]);
  kernel.emit(ME, { type: "task_changed", change: "add", task: "9" });
  await flush();
  assert.deepEqual(kernel.sent(ME).map((p) => p.type), ["list", "list"]);
  assert.equal(vm.loaded.value, true);
});

test("one read at a time: events while a read is out are one more read when it is back", async () => {
  const { kernel } = make({ held: true });
  kernel.emit(ME, { type: "task_changed", change: "add", task: "a" });
  kernel.emit(ME, { type: "task_changed", change: "add", task: "b" });
  assert.equal(kernel.sent(ME, "list").length, 1);
  kernel.resolve("list", { tasks: [] });
  await flush();
  assert.equal(kernel.sent(ME, "list").length, 2);
});

test("the page's socket back reads again; disposed, it reads and changes nothing more", async () => {
  const page = fakePage();
  const { kernel, vm } = make({ page, held: true });
  kernel.resolve("list", { tasks: [] });
  await flush();
  page.reconnect();
  assert.equal(kernel.sent(ME, "list").length, 2);
  vm.dispose();
  assert.equal(kernel.watching(ME), 0);
  assert.equal(page.listening(), 0);
  kernel.resolve("list", { tasks: TASKS });
  await flush();
  assert.deepEqual(vm.tasks.value, [], "a reply after dispose lands nowhere");
});

/** The history of a task held once, `s` seconds before the fake clock's start. */
const heldFor = (s) => ({ history: [{ from: null, to: "w1", by: "lead", at: 1_760_000_000 - s }] });

test("the time on a running task counts on by the minute with no new call; a paused task has none", async () => {
  const tasks = [task("1", "running", "w1", heldFor(0)), task("2", "running", "w1", heldFor(59 * 60)), task("3", "paused", "w1", heldFor(1200))];
  const { kernel, vm, clock } = make({ list: { tasks } });
  assert.equal(clock.pending(), 0, "nothing to count before the list lands");
  await flush();
  assert.deepEqual(vm.times.value, { 1: "under 1 min", 2: "59 min" });
  const rows = vm.rows.value;
  clock.tick(59_000);
  assert.deepEqual(vm.times.value, { 1: "under 1 min", 2: "59 min" }, "drawn again once a minute");
  clock.tick(1_000);
  assert.deepEqual(vm.times.value, { 1: "1 min", 2: "1 h" });
  clock.tick(19 * 60_000);
  assert.deepEqual(vm.times.value, { 1: "20 min", 2: "1 h 19 min" });
  assert.equal(vm.rows.value, rows, "the table is not made again for it");
  assert.deepEqual(kernel.sent(ME).map((p) => p.type), ["list"], "a minute reads nothing");
});

test("the minute stops with the last running task, and when the view goes", async () => {
  let tasks = [task("1", "running", "w1", heldFor(60))];
  const { kernel, vm, clock } = make({ list: () => ({ tasks }) });
  const changed = async (status) => {
    tasks = [task("1", status, "w1", heldFor(60))];
    kernel.emit(ME, { type: "task_changed", change: "status", task: "1" });
    await flush();
  };
  await flush();
  assert.equal(clock.pending(), 1);
  await changed("paused");
  assert.deepEqual([clock.pending(), vm.times.value], [0, {}]);
  clock.tick(5 * 60_000);
  await changed("running");
  assert.deepEqual([clock.pending(), vm.times.value], [1, { 1: "6 min" }], "its first hold still counts");
  await changed("running");
  assert.equal(clock.pending(), 1, "one timer, however often it reads");
  vm.dispose();
  assert.equal(clock.pending(), 0);
});

test("a clock behind the record shows no time yet, and no negative one", async () => {
  const { vm } = make({ list: { tasks: [task("1", "running", "w1", heldFor(-300))] } });
  await flush();
  assert.deepEqual(vm.times.value, { 1: "under 1 min" });
});

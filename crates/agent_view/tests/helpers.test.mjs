// The shared view helpers' pure block and the pure block of each view that uses them,
// run in a bare vm context (no DOM). `node --test crates/agent_view/tests`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const at = (rel) => fileURLToPath(new URL(rel, import.meta.url));
const pureOf = (file, mark) => {
  const src = readFileSync(file, "utf8");
  const from = src.indexOf(mark);
  const to = src.indexOf("// end pure", from);
  assert.ok(from >= 0 && to > from, `${file} marks ${mark}`);
  return src.slice(from, to);
};
const plain = (x) => JSON.parse(JSON.stringify(x));

function load(file, mark, names) {
  const ctx = vm.createContext({});
  const shared = pureOf(at("../src/helpers.js"), "// pure\n");
  const own = file ? pureOf(file, mark) : "";
  vm.runInContext(`${shared}\n${own}\nthis.api = { ${names.join(", ")} };`, ctx);
  return ctx.api;
}

const shared = load(null, "", ["txt", "count", "secText", "bytesText", "resultClass", "barParts", "isEvent", "failed", "typingIn", "eventStep", "leftStep", "focusKey"]);

test("isEvent takes only the named events an agent publishes: a mirrored call or a refusal is none", () => {
  assert.equal(shared.isEvent({ type: "task_changed", task: "a" }, ["task_changed"]), true);
  assert.equal(shared.isEvent({ type: "list" }, ["task_changed"]), false);
  assert.equal(shared.isEvent({ error: "denied", reason: "denied" }, ["task_changed"]), false);
  assert.equal(shared.isEvent(null, ["task_changed"]), false);
  assert.equal(shared.isEvent("task_changed", ["task_changed"]), false);
  assert.equal(shared.isEvent({ type: "ticked" }, undefined), false);
});

test("a reply that is nothing or a refusal is failed; any other is an answer", () => {
  assert.equal(shared.failed(null), true);
  assert.equal(shared.failed(undefined), true);
  assert.equal(shared.failed({ error: "denied" }), true);
  assert.equal(shared.failed({}), false);
  assert.equal(shared.failed({ tasks: [] }), false);
});

test("an event redraws at once, except under a field being typed in: that waits for the field to be left, once", () => {
  assert.equal(shared.typingIn("INPUT"), true);
  for (const tag of ["BUTTON", "DIV", undefined]) assert.equal(shared.typingIn(tag), false, String(tag));
  // not typing: read now, an owed read stays owed
  assert.deepEqual(plain(shared.eventStep(false, false)), { now: true, stale: false });
  assert.deepEqual(plain(shared.eventStep(false, true)), { now: true, stale: true });
  // typing: no read now, one is owed (a second event owes no second)
  assert.deepEqual(plain(shared.eventStep(true, false)), { now: false, stale: true });
  assert.deepEqual(plain(shared.eventStep(true, true)), { now: false, stale: true });
  // the field is left: the owed read is made, none otherwise
  assert.deepEqual(plain(shared.leftStep(true)), { now: true, stale: false });
  assert.deepEqual(plain(shared.leftStep(false)), { now: false, stale: false });
  assert.equal(shared.focusKey("cadence"), "cadence");
  assert.equal(shared.focusKey(null), "");
});

test("count is a whole non-negative number, else 0", () => {
  assert.equal(shared.count(5), 5);
  assert.equal(shared.count(2.9), 2);
  assert.equal(shared.count(-1), 0);
  assert.equal(shared.count("7"), 0);
  assert.equal(shared.count(undefined), 0);
});

test("secText and bytesText", () => {
  assert.equal(shared.secText(60), "60 s");
  assert.equal(shared.secText(null), "-");
  assert.equal(shared.bytesText(512), "512 B");
  assert.equal(shared.bytesText(5325), "5.2 KB");
  assert.equal(shared.bytesText(undefined), "-");
});

test("a result word has its class: ok, refused amber, unreachable and errors red", () => {
  assert.equal(shared.resultClass("ok"), "ok");
  assert.equal(shared.resultClass("refused"), "warn");
  assert.equal(shared.resultClass("error 404"), "bad");
  assert.equal(shared.resultClass("unreachable"), "bad");
  assert.equal(shared.resultClass("weird"), "");
});

test("a bar keeps only the non-zero parts", () => {
  const parts = [{ key: "a", n: 3 }, { key: "b", n: 0 }, { key: "c", n: 1 }];
  assert.deepEqual(plain(shared.barParts(parts)).map((p) => p.key), ["a", "c"]);
  assert.deepEqual(plain(shared.barParts(undefined)), []);
});

const cad = load(at("../../team/src/cadencer/view.html"), "// pure (cadencer)", ["loadParts", "settingsOf", "wholeSeconds", "stateChip", "flipOf", "secondsSet", "leadSet", "errorsClass"]);

test("cadencer load: a stalled worker is counted once, not as busy too", () => {
  const p = plain(cad.loadParts({ busy: 6, idle: 2, stalled: 1 }));
  assert.deepEqual(p.map((x) => [x.key, x.n]), [["busy", 5], ["idle", 2], ["stalled", 1]]);
  assert.deepEqual(plain(cad.loadParts(undefined)).map((x) => x.n), [0, 0, 0]);
  assert.equal(cad.loadParts({ busy: 0, stalled: 2 })[0].n, 0, "never negative");
});

test("cadencer settings come out whole whatever the status holds", () => {
  const s = plain(cad.settingsOf({ settings: { enabled: true, cadence: 60, stall_after: 300, quiet: false, off: ["m-ads", 3, ""] } }));
  assert.deepEqual(s, { enabled: true, quiet: false, cadence: 60, stall_after: 300, off: ["m-ads"] });
  assert.deepEqual(plain(cad.settingsOf(null)), { enabled: false, quiet: false, cadence: null, stall_after: null, off: [] });
});

test("cadencer seconds fields take positive whole numbers only", () => {
  assert.equal(cad.wholeSeconds("90"), 90);
  assert.equal(cad.wholeSeconds(" 5 "), 5);
  for (const bad of ["", "0", "-3", "1.5", "abc"]) assert.equal(cad.wholeSeconds(bad), null, bad);
});

test("cadencer: the chip, a switch flips its field both ways, a seconds field sends a whole number or nothing", () => {
  assert.deepEqual(plain(cad.stateChip({ enabled: true })), { text: "on", cls: "chip ok" });
  assert.deepEqual(plain(cad.stateChip({ enabled: false })), { text: "off", cls: "chip warn" });
  assert.deepEqual(plain(cad.flipOf("quiet", false)), { quiet: true });
  assert.deepEqual(plain(cad.flipOf("enabled", true)), { enabled: false });
  assert.deepEqual(plain(cad.secondsSet("cadence", "120")), { cadence: 120 });
  for (const bad of ["", "0", "1.5", "abc"]) assert.equal(cad.secondsSet("cadence", bad), null, bad);
  assert.equal(cad.errorsClass(2), "warn");
  assert.equal(cad.errorsClass(0), null);
});

test("cadencer: a lead's switch needs an id; a blank one is no lead", () => {
  assert.deepEqual(plain(cad.leadSet(" m-ads ", false)), { lead: "m-ads", on: false });
  assert.deepEqual(plain(cad.leadSet("m-ads", true)), { lead: "m-ads", on: true });
  for (const blank of ["", "   ", null, undefined]) assert.equal(cad.leadSet(blank, false), null, String(blank));
});

const gh = load(at("../../github_connector/src/view.html"), "// pure (github)", ["authChip", "newestFirst", "checksText", "reviewText", "shortSha", "prNumber", "lookupPlan", "lookupRows", "callRows"]);

test("github auth chip: a usable credential is ok, local amber, invalid red", () => {
  assert.deepEqual(plain(gh.authChip({ mode: "app" })), { text: "auth: app", cls: "ok" });
  assert.deepEqual(plain(gh.authChip({ mode: "personal" })), { text: "auth: personal", cls: "ok" });
  assert.equal(gh.authChip({ mode: "local" }).cls, "warn");
  assert.equal(gh.authChip({ mode: "invalid" }).cls, "bad");
  assert.deepEqual(plain(gh.authChip(undefined)), { text: "auth: unknown", cls: "" });
});

test("github recent calls are shown newest first, without touching the reply", () => {
  const calls = [{ verb: "a" }, null, { verb: "b" }, { verb: "c" }];
  assert.deepEqual(plain(gh.newestFirst(calls)).map((c) => c.verb), ["c", "b", "a"]);
  assert.equal(calls[0].verb, "a");
  assert.deepEqual(plain(gh.newestFirst(undefined)), []);
});

test("github checks read as passed, pending and failed", () => {
  const run = (status, conclusion) => ({ status, conclusion });
  const five = Array.from({ length: 5 }, () => run("completed", "success"));
  assert.equal(gh.checksText([...five, run("in_progress", null)]), "5 passed, 1 pending");
  assert.equal(gh.checksText([run("completed", "failure"), run("completed", "skipped")]), "1 passed, 1 failed");
  assert.equal(gh.checksText([]), "none");
  assert.equal(gh.checksText(undefined), "none");
});

test("github review text, short sha and the number field", () => {
  assert.equal(gh.reviewText("changes_requested"), "changes requested");
  assert.equal(gh.reviewText(undefined), "-");
  assert.equal(gh.shortSha("9f3c2abdeadbeef"), "9f3c2ab");
  assert.equal(gh.shortSha(undefined), "-");
  assert.equal(gh.prNumber("703"), 703);
  for (const bad of ["", "0", "x", "1.5"]) assert.equal(gh.prNumber(bad), null, bad);
});

test("github lookup: a repo and a number are both needed, else the refusal; a good pair is the call", () => {
  assert.deepEqual(plain(gh.lookupPlan(" o/r ", "7")), { repo: "o/r", number: 7 });
  const want = { error: "give a repo and a pull request number" };
  for (const [repo, n] of [["", "7"], ["  ", "7"], ["o/r", ""], ["o/r", "0"], ["o/r", "x"], [null, "7"]]) {
    assert.deepEqual(plain(gh.lookupPlan(repo, n)), want, `${repo} ${n}`);
  }
});

test("github lookup answer: nothing, an error line, or the texts of the pull request", () => {
  assert.equal(gh.lookupRows(null), null);
  assert.deepEqual(plain(gh.lookupRows({ error: "not found" })), { error: "No answer: not found" });
  const ok = { state: "open", draft: true, head_sha: "9f3c2abdeadbeef", checks: [{ status: "completed", conclusion: "success" }], review_state: "changes_requested" };
  assert.deepEqual(plain(gh.lookupRows(ok)), { state: "open", draft: true, head: "9f3c2ab", checks: "1 passed", review: "changes requested" });
  assert.deepEqual(plain(gh.lookupRows({})), { state: "-", draft: false, head: "-", checks: "none", review: "-" });
});

test("github recent calls: newest first as texts with the result's class, a missing target is a dash", () => {
  const rows = plain(gh.callRows([{ verb: "reflect", result: "ok" }, { verb: "pr_status", target: "o/r#1", result: "refused" }, null]));
  assert.deepEqual(rows, [
    { verb: "pr_status", target: "o/r#1", result: "refused", cls: "warn" },
    { verb: "reflect", target: "-", result: "ok", cls: "ok" },
  ]);
  assert.deepEqual(plain(gh.callRows(undefined)), []);
});

const res = load(at("../../agentic_resources/src/view.html"), "// pure (agentic_resources)", ["kindRows", "runText", "errorsText", "errorLine", "grantNames", "chosen", "kindList", "kindNames", "totalOf"]);

test("resources: a kind row counts the agents the fleet lists for it", () => {
  const rows = plain(res.kindRows(
    [{ name: "worker", purpose: "Does one task" }, { name: "reviewer", purpose: "Reads a diff" }, { purpose: "no name" }],
    { bundles: { worker: [{ id: "w1" }, { id: "w2" }, {}] } }
  ));
  assert.deepEqual(rows.map((r) => [r.name, r.running]), [["worker", 3], ["reviewer", 0]]);
  assert.deepEqual(rows[0].ids, ["w1", "w2"]);
  assert.deepEqual(plain(res.kindRows(undefined, undefined)), []);
});

test("resources: the chip, the errors line, the grants and the chosen kind", () => {
  assert.equal(res.runText(7), "7 running");
  assert.equal(res.runText(undefined), "0 running");
  assert.equal(res.errorsText([]), "");
  assert.equal(res.errorsText(["x"]), "1 error");
  assert.equal(res.errorsText(["x", "y"]), "2 errors");
  assert.equal(res.errorLine("bundles/old_scout: no directive"), "bundles/old_scout: no directive");
  assert.equal(res.errorLine({ error: "boom" }), "boom");
  assert.deepEqual(plain(res.grantNames({ team_github: ["x"], task_registry: ["y"] })), ["team_github", "task_registry"]);
  assert.deepEqual(plain(res.grantNames(null)), []);
  const rows = [{ name: "a" }, { name: "b" }];
  assert.equal(res.chosen(rows, "b").name, "b");
  assert.equal(res.chosen(rows, "gone").name, "a");
  assert.equal(res.chosen([], "a"), null);
});

test("resources: the kinds come from the reflect names, each with its card's purpose; a card that is missing leaves it blank", () => {
  assert.deepEqual(plain(res.kindNames({ bundles: ["a", "b"] })), ["a", "b"]);
  assert.deepEqual(plain(res.kindNames({ error: "x" })), []);
  assert.deepEqual(plain(res.kindNames(null)), []);
  const list = plain(res.kindList(["a", "b"], [{ purpose: "does a" }, null]));
  assert.deepEqual(list, [{ name: "a", purpose: "does a" }, { name: "b", purpose: null }]);
  assert.deepEqual(plain(res.kindList(undefined, undefined)), []);
  assert.equal(res.totalOf({ running: 4 }), 4);
  assert.equal(res.totalOf(null), null);
});

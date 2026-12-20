// THE SEMANTIC IDS OF THE TEAM'S VIEWS (aisixteen/fantastic#921): each view whose parts the e2e driver
// reaches declares its `data-part` names in `PARTS`; a name it writes is declared, and a name it
// declares is written. The scan is base's own (`declared`, `written` of its `tests/parts.test.js`, in
// the pinned fantastic; importing it runs base's own checks of its renderers too).
// `node --test crates/agent_view/tests`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { CANVAS } from "./views.mjs";

const { declared, written } = await import(new URL("tests/parts.test.js", CANVAS).href);

const VIEWS = [
  "../../task_registry/src/view.html",
  "../../team/src/cadencer/view.html",
  "../../github_connector/src/view.html",
];

for (const rel of VIEWS) {
  const src = readFileSync(fileURLToPath(new URL(rel, import.meta.url)), "utf8");
  const decl = declared(src);
  const out = written(src);
  test(`${rel}: every part it writes is declared`, () => {
    assert.ok(decl.length > 0, "no PARTS");
    assert.deepEqual(out.filter((n) => !decl.includes(n)), []);
  });
  test(`${rel}: every part it declares is written, a dotted kind.name`, () => {
    assert.deepEqual(decl.filter((d) => !out.includes(d)), []);
    for (const d of decl) assert.match(d, /^[a-z]+\.[a-z_]+$/, d);
  });
}

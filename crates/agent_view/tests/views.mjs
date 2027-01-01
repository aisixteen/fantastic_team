// A team agent's view, run WHOLE as the renderer the page mounts: the module `team_agent_view::renderer`
// makes of the view's template and its view-model (printed by the `renderer` example), mounted with a `ctx` of the
// renderer API (`ctx.id`, `ctx.root`, `ctx.body`, `ctx.agent.call` / `on`). The harness records every
// call and watch, mirrors each call to the agent's watchers as the kernel does (a watcher receives a COPY
// OF EVERY CALL made to the agent it watches), keeps the view's timers, and gives it a text DOM (elements
// that keep their text, which the tests read).
//
// BASE'S PAGE MODULES, FOR NODE: a view-model imports base's MVVM module by the bare name the page's
// import map gives it (`@fantastic/client/vm.js`). The fantastic commit the team's Cargo.lock pins is
// checked out by cargo; its canvas page's own node loader (`tests/import_map.js`, reading the page's
// `import_map.json`) and its view-models' test kit (`tests/testkit.js`) are used from there as they are:
// nothing of base is copied here.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import vm from "node:vm";

const ROOT = fileURLToPath(new URL("../../../", import.meta.url));

/** Base's canvas page folder (`src/tui/web/canvas/`) in the fantastic checkout Cargo.lock pins. */
function baseCanvas() {
  const meta = JSON.parse(execFileSync("cargo", ["metadata", "--format-version", "1", "--locked"], {
    cwd: ROOT, encoding: "utf8", maxBuffer: 1 << 28,
  }));
  const page = meta.packages.find((p) => p.name === "fantastic-canvas-page");
  assert.ok(page, "the team's lock pins fantastic's canvas page");
  return new URL("../../web/canvas/", pathToFileURL(page.manifest_path));
}
/** Base's canvas page folder, as a file URL. */
export const CANVAS = baseCanvas();
await import(new URL("tests/import_map.js", CANVAS).href);
/** Base's view-model test kit: `fakeKernel`, `fakeAgent`, `fakePage`, `fakeClock`, `flush`. */
export const kit = await import(new URL("tests/testkit.js", CANVAS).href);
/** The base modules a renderer imports, by the bare name it imports them by. */
const BASE = { "@fantastic/client/vm.js": await import("@fantastic/client/vm.js"), "@fantastic/robot/stand.js": { ...await import("@fantastic/robot/stand.js") } };
// no canvas to draw on here: a box keeps what stands in it
assert.equal(typeof BASE["@fantastic/robot/stand.js"].stand, "function");
BASE["@fantastic/robot/stand.js"].stand = (box, robot) => void (box.stands = copy(robot));

/** A stand-in DOM element that keeps its children, text, attributes and listeners. */
class TextNode {
  constructor(tag, doc) {
    this.tagName = String(tag).toUpperCase();
    this.ownerDocument = doc;
    this.childNodes = [];
    this.parentNode = null;
    this.attrs = {};
    this.listeners = {};
    this.style = { setProperty() {} };
    this.dataset = {};
    this.className = "";
    this.value = "";
    this.hidden = false;
    this._text = "";
  }
  appendChild(c) {
    this.childNodes.push(c);
    c.parentNode = this;
    return c;
  }
  get textContent() {
    return this._text + this.childNodes.map((c) => c.textContent).join("");
  }
  set textContent(t) {
    this.childNodes = [];
    this._text = String(t);
  }
  setAttribute(k, v) {
    this.attrs[k] = String(v);
  }
  getAttribute(k) {
    return k in this.attrs ? this.attrs[k] : null;
  }
  removeAttribute(k) {
    delete this.attrs[k];
  }
  addEventListener(type, fn) {
    (this.listeners[type] ||= []).push(fn);
  }
  /** what a person's `type` (a click, a key) on the element does */
  dispatch(type) {
    (this.listeners[type] || []).forEach((fn) => fn({ type, target: this }));
  }
  querySelector() {
    return null;
  }
  querySelectorAll() {
    return [];
  }
  focus() {
    this.ownerDocument.activeElement = this;
  }
  blur() {
    if (this.ownerDocument.activeElement === this) this.ownerDocument.activeElement = null;
  }
}

class TextDocument {
  constructor() {
    this.activeElement = null;
    this.byId = new Map();
  }
  createElement(tag) {
    return new TextNode(tag, this);
  }
  createElementNS(_ns, tag) {
    return new TextNode(tag, this);
  }
  createTextNode(t) {
    return { textContent: String(t) };
  }
  getElementById(id) {
    if (!this.byId.has(id)) this.byId.set(id, new TextNode("div", this));
    return this.byId.get(id);
  }
}

const copy = (v) => JSON.parse(JSON.stringify(v));

/** A view's view-model: the `view_vm.js` beside its `view.html` (each crate includes the two together). */
const modelBeside = (file) => join(dirname(file), "view_vm.js");

const built = new Map();
/** The renderer module of the view `file` and its view-model, as the product makes it (`fill`: `{{name}}` -> text). */
function moduleOf(file, fill) {
  const pairs = Object.entries(fill).map(([k, v]) => `{{${k}}}=${v}`);
  const key = JSON.stringify([file, pairs]);
  if (!built.has(key)) {
    built.set(key, execFileSync("cargo", ["run", "-q", "-p", "team-agent-view", "--example", "renderer", "--", file, modelBeside(file), ...pairs], {
      cwd: ROOT, encoding: "utf8", maxBuffer: 1 << 26,
    }));
  }
  return built.get(key);
}

/** The module as a script for the harness's sandbox: each `import { a, b as c } from "x"` takes the base
 *  module `x` the harness loaded, each `export` keyword goes, and the exports are gathered on `this.exports`. */
function asScript(source) {
  const names = [];
  const body = source
    .replace(/^import \{([^}]*)\} from "([^"]+)";$/gm, (_, list, spec) => {
      assert.ok(Object.hasOwn(BASE, spec), `the harness loads no ${spec}`);
      for (const name of list.split(",").map((n) => n.trim().split(/\s+/)[0]).filter(Boolean)) assert.ok(name in BASE[spec], `${spec} exports no ${name}`);
      return `const {${list.replace(/\bas\b/g, ":")}} = __base[${JSON.stringify(spec)}];`;
    })
    .replace(/^export (function|class|const|let|var) ([A-Za-z_$][\w$]*)/gm, (_, kind, name) => {
      names.push(name);
      return `${kind} ${name}`;
    });
  assert.doesNotMatch(body, /^(import|export)\s/m, "a renderer imports and exports only what the harness reads");
  return `${body}\nthis.exports = { ${names.join(", ")} };`;
}

/** The renderer module of the view `file` imported as the page imports it (base's modules by the page's
 *  import map): its exports, the view-model and its pure shaping among them. */
export async function modelOf(file, fill = {}) {
  const dir = mkdtempSync(join(tmpdir(), "team-view-"));
  const at = join(dir, "renderer.mjs");
  writeFileSync(at, moduleOf(file, fill));
  try {
    return await import(pathToFileURL(at).href);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/**
 * Mount the view `file` as agent `agent`; `reply(target, payload)` answers each call, `fill` fills more
 * placeholders, `faces` is what the page's agents list shows of an agent (`ctx.page.face`). Returns the harness: `sends` [{target, p}], `watches`, `intervals`, `settle`, `publish`,
 * `since`, `document`, the text DOM, and `unmount`, what the page calls when the view goes.
 */
export function runView(file, agent, reply, fill = {}, faces = {}) {
  const source = asScript(moduleOf(file, fill));
  const sends = [];
  const watches = new Map();
  const intervals = [];
  let timeouts = [];
  const document = new TextDocument();
  const agentApi = {
    call: (p) => {
      sends.push({ target: agent, p });
      const c = copy(p);
      setImmediate(() => (watches.get(agent) ?? []).slice().forEach((cb) => cb(copy(c))));
      return Promise.resolve(copy(reply(agent, p) ?? {}));
    },
    on: (cb) => {
      const l = watches.get(agent) ?? [];
      l.push(cb);
      watches.set(agent, l);
      return () => {
        const at = l.indexOf(cb);
        if (at >= 0) l.splice(at, 1);
      };
    },
    reflect: () => Promise.resolve({}),
  };
  const ctx = {
    id: agent,
    root: Object.defineProperties(new TextNode("root", document), {
      getElementById: { value: (id) => document.getElementById(id) },
      activeElement: { get: () => document.activeElement },
    }),
    body: new TextNode("body", document),
    agent: agentApi,
    bus: { on: () => () => {}, post() {} },
    page: { face: (id) => faces[id] ?? null },
  };
  const win = vm.createContext({
    document,
    DOMParser: class {
      // the markup is not parsed: elements are made on demand by `getElementById`
      parseFromString() { return { head: { childNodes: [] }, body: { childNodes: [] } }; }
    },
    CSS: { escape: (s) => s },
    MutationObserver: class { observe() {} },
    console,
    setInterval: (fn, ms) => (intervals.push({ fn, ms }), intervals.length),
    setTimeout: (fn) => (timeouts.push(fn), timeouts.length),
    clearTimeout: () => {},
    __base: BASE,
  });
  win.globalThis = win;
  vm.runInContext(source, win);
  // `real.importNode` is never reached (no node is parsed)
  const unmount = win.exports.mount(ctx);
  const turn = () => new Promise((r) => setImmediate(r));
  const settle = async () => {
    for (let i = 0; i < 20; i++) {
      await turn();
      const due = timeouts;
      timeouts = [];
      due.forEach((f) => f());
    }
  };
  return {
    sends,
    watches,
    intervals,
    settle,
    async publish(src, ev) {
      const l = watches.get(src) ?? [];
      assert.ok(l.length > 0, `nobody watches ${src}`);
      l.forEach((cb) => cb(ev));
      await settle();
    },
    since: (mark) => sends.slice(mark),
    document,
    unmount,
  };
}

/** Copies of every call the view made so far (its own reads), fed to it again as its watch delivers
 *  them: none may make it read again. */
export async function ownCopiesReadNothing(h) {
  await h.settle();
  const mark = h.sends.length;
  for (const c of h.sends.slice(0, mark)) for (const cb of h.watches.get(c.target) ?? []) cb(copy(c.p));
  await h.settle();
  assert.deepEqual(h.since(mark).map((s) => `${s.target} ${String(s.p.type)}`), [], "a copy of a call made the view read again");
}

/** The verbs (`p.type`) of the sends made to `target` since `mark`. */
export function verbsSince(h, mark, target) {
  return h.since(mark).filter((s) => s.target === target).map((s) => s.p.type);
}

/** An event on `src`'s inbox handed to each of the view's watchers now, without waiting for what it
 *  starts (`publish` waits; this does not, and a source nobody watches is no error). */
export function deliver(h, src, ev) {
  (h.watches.get(src) ?? []).slice().forEach((cb) => cb(copy(ev)));
}

/** The sources the view watches, each with how many watchers it holds on it. */
export function watched(h) {
  return [...h.watches].filter(([, l]) => l.length > 0).map(([src, l]) => [src, l.length]);
}

/** Other clients' calls to the view's agents, mirrored to its watchers: how many sends they cost
 *  (0 when the view keeps the rule). */
export async function sendsOnOthers(h, others) {
  await h.settle();
  const mark = h.sends.length;
  for (const [src, p] of others) deliver(h, src, p);
  await h.settle();
  return h.sends.length - mark;
}

// A team agent's view, run WHOLE as the renderer the page mounts: the module `team_agent_view::renderer`
// makes of the view's template (printed by the `renderer` example), mounted with a `ctx` of the
// renderer API (`ctx.id`, `ctx.root`, `ctx.body`, `ctx.agent.call` / `on`). The harness records every
// call and watch, mirrors each call to the agent's watchers as the kernel does (a watcher receives a COPY
// OF EVERY CALL made to the agent it watches), keeps the view's timers, and gives it a text DOM (elements
// that keep their text, which the tests read). Nothing of fantastic is imported: the harness is the team's.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const ROOT = fileURLToPath(new URL("../../../", import.meta.url));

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

/** The renderer module of the view `file`, as the product makes it (`fill`: `{{name}}` -> text). */
function moduleOf(file, fill) {
  const pairs = Object.entries(fill).map(([k, v]) => `{{${k}}}=${v}`);
  return execFileSync("cargo", ["run", "-q", "-p", "team-agent-view", "--example", "renderer", "--", file, ...pairs], {
    cwd: ROOT, encoding: "utf8", maxBuffer: 1 << 26,
  });
}

/**
 * Mount the view `file` as agent `agent`; `reply(target, payload)` answers each call, `fill` fills more
 * placeholders. Returns the harness: `sends` [{target, p}], `watches`, `intervals`, `settle`, `publish`,
 * `since`, and `document`, the text DOM.
 */
export function runView(file, agent, reply, fill = {}) {
  const source = moduleOf(file, fill).replace(/^export function mount/m, "function mount");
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
  });
  win.globalThis = win;
  vm.runInContext(`${source}\nthis.mount = mount;`, win);
  // the module imports nothing; `real.importNode` is never reached (no node is parsed)
  win.mount(ctx);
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

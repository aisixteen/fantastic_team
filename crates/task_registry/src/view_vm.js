// THE TASK REGISTRY'S VIEW-MODEL (base's MVVM, aisixteen/fantastic#1100), placed in the registry's
// renderer after the team views' shared pure helpers (`team_agent_view`; `isEvent` is theirs) and
// before its view (`view.html`): the view draws it through `effect()`, and its handlers only call its
// commands. It is fed only by the registry's replies and events: what it shows is what the registry said.
//
//   inputs     tasks, error, loaded (the last `list` reply; loaded: one has landed), entry and now (the
//              last `get` of the picked task, and the clock when it landed), status and holder (the
//              filters), moreOpen (the done fold opened), selected (the task picked), minute (the clock
//              when the last list landed, and on each minute after it while a time is shown)
//   outputs    counts, holders, legend, holderChoices, shown, rows, times, note, history, report,
//              versions (and statusChoices, the states, fixed)
//   commands   read(), filterStatus(state), filterHolder(key), showMore(), select(id)
//   services   agent (ctx.agent: call, on), clock (now() in ms, setInterval, clearInterval), page
//              (ctx.page: onReconnect)
// (`effect` is the view's: its script, in the same module, draws through it.)
import { ViewModel, batch, computed, effect, signal } from "@fantastic/client/vm.js";

export const STATES = ["waiting", "running", "blocked", "done", "failed", "paused"];
export const GROUP_ORDER = ["blocked", "failed", "running", "paused", "waiting", "done"];
export const LEGEND_ORDER = ["done", "running", "blocked", "failed", "paused", "waiting"];
export const LABELS = { waiting: "Waiting", running: "Running", blocked: "Blocked", done: "Done", failed: "Failed", paused: "Paused" };
// the swatch of a state: a skin token, never a colour
export const SWATCH = {
  done: "var(--fc-color-status-ok)", running: "var(--fc-color-accent-base)", blocked: "var(--fc-color-status-warn)",
  failed: "var(--fc-color-status-error)", paused: "var(--fc-color-text-subtle)", waiting: "var(--fc-color-line-strong)"
};
export const DONE_SHOWN = 3;
export function oneLine(t) { return String(t == null ? "" : t).replace(/\s+/g, " ").trim(); }
export function stateOf(t) { var s = t && typeof t.status === "string" ? t.status : ""; return STATES.indexOf(s) >= 0 ? s : "waiting"; }
export function isSubtree(h) { return !!h && typeof h === "object" && typeof h.subtree === "string"; }
// a holder as text: an agent id, "subtree <root>", or "nobody"
export function holderText(h) {
  if (typeof h === "string" && h !== "") return h;
  if (isSubtree(h)) return "subtree " + h.subtree;
  return "nobody";
}
// the same holder as a filter key (two tasks with one holder share it)
export function holderKey(h) { return typeof h === "string" ? "a:" + h : isSubtree(h) ? "s:" + h.subtree : ""; }
export function taskList(reply) { return reply && Array.isArray(reply.tasks) ? reply.tasks.filter(function (t) { return t && typeof t.id === "string"; }) : []; }
// counts per state, plus total and held (= running, the plan's rule)
export function countsOf(tasks) {
  var c = { total: tasks.length, held: 0 };
  STATES.forEach(function (s) { c[s] = 0; });
  tasks.forEach(function (t) { c[stateOf(t)] += 1; });
  c.held = c.running;
  return c;
}
// distinct holders: agents and subtrees
export function holdersOf(tasks) {
  var seen = {}, agents = 0, subtrees = 0;
  tasks.forEach(function (t) {
    var k = holderKey(t.holder);
    if (!k || seen[k]) return;
    seen[k] = true;
    if (k.charAt(0) === "a") agents += 1; else subtrees += 1;
  });
  return { total: agents + subtrees, agents: agents, subtrees: subtrees };
}
export function plural(n, one, many) { return n + " " + (n === 1 ? one : many); }
// "22 tasks · 6 held · 1 blocked"
export function subline(c) { return plural(c.total, "task", "tasks") + " · " + c.held + " held · " + c.blocked + " blocked"; }
// "6 held · 3 waiting · 1 blocked"
export function kpiTasks(c) { return c.held + " held · " + c.waiting + " waiting · " + c.blocked + " blocked"; }
// "5 agents · 1 subtree"
export function kpiHolders(h) { return plural(h.agents, "agent", "agents") + " · " + plural(h.subtrees, "subtree", "subtrees"); }
// the status bar and legend: the states that have tasks, in the mock's order, as the shared bar's parts {key, n, label, color}
export function legendRows(c) {
  return LEGEND_ORDER.filter(function (s) { return c[s] > 0; }).map(function (s) { return { key: s, n: c[s], label: LABELS[s].toLowerCase(), color: SWATCH[s] }; });
}
// the list verb's own filters, applied here: `status` a state or "", `holder` a holder key or ""
export function filterTasks(tasks, status, holder) {
  return tasks.filter(function (t) { return (!status || stateOf(t) === status) && (!holder || holderKey(t.holder) === holder); });
}
// the holder filter's choices, sorted by text
export function holderOptions(tasks) {
  var seen = {}, out = [];
  tasks.forEach(function (t) {
    var k = holderKey(t.holder);
    if (!k || seen[k]) return;
    seen[k] = true; out.push({ key: k, text: holderText(t.holder) });
  });
  return out.sort(function (a, b) { return a.text < b.text ? -1 : a.text > b.text ? 1 : 0; });
}
// the table rows: a group head per state that has tasks (mock order), its items, and the done tasks past DONE_SHOWN folded behind "N more done"
export function groupedRows(tasks, moreOpen) {
  var out = [];
  GROUP_ORDER.forEach(function (s) {
    var items = tasks.filter(function (t) { return stateOf(t) === s; });
    if (!items.length) return;
    out.push({ kind: "head", state: s, label: LABELS[s], n: items.length, color: SWATCH[s] });
    var shown = s === "done" && !moreOpen ? items.slice(0, DONE_SHOWN) : items;
    shown.forEach(function (t) { out.push({ kind: "item", id: t.id, state: s, holder: holderText(t.holder), nobody: holderText(t.holder) === "nobody" }); });
    if (shown.length < items.length) out.push({ kind: "more", n: items.length - shown.length });
  });
  return out;
}
export function pad2(n) { return (n < 10 ? "0" : "") + n; }
// "HH:MM" on the viewer's day, else the date before it; "" for no time
export function clockText(ts, now) {
  if (typeof ts !== "number" || !isFinite(ts)) return "";
  var d = new Date(ts * 1000), n = new Date(now * 1000);
  var hm = pad2(d.getHours()) + ":" + pad2(d.getMinutes());
  var same = d.getFullYear() === n.getFullYear() && d.getMonth() === n.getMonth() && d.getDate() === n.getDate();
  return same ? hm : d.getFullYear() + "-" + pad2(d.getMonth() + 1) + "-" + pad2(d.getDate()) + " " + hm;
}
// since when a running task is worked on: the oldest `at` of its history, when it was first held (the
// plan's rule, `task_since`); null for a task that is not running or that nobody held
export function runningSince(t) {
  if (stateOf(t) !== "running" || !Array.isArray(t.history)) return null;
  var ats = t.history.map(function (x) { return x && x.at; }).filter(function (at) { return typeof at === "number" && isFinite(at); });
  return ats.length ? Math.min.apply(null, ats) : null;
}
// a time worked, in seconds, as whole minutes: "under 1 min", "20 min", "2 h", "2 h 5 min"; a clock
// behind the record is no time yet
export function workedText(s) {
  var m = Math.floor(Math.max(0, s) / 60), hours = Math.floor(m / 60);
  if (m < 1) return "under 1 min";
  if (!hours) return m + " min";
  return hours + " h" + (m % 60 ? " " + (m % 60) + " min" : "");
}
// how long each running task has been worked on, by its id
export function timesOf(tasks, now) {
  var out = {};
  tasks.forEach(function (t) {
    var since = runningSince(t);
    if (since !== null) out[t.id] = workedText(now - since);
  });
  return out;
}
// the assign history: each change as texts
export function historyRows(entry, now) {
  var h = entry && Array.isArray(entry.history) ? entry.history : [];
  return h.filter(function (x) { return x && typeof x === "object"; }).map(function (x) {
    return { from: holderText(x.from), to: holderText(x.to), by: typeof x.by === "string" && x.by ? x.by : "", at: clockText(x.at, now) };
  });
}
// the last report: its caption and its result as text (a string as it is, anything else as JSON)
export function reportOf(entry, now) {
  var r = entry && entry.report && typeof entry.report === "object" ? entry.report : null;
  if (!r) return null;
  var who = typeof r.from === "string" && r.from ? r.from : "nobody";
  var state = typeof r.state === "string" && STATES.indexOf(r.state) >= 0 ? r.state : "";
  var cap = "Last report from " + who;
  var at = clockText(r.at, now);
  if (at) cap += ", " + at;
  if (state) cap += ", state: " + state;
  var text = r.result == null ? "" : typeof r.result === "string" ? r.result : JSON.stringify(r.result, null, 2);
  return { caption: cap, text: text };
}
// the versions a task carries: only well-formed rows
export function versionRows(entry) {
  var v = entry && Array.isArray(entry.versions) ? entry.versions : [];
  return v.filter(function (x) { return x && typeof x === "object"; }).map(function (x) {
    return { repo: oneLine(x.repo), branch: oneLine(x.branch), commit: oneLine(x.commit).slice(0, 12) };
  });
}
// a refusal's text, or "" for a good reply
export function errorText(reply) {
  if (!reply || typeof reply !== "object") return "no answer";
  return typeof reply.error === "string" && reply.error ? reply.error : "";
}
// the table's note: a refusal, no task at all, or none that matches the filters; null when rows show,
// and while the first read is out (loading is no empty registry)
export function noteOf(loaded, error, total, shown) {
  if (error) return { cls: "err", text: error };
  if (!loaded) return null;
  if (!total) return { cls: "empty", text: "no tasks yet" };
  if (!shown) return { cls: "empty", text: "no task matches the filters" };
  return null;
}

/** The page's own clock. */
const CLOCK = {
  now: () => Date.now(),
  setInterval: (fn, ms) => setInterval(fn, ms),
  clearInterval: (t) => clearInterval(t),
};

export class TasksVM extends ViewModel {
  tasks = signal([]);
  error = signal("");
  loaded = signal(false);
  status = signal("");
  holder = signal("");
  moreOpen = signal(false);
  selected = signal("");
  entry = signal(null);
  now = signal(0);
  minute = signal(0);
  statusChoices = STATES.map((s) => ({ key: s, text: s }));
  counts = computed(() => countsOf(this.tasks.value));
  holders = computed(() => holdersOf(this.tasks.value));
  legend = computed(() => legendRows(this.counts.value));
  holderChoices = computed(() => holderOptions(this.tasks.value));
  shown = computed(() => filterTasks(this.tasks.value, this.status.value, this.holder.value));
  rows = computed(() => groupedRows(this.shown.value, this.moreOpen.value));
  times = computed(() => timesOf(this.tasks.value, this.minute.value));
  #timed = computed(() => this.tasks.value.some((t) => runningSince(t) !== null));
  note = computed(() => noteOf(this.loaded.value, this.error.value, this.tasks.value.length, this.shown.value.length));
  history = computed(() => historyRows(this.entry.value, this.now.value));
  report = computed(() => reportOf(this.entry.value, this.now.value));
  versions = computed(() => versionRows(this.entry.value));
  #busy = false;
  #again = false;

  constructor({ agent, clock = CLOCK, page = {} }) {
    super();
    this.agent = agent;
    this.clock = clock;
    // the registry publishes `task_changed` on its own id after every write: read again then, never
    // on a timer (a copy of a call made to it is no event)
    this.own(agent.on((ev) => {
      if (isEvent(ev, ["task_changed"])) this.read();
    }));
    // the page's socket came back: what changed meanwhile is read
    if (typeof page.onReconnect === "function") this.own(page.onReconnect(() => this.read()));
    // the times go on by themselves: once a minute while a running task has one, until the view goes;
    // it reads nothing
    this.effect(() => {
      if (!this.#timed.value) return undefined;
      const t = this.clock.setInterval(() => { this.minute.value = this.clock.now() / 1000; }, 60_000);
      return () => this.clock.clearInterval(t);
    });
    this.read();
  }

  #call(p) {
    return this.agent.call(p).then((r) => r, () => null);
  }

  /** `list` again. One read at a time: an event that lands while a read is out reads once more when it
   *  is back. A holder filter whose holder is gone, and a picked task that is gone, are dropped. */
  read() {
    if (this.#busy) {
      this.#again = true;
      return;
    }
    this.#busy = true;
    this.#again = false;
    const done = () => {
      this.#busy = false;
      if (this.#again && !this.disposed) this.read();
    };
    this.#call({ type: "list" }).then((r) => {
      if (this.disposed) return null;
      const error = errorText(r);
      const tasks = error ? [] : taskList(r);
      batch(() => {
        this.error.value = error;
        this.tasks.value = tasks;
        this.minute.value = this.clock.now() / 1000;
        this.loaded.value = true;
        if (this.holder.value && !holderOptions(tasks).some((o) => o.key === this.holder.value)) this.holder.value = "";
        if (this.selected.value && !tasks.some((t) => t.id === this.selected.value)) {
          this.selected.value = "";
          this.entry.value = null;
        }
      });
      return this.selected.value ? this.select(this.selected.value) : null;
    }).then(done, done);
  }

  /** Only the tasks in `state`; "" (or no state the registry has) is any. */
  filterStatus(state) {
    this.status.value = STATES.indexOf(state) >= 0 ? state : "";
  }

  /** Only holder `key`'s tasks (a key of `holderChoices`); "" (or a holder no task has) is any. */
  filterHolder(key) {
    this.holder.value = this.holderChoices.value.some((o) => o.key === key) ? key : "";
  }

  /** The done tasks past the first DONE_SHOWN are shown too. */
  showMore() {
    this.moreOpen.value = true;
  }

  /** Task `id` picked: its row is marked and its detail read (`get`); a reply for a task no longer
   *  picked changes nothing, and a refusal shows no detail. */
  select(id) {
    this.selected.value = id;
    return this.#call({ type: "get", id }).then((r) => {
      if (this.disposed || this.selected.value !== id) return;
      batch(() => {
        this.now.value = this.clock.now() / 1000;
        this.entry.value = errorText(r) ? null : r;
      });
    });
  }
}

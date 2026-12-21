// THE CADENCER'S VIEW-MODEL (base's MVVM, aisixteen/fantastic#1100), placed in the cadencer's renderer
// after the team views' shared pure helpers (`team_agent_view`; `count`, `bytesText` and `isEvent` are
// theirs) and before its view (`view.html`): the view draws it through `view()`, and its handlers only
// call its commands. It is fed only by the cadencer's replies and events.
//
//   inputs     reply (the last `status` reply: undefined while the first read is out, null when none
//              came)
//   outputs    loading, answered, settings, chip, kpis, load
//   commands   read(), toggle(field), setSeconds(field, text), left()
//   services   agent (ctx.agent: call, on), typing (whether a field of the view is being typed in: an
//              event or a reply then waits until the field is left), page (ctx.page: onReconnect)
// (`view` is the view's: its script, in the same module, draws through it.)
import { ViewModel, computed, signal, view } from "@fantastic/client/vm.js";

const BUSY = "var(--fc-color-accent-base)", IDLE = "var(--fc-color-line-strong)", STALLED = "var(--fc-color-status-warn)";
// a stalled worker is also a busy one in the registry's count: the three parts are disjoint
export function loadParts(workers) {
  var w = workers && typeof workers === "object" ? workers : {};
  var stalled = count(w.stalled);
  return [
    { key: "busy", label: "busy", n: Math.max(count(w.busy) - stalled, 0), color: BUSY },
    { key: "idle", label: "idle", n: count(w.idle), color: IDLE },
    { key: "stalled", label: "stalled", n: stalled, color: STALLED }
  ];
}
// the settings a status reply carries, whatever else it holds
export function settingsOf(status) {
  var s = status && typeof status.settings === "object" && status.settings ? status.settings : {};
  return {
    enabled: s.enabled === true,
    quiet: s.quiet === true,
    cadence: typeof s.cadence === "number" ? s.cadence : null,
    stall_after: typeof s.stall_after === "number" ? s.stall_after : null
  };
}
// the positive whole number an input holds, or null
export function wholeSeconds(text) {
  var n = Number(String(text).trim());
  return String(text).trim() !== "" && isFinite(n) && n >= 1 && Math.floor(n) === n ? n : null;
}
// a status reply is an answer; nothing, or a refusal, is none
export function answers(reply) {
  return !!reply && typeof reply === "object" && !reply.error;
}
// the state chip: on (ok) or off (amber) as the cadencer says, "-" when it does not answer
export function chipOf(reply) {
  if (!answers(reply)) return { text: "-", cls: "" };
  return settingsOf(reply).enabled ? { text: "on", cls: "ok" } : { text: "off", cls: "warn" };
}
// the key figures: ticks, digests sent (with their bytes an hour), delivery errors (amber past none)
export function kpisOf(status) {
  var errs = count(status && status.delivery_errors);
  return [
    { label: "ticks", value: count(status && status.ticks), note: "since process start", cls: null },
    { label: "digests sent", value: count(status && status.digests_sent), note: "bytes/h " + bytesText(status && status.digest_bytes_per_hour), cls: null },
    { label: "delivery errors", value: errs, note: "counted, never fatal", cls: errs > 0 ? "warn" : null }
  ];
}
/** The switches and the seconds fields the cadencer's `set` takes. */
export const SWITCHES = ["enabled", "quiet"];
export const SECONDS = ["cadence", "stall_after"];

export class CadencerVM extends ViewModel {
  reply = signal(undefined);
  loading = computed(() => this.reply.value === undefined);
  answered = computed(() => answers(this.reply.value));
  settings = computed(() => settingsOf(this.reply.value));
  chip = computed(() => chipOf(this.reply.value));
  kpis = computed(() => kpisOf(this.reply.value));
  load = computed(() => {
    const r = this.reply.value;
    return loadParts(r && r.load && r.load.workers);
  });
  #latest = 0;
  #stale = false;

  constructor({ agent, typing = () => false, page = {} }) {
    super();
    this.agent = agent;
    this.typing = typing;
    // the cadencer publishes `settings_changed` and `ticked` on its own id: read again then, never on
    // a timer. A field being typed in is not redrawn under the cursor: the read waits until it is left.
    // A `set` of this view brings one `settings_changed` and one status read after it; status
    // publishes nothing, so it ends there (one repeat, no loop).
    this.own(agent.on((ev) => {
      if (!isEvent(ev, ["settings_changed", "ticked"])) return;
      if (this.typing()) {
        this.#stale = true;
        return;
      }
      this.read();
    }));
    // the page's socket came back: what changed meanwhile is read
    if (typeof page.onReconnect === "function") this.own(page.onReconnect(() => this.read()));
    this.read();
  }

  /** `status` again. Reads may overlap (an event, a set): only the newest lands. One that was out when a
   *  field was typed in would redraw it under the cursor: it is made again once the field is left. */
  read() {
    const mine = ++this.#latest;
    return this.agent.call({ type: "status" }).then((r) => r, () => null).then((r) => {
      if (mine !== this.#latest || this.disposed) return;
      if (!this.loading.value && this.typing()) {
        this.#stale = true;
        return;
      }
      this.reply.value = r == null ? null : r;
    });
  }

  /** Switch `field` (`enabled`, `quiet`) flipped on the cadencer (its `set`), then what it holds read. */
  toggle(field) {
    if (SWITCHES.indexOf(field) < 0 || !this.answered.value) return Promise.resolve();
    return this.#set({ [field]: !this.settings.value[field] });
  }

  /** Seconds field `field` (`cadence`, `stall_after`) left holding `text`: a positive whole number is set
   *  on the cadencer; anything else is read again, so the field shows what the cadencer holds. */
  setSeconds(field, text) {
    if (SECONDS.indexOf(field) < 0) return Promise.resolve();
    const n = wholeSeconds(text);
    if (n === null) return this.read();
    return this.#set({ [field]: n });
  }

  /** The view's fields were left: an event that waited meanwhile is read now. */
  left() {
    if (!this.#stale) return Promise.resolve();
    this.#stale = false;
    return this.read();
  }

  #set(p) {
    p.type = "set";
    return this.agent.call(p).then(() => this.read(), () => this.read());
  }
}

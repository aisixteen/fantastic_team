// THE BUNDLES REGISTRY'S VIEW-MODEL (base's MVVM, aisixteen/fantastic#1100), placed in the registry's
// renderer after the team views' shared pure helpers (`team_agent_view`; `txt` and `isEvent` are
// theirs) and before its view (`view.html`): the view draws it through `view()`, and its handlers only
// call its commands. It is fed only by the registry's replies and events.
//
//   inputs     reply (the last `reflect`: undefined while the first read is out, null when none came),
//              picked (the kind picked)
//   outputs    loading, answered, kinds, rows, errors, selected, card
//   commands   read(), pick(name)
//   services   agent (ctx.agent: call, on), page (ctx.page: onReconnect)
// (`view` is the view's: its script, in the same module, draws through it.)
import { ViewModel, computed, signal, view } from "@fantastic/client/vm.js";

// a kind as the registry's reflect lists it (`bundles`: name, purpose, directive); its lines are
// the registry's rules for it (`rules.lines[name]`)
export function cardOf(entry, rules) {
  var name = txt(entry && entry.name);
  var lines = rules && rules.lines && typeof rules.lines === "object" ? rules.lines[name] : undefined;
  return { name: name, purpose: txt(entry && entry.purpose), grants: lines, directive: txt(entry && entry.directive) };
}
// the rows of the kinds table: a kind {name, purpose}
export function kindRows(bundles) {
  return (Array.isArray(bundles) ? bundles : []).filter(function (b) { return b && typeof b.name === "string"; }).map(function (b) {
    return { name: b.name, purpose: txt(b.purpose) };
  });
}
// "1 error" / "3 errors", or "" for none
export function errorsText(errors) {
  var n = Array.isArray(errors) ? errors.length : 0;
  return n === 0 ? "" : n + (n === 1 ? " error" : " errors");
}
// the text of one error: a string as it is, an object by its message
export function errorLine(e) {
  if (typeof e === "string") return e;
  if (e && typeof e === "object") return txt(e.error || e.message || JSON.stringify(e));
  return txt(e);
}
// the grants of a kind: the names of the agents it grants
export function grantNames(grants) { return grants && typeof grants === "object" ? Object.keys(grants) : []; }
// the kind shown: the chosen one while it still exists, else the first
export function chosen(rows, name) {
  for (var i = 0; i < rows.length; i++) if (rows[i].name === name) return rows[i];
  return rows.length ? rows[0] : null;
}
// a reflect reply is an answer; nothing, or a refusal, is none
export function answers(reply) {
  return !!reply && typeof reply === "object" && !reply.error;
}
// the kinds and their cards are the registry's reflect (`bundles`), their lines its `rules`: the
// kinds by name, each with its card; a row with an `error` is a bundle that failed to load, no kind
export function kindsOf(reply) {
  var byName = {}, errors = [];
  (reply && Array.isArray(reply.bundles) ? reply.bundles : []).forEach(function (b) { if (b && b.error) { errors.push(b); return; } var c = cardOf(b, reply.rules); if (c.name) byName[c.name] = c; });
  return { bundles: Object.keys(byName).map(function (n) { return { name: n, purpose: byName[n].purpose }; }), errors: errors, cards: byName };
}

export class BundlesVM extends ViewModel {
  reply = signal(undefined);
  picked = signal("");
  loading = computed(() => this.reply.value === undefined);
  answered = computed(() => answers(this.reply.value));
  kinds = computed(() => kindsOf(this.answered.value ? this.reply.value : null));
  rows = computed(() => kindRows(this.kinds.value.bundles));
  errors = computed(() => this.kinds.value.errors);
  selected = computed(() => chosen(this.rows.value, this.picked.value));
  card = computed(() => (this.selected.value ? this.kinds.value.cards[this.selected.value.name] : undefined));
  #latest = 0;

  constructor({ agent, page = {} }) {
    super();
    this.agent = agent;
    // the registry publishes `fleet_changed` on its own id when an agent on a card is added or
    // removed: read again then, never on a timer
    this.own(agent.on((ev) => {
      if (isEvent(ev, ["fleet_changed"])) this.read();
    }));
    // the page's socket came back: what changed meanwhile is read
    if (typeof page.onReconnect === "function") this.own(page.onReconnect(() => this.read()));
    this.read();
  }

  /** `reflect` again. Reads may overlap: only the newest lands. */
  read() {
    const mine = ++this.#latest;
    return this.agent.call({ type: "reflect" }).then((r) => r, () => null).then((r) => {
      if (mine !== this.#latest || this.disposed) return;
      this.reply.value = r == null ? null : r;
    });
  }

  /** Kind `name` picked: its card is shown (the first kind while it is not listed). */
  pick(name) {
    this.picked.value = String(name);
  }
}

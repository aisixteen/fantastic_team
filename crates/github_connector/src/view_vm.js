// THE GITHUB CONNECTOR'S VIEW-MODEL (base's MVVM, aisixteen/fantastic#1100), placed in the connector's
// renderer after the team views' shared pure helpers (`team_agent_view`; `txt`, `resultClass` and
// `isEvent` are theirs) and before its view (`view.html`): the view draws it through `view()`, and its
// handlers only call its commands. It is fed only by the connector's replies and events.
//
//   inputs     reply (the last `reflect`: undefined while the first read is out, null when none came),
//              repo and number (the lookup's fields as typed), out (the last lookup's answer, null
//              before one)
//   outputs    loading, answered, chip, allowlist, apiUrl, credentials, calls, lookup
//   commands   read(), setRepo(text), setNumber(text), lookUp(), left()
//   services   agent (ctx.agent: call, on), typing (whether a field of the view is being typed in: an
//              event then waits until the field is left), page (ctx.page: onReconnect)
// (`view` and `untracked` are the view's: its script, in the same module, draws through them.)
import { ViewModel, computed, signal, untracked, view } from "@fantastic/client/vm.js";

// the chip of an auth mode: its text and class (an unusable credential stops the team)
export function authChip(auth) {
  var m = auth && typeof auth.mode === "string" ? auth.mode : "";
  if (m === "app" || m === "personal") return { text: "auth: " + m, cls: "ok" };
  if (m === "local") return { text: "auth: local", cls: "warn" };
  if (m === "invalid") return { text: "auth: invalid", cls: "bad" };
  return { text: "auth: unknown", cls: "" };
}
// the kept calls come oldest first; the table shows the newest first
export function newestFirst(calls) {
  return (Array.isArray(calls) ? calls : []).filter(function (c) { return c && typeof c === "object"; }).slice().reverse();
}
// "5 passed, 1 pending, 1 failed" from the check runs a pr_status reply lists; null: the credential
// may not read them
export function checksText(checks) {
  if (checks === null) return "not readable";
  var list = Array.isArray(checks) ? checks : [];
  if (list.length === 0) return "none";
  var failed = 0, pending = 0, passed = 0;
  list.forEach(function (c) {
    var con = c && c.conclusion;
    if (c && c.status !== "completed") pending++;
    else if (con === "success" || con === "neutral" || con === "skipped") passed++;
    else failed++;
  });
  var out = [];
  if (passed) out.push(passed + " passed");
  if (pending) out.push(pending + " pending");
  if (failed) out.push(failed + " failed");
  return out.join(", ");
}
// the credentials line: what the connector's auth read says (its note, else its mode); the
// credential's value is never in a reply, so never shown
export function credentialsText(auth) {
  var note = auth && typeof auth.note === "string" ? auth.note : "";
  if (note) return note;
  var m = auth && typeof auth.mode === "string" ? auth.mode : "";
  if (m === "app") return "an app id and key (the value is never shown)";
  if (m === "personal") return "a personal token (the value is never shown)";
  return "-";
}
export function reviewText(state) { var s = txt(state).replace(/_/g, " "); return s === "" ? "-" : s; }
export function shortSha(sha) { return txt(sha).slice(0, 7) || "-"; }
// the number an input holds, or null
export function prNumber(text) {
  var t = String(text).trim();
  var n = Number(t);
  return t !== "" && isFinite(n) && n >= 1 && Math.floor(n) === n ? n : null;
}
// a reflect reply is an answer; nothing, or a refusal, is none
export function answers(reply) {
  return !!reply && typeof reply === "object" && !reply.error;
}
// the recent calls as the table's rows, newest first: verb, target, result and its class
export function callRows(calls) {
  return newestFirst(calls).map(function (c) {
    return { verb: txt(c.verb), target: txt(c.target) || "-", result: txt(c.result), cls: resultClass(c.result) };
  });
}
// a lookup's answer as shown: null before one; its error for a refusal or no answer; else its state,
// draft, head, checks and review
export function lookupOf(out) {
  if (!out) return null;
  if (out.error) return { error: "No answer: " + txt(out.error) };
  return { state: txt(out.state) || "-", draft: out.draft === true, head: shortSha(out.head_sha), checks: checksText(out.checks), review: reviewText(out.review_state) };
}

export class GithubVM extends ViewModel {
  reply = signal(undefined);
  repo = signal("");
  number = signal("");
  out = signal(null);
  loading = computed(() => this.reply.value === undefined);
  answered = computed(() => answers(this.reply.value));
  chip = computed(() => authChip(this.reply.value && this.reply.value.auth));
  allowlist = computed(() => {
    const r = this.reply.value;
    return (r && Array.isArray(r.repos) ? r.repos : []).map(txt);
  });
  apiUrl = computed(() => txt(this.reply.value && this.reply.value.api_url) || "-");
  credentials = computed(() => credentialsText(this.reply.value && this.reply.value.auth));
  calls = computed(() => callRows(this.reply.value && this.reply.value.recent_calls));
  lookup = computed(() => lookupOf(this.out.value));
  #latest = 0;
  #stale = false;

  constructor({ agent, typing = () => false, page = {} }) {
    super();
    this.agent = agent;
    this.typing = typing;
    // the connector publishes `call_served` on its own id after each call it serves (the recent calls,
    // the rate and the auth it read): read again then, never on a timer. A field being typed in is not
    // redrawn under the cursor: the read waits until it is left. This view's own lookup is a served
    // call too: it brings one `call_served` and one reflect after it; reflect publishes nothing, so it
    // ends there (one repeat, no loop).
    this.own(agent.on((ev) => {
      if (!isEvent(ev, ["call_served"])) return;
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

  /** `reflect` again. Reads may overlap: only the newest lands. */
  read() {
    const mine = ++this.#latest;
    return this.agent.call({ type: "reflect" }).then((r) => r, () => null).then((r) => {
      if (mine !== this.#latest || this.disposed) return;
      this.reply.value = r == null ? null : r;
    });
  }

  /** The repo field as typed. */
  setRepo(text) {
    this.repo.value = String(text);
  }

  /** The pull request number field as typed. */
  setNumber(text) {
    this.number.value = String(text);
  }

  /** The pull request the fields name, looked up (`pr_status`); without a repo and a whole number the
   *  answer is that, and nothing is called. */
  lookUp() {
    const repo = this.repo.value.trim();
    const n = prNumber(this.number.value);
    if (repo === "" || n === null) {
      this.out.value = { error: "give a repo and a pull request number" };
      return Promise.resolve();
    }
    return this.agent.call({ type: "pr_status", repo, number: n }).then((r) => r, () => null).then((r) => {
      if (this.disposed) return;
      this.out.value = r || { error: "the connector does not answer" };
    });
  }

  /** The view's fields were left: an event that waited meanwhile is read now. */
  left() {
    if (!this.#stale) return Promise.resolve();
    this.#stale = false;
    return this.read();
  }
}

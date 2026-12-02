// Review phase 17, attempt 2: the settings page after the plugin answered once and then stops
// (HANDOFF.md, Prüfliste: "Plugin im Task-Manager beenden, während die Einstellungsseite offen
// ist: Sie sagt nach einigen Sekunden „Das Plugin antwortet nicht“"). Run:
// node review-tests/phase-17-attempt-2/pi_review.test.js   (exits with 1 on a failure)
"use strict";

const fs = require("fs");
const path = require("path");
const vm = require("vm");
const assert = require("assert");

function element(id) {
  const classes = new Set();
  return {
    id, hidden: ["waiting", "error", "empty"].includes(id), textContent: "", value: "", placeholder: "",
    dataset: {}, options: [], listeners: {},
    classList: { toggle(n, on) { if (on) classes.add(n); else classes.delete(n); }, contains: (n) => classes.has(n) },
    replaceChildren(...c) { this.options = c; }, append(c) { this.options.push(c); },
    addEventListener(t, fn) { this.listeners[t] = fn; },
  };
}

function page() {
  const elements = {};
  for (const id of ["tile", "column", "link", "waiting", "error", "empty"]) elements[id] = element(id);
  const texts = ["tile", "column", "link", "empty", "help"].map((k) => { const e = element("t-" + k); e.dataset.text = k; return e; });
  const sockets = [];
  let now = 0;
  let timers = [];
  class FakeSocket { constructor() { this.readyState = 1; this.sent = []; sockets.push(this); } send(t) { this.sent.push(JSON.parse(t)); } }
  FakeSocket.OPEN = 1;
  const context = {
    document: { documentElement: {}, getElementById: (id) => elements[id], querySelectorAll: () => texts,
      createElement: () => ({ value: "", textContent: "" }) },
    WebSocket: FakeSocket, Date: { now: () => now },
    setInterval: (fn, ms) => { const t = { fn, ms, next: now + ms }; timers.push(t); return t; },
    clearInterval: (t) => { timers = timers.filter((x) => x !== t); },
    JSON, Number, String, Boolean, Array,
  };
  vm.createContext(context);
  vm.runInContext(fs.readFileSync(path.join(__dirname, "..", "..", "crates", "streamdeck", "plugin", "pi", "pi.js"), "utf8"), context);
  return {
    elements, context, socket: () => sockets[0],
    advance(ms) {
      const end = now + ms;
      for (;;) {
        const due = timers.filter((t) => t.next <= end).sort((a, b) => a.next - b.next)[0];
        if (!due) break;
        now = due.next; due.next += due.ms; due.fn();
      }
      now = end;
    },
  };
}

const tests = {
  "p17v2_bug_the_page_says_nothing_when_the_plugin_stops_after_answering"() {
    const p = page();
    p.context.connectElgatoStreamDeckSocket(1, "PI", "registerPropertyInspector",
      JSON.stringify({ application: { language: "de" } }),
      JSON.stringify({ action: "a", payload: { settings: { tile: "Gatus" } } }));
    p.socket().onopen();
    p.socket().onmessage({ data: JSON.stringify({ event: "sendToPropertyInspector", payload: { tiles: ["Gatus"], lang: "de", error: null } }) });
    // The plugin is ended in the Task Manager now; nothing arrives any more.
    p.advance(20000);
    assert.strictEqual(p.elements.waiting.hidden, false,
      "HANDOFF expects „Das Plugin antwortet nicht“ after a few seconds; the page shows nothing (it stopped asking after the first answer)");
  },
};

let failed = 0;
for (const [name, test] of Object.entries(tests)) {
  try { test(); console.log("ok   " + name); } catch (e) { failed += 1; console.log("FAIL " + name + "\n     " + e.message); }
}
process.exit(failed === 0 ? 0 : 1);

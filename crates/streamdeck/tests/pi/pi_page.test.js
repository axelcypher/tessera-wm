// Checks the settings page (plugin/pi/pi.js) without a browser: a small stand-in for the DOM,
// the WebSocket and the timers. Run by tests/pi_page.rs with node; exits with 1 on a failure.
"use strict";

const fs = require("fs");
const path = require("path");
const vm = require("vm");
const assert = require("assert");

function element(id) {
  const classes = new Set();
  return {
    id,
    hidden: id === "waiting" || id === "error" || id === "empty",
    textContent: "",
    value: "",
    placeholder: "",
    dataset: {},
    options: [],
    listeners: {},
    classList: {
      toggle(name, on) { if (on) classes.add(name); else classes.delete(name); },
      contains(name) { return classes.has(name); },
    },
    replaceChildren(...children) { this.options = children; },
    append(child) { this.options.push(child); },
    addEventListener(type, fn) { this.listeners[type] = fn; },
  };
}

function page() {
  const elements = {};
  for (const id of ["tile", "column", "link", "waiting", "error", "empty"]) {
    elements[id] = element(id);
  }
  const texts = ["tile", "column", "link", "empty", "help"].map((key) => {
    const el = element("text-" + key);
    el.dataset.text = key;
    return el;
  });
  const sockets = [];
  let now = 0;
  let timers = [];
  class FakeSocket {
    constructor(url) { this.url = url; this.readyState = FakeSocket.OPEN; this.sent = []; sockets.push(this); }
    send(text) { this.sent.push(JSON.parse(text)); }
  }
  FakeSocket.OPEN = 1;
  const context = {
    document: {
      documentElement: {},
      getElementById: (id) => elements[id],
      querySelectorAll: () => texts,
      createElement: () => ({ value: "", textContent: "" }),
    },
    WebSocket: FakeSocket,
    Date: { now: () => now },
    setInterval: (fn, ms) => { const t = { fn, ms, next: now + ms }; timers.push(t); return t; },
    clearInterval: (t) => { timers = timers.filter((x) => x !== t); },
    JSON,
    Number,
    String,
    Boolean,
    Array,
  };
  vm.createContext(context);
  const script = fs.readFileSync(path.join(__dirname, "..", "..", "plugin", "pi", "pi.js"), "utf8");
  vm.runInContext(script, context);
  return {
    elements,
    context,
    socket: () => sockets[0],
    advance(ms) {
      const end = now + ms;
      for (;;) {
        const due = timers.filter((t) => t.next <= end).sort((a, b) => a.next - b.next)[0];
        if (!due) break;
        now = due.next;
        due.next += due.ms;
        due.fn();
      }
      now = end;
    },
    timers: () => timers.length,
  };
}

function open(p, settings) {
  const info = JSON.stringify({ application: { language: "de" } });
  const actionInfo = JSON.stringify({ action: "io.github.axelcypher.tessera.tile", payload: { settings } });
  p.context.connectElgatoStreamDeckSocket(28196, "PI", "registerPropertyInspector", info, actionInfo);
  p.socket().onopen();
}

function answer(p, payload) {
  p.socket().onmessage({ data: JSON.stringify({ event: "sendToPropertyInspector", payload }) });
}

const requests = (p) => p.socket().sent.filter((m) => m.event === "sendToPlugin").length;
const optionTexts = (p) => p.elements.tile.options.map((o) => o.textContent);

const tests = {
  "the page waits for the plugin before it calls a tile missing"() {
    const p = page();
    open(p, { tile: "Gatus", column: 1, link: "" });
    const { waiting, empty } = p.elements;
    assert.strictEqual(waiting.hidden, false);
    assert.strictEqual(waiting.textContent, "Kacheln werden geladen …");
    assert.strictEqual(waiting.classList.contains("error"), false);
    assert.strictEqual(empty.hidden, true, "no hint about Tessera's settings before the answer");
    assert.deepStrictEqual(optionTexts(p), ["– Kachel wählen –", "Gatus"]);
    assert.strictEqual(p.elements.tile.value, "Gatus");
  },
  "without an answer the page says that the plugin does not answer and keeps asking"() {
    const p = page();
    open(p, { tile: "Gatus", column: 1, link: "" });
    assert.strictEqual(requests(p), 1);
    p.advance(2000);
    assert.strictEqual(p.elements.waiting.textContent, "Kacheln werden geladen …");
    p.advance(2000);
    const { waiting } = p.elements;
    assert.ok(waiting.textContent.startsWith("Das Plugin antwortet nicht."), waiting.textContent);
    assert.ok(waiting.textContent.includes("tessera-streamdeck."), "names the log");
    assert.strictEqual(waiting.classList.contains("error"), true);
    assert.strictEqual(requests(p), 3, "asked again every two seconds");
  },
  "a late answer replaces the note and stops the asking"() {
    const p = page();
    open(p, { tile: "Gatus", column: 2, link: "" });
    p.advance(6000);
    answer(p, { tiles: ["Argo CD"], lang: "en", error: null });
    assert.strictEqual(p.elements.waiting.hidden, true);
    assert.deepStrictEqual(optionTexts(p), ["– choose a tile –", "Argo CD", "Gatus (not in tessera.toml)"]);
    assert.strictEqual(p.elements.column.value, "2");
    const asked = requests(p);
    p.advance(10000);
    assert.strictEqual(requests(p), asked);
    assert.strictEqual(p.timers(), 0);
  },
  "an empty list after the answer points to Tessera's settings"() {
    const p = page();
    open(p, { tile: "", column: 1, link: "" });
    answer(p, { tiles: [], lang: "de", error: null });
    assert.strictEqual(p.elements.empty.hidden, false);
    assert.strictEqual(p.elements.waiting.hidden, true);
  },
  "a broken configuration is named instead of the empty list"() {
    const p = page();
    open(p, { tile: "", column: 1, link: "" });
    answer(p, { tiles: [], lang: "de", error: "line 3" });
    assert.strictEqual(p.elements.error.hidden, false);
    assert.strictEqual(p.elements.error.textContent, "tessera.toml ist fehlerhaft: line 3");
    assert.strictEqual(p.elements.empty.hidden, true);
  },
  "the own link is labelled as in the documentation"() {
    const p = page();
    open(p, { tile: "", column: 1, link: "" });
    answer(p, { tiles: [], lang: "en", error: null });
    const label = p.context.document.querySelectorAll().find((el) => el.dataset.text === "link");
    assert.strictEqual(label.textContent, "Own link");
  },
  "changes are stored as the key's settings"() {
    const p = page();
    open(p, { tile: "", column: 1, link: "" });
    answer(p, { tiles: ["Gatus"], lang: "de", error: null });
    p.elements.tile.value = "Gatus";
    p.elements.link.value = "  https://status.example.internal  ";
    p.elements.link.listeners.change();
    const stored = p.socket().sent.filter((m) => m.event === "setSettings").pop();
    assert.deepStrictEqual(stored, {
      event: "setSettings",
      context: "PI",
      payload: { tile: "Gatus", column: 1, link: "https://status.example.internal" },
    });
  },
};

let failed = 0;
for (const [name, test] of Object.entries(tests)) {
  try {
    test();
    console.log("ok   " + name);
  } catch (error) {
    failed += 1;
    console.log("FAIL " + name + "\n     " + String(error && error.message));
  }
}
process.exit(failed === 0 ? 0 : 1);

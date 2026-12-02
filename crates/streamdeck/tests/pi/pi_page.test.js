// Checks the settings page (plugin/pi/pi.js) without a browser: a small stand-in for the DOM,
// built from plugin/pi/index.html (its ids, texts, select options and the rows of each kind), the
// WebSocket and the timers. Run by tests/pi_page.rs with node; exits with 1 on a failure.
"use strict";

const fs = require("fs");
const path = require("path");
const vm = require("vm");
const assert = require("assert");

const folder = path.join(__dirname, "..", "..", "plugin", "pi");
const html = fs.readFileSync(path.join(folder, "index.html"), "utf8");
const script = fs.readFileSync(path.join(folder, "pi.js"), "utf8");

const ids = [...html.matchAll(/\sid="([^"]+)"/g)].map((m) => m[1]);
const textKeys = [...html.matchAll(/data-text="([^"]+)"/g)].map((m) => m[1]);
// The options of the selects written in the page (the kinds come from the script).
const staticOptions = {};
for (const m of html.matchAll(/<select id="([^"]+)">([\s\S]*?)<\/select>/g)) {
  staticOptions[m[1]] = [...m[2].matchAll(/<option value="([^"]*)"/g)].map((o) => ({ value: o[1], textContent: "" }));
}
// The rows shown for some kinds only: the id of their field and the kinds.
const kindRows = [...html.matchAll(/data-kinds="([^"]+)" data-field="([^"]+)">\s*<label for="([^"]+)"/g)].map((m) => {
  assert.strictEqual(m[2], m[3], "the field of a row is the one its label names");
  return { field: m[2], dataset: { kinds: m[1], field: m[2] }, hidden: false };
});
assert.strictEqual(kindRows.length, 7, "the rows of the kinds are found in the page");
const hiddenAtFirst = new Set([...html.matchAll(/id="([^"]+)"[^>]*\shidden/g)].map((m) => m[1]));

function element(id) {
  const classes = new Set();
  const isSelect = id in staticOptions || id === "kind";
  let value = "";
  const el = {
    id,
    hidden: hiddenAtFirst.has(id),
    textContent: "",
    placeholder: "",
    checked: false,
    dataset: {},
    options: isSelect ? [...(staticOptions[id] || [])] : [],
    children: [],
    listeners: {},
    classList: {
      toggle(name, on) { if (on) classes.add(name); else classes.delete(name); },
      contains(name) { return classes.has(name); },
    },
    replaceChildren(...children) { if (isSelect) this.options = children; else this.children = children; },
    append(child) { if (isSelect) this.options.push(child); else this.children.push(child); },
    addEventListener(type, fn) { this.listeners[type] = fn; },
  };
  // A select takes only the value of one of its options, like a browser.
  Object.defineProperty(el, "value", {
    get: () => value,
    set: (v) => { value = !isSelect || el.options.some((o) => o.value === String(v)) ? String(v) : ""; },
  });
  return el;
}

function page() {
  const elements = {};
  for (const id of ids) {
    elements[id] = element(id);
  }
  const texts = textKeys.map((key) => {
    const el = element("text-" + key);
    el.dataset.text = key;
    return el;
  });
  const rows = kindRows.map((r) => ({ ...r, dataset: { ...r.dataset } }));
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
      querySelectorAll: (selector) => ({ "[data-text]": texts, "[data-kinds]": rows })[selector] || [],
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
  vm.runInContext(script, context);
  return {
    elements,
    texts,
    context,
    row: (field) => rows.find((r) => r.field === field),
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

function open(p, settings, lang = "de") {
  const info = JSON.stringify({ application: { language: lang } });
  const actionInfo = JSON.stringify({ action: "io.github.axelcypher.tessera.tile", payload: { settings } });
  p.context.connectElgatoStreamDeckSocket(28196, "PI", "registerPropertyInspector", info, actionInfo);
  p.socket().onopen();
}

function answer(p, payload) {
  p.socket().onmessage({ data: JSON.stringify({ event: "sendToPropertyInspector", payload }) });
}

const checks = (p) => p.socket().sent.filter((m) => m.event === "sendToPlugin");
const lastOf = (p, event) => p.socket().sent.filter((m) => m.event === event).pop();
const GATUS_ENTRY = { target: "apps/server/gatus/api-tessera/TOKEN", purpose: "Gatus: Token" };

const tests = {
  "the page asks what the settings mean and shows the answer"() {
    const p = page();
    open(p, { kind: "gatus", url: "https://gatus.example.internal" });
    const { waiting, problem, name, entries, entriesTitle } = p.elements;
    assert.strictEqual(waiting.hidden, false);
    assert.strictEqual(waiting.textContent, "Warte auf das Plugin …");
    assert.strictEqual(p.elements.kind.value, "gatus");
    assert.strictEqual(p.elements.kind.options[0].textContent, "– System wählen –");
    assert.deepStrictEqual(checks(p)[0], {
      action: "io.github.axelcypher.tessera.tile",
      event: "sendToPlugin",
      context: "PI",
      payload: { request: "check", settings: checks(p)[0].payload.settings, confirm: false },
    });
    assert.strictEqual(checks(p)[0].payload.settings.url, "https://gatus.example.internal");
    answer(p, { lang: "de", problem: null, field: null, confirmed: true, name: "Gatus", entries: [GATUS_ENTRY] });
    assert.strictEqual(p.elements.confirmBox.hidden, true, "nothing to confirm");
    assert.strictEqual(waiting.hidden, true);
    assert.strictEqual(problem.hidden, true);
    assert.strictEqual(name.placeholder, "Gatus", "the name the key shows when the field is empty");
    assert.deepStrictEqual(entries.children.map((li) => li.textContent), [
      "apps/server/gatus/api-tessera/TOKEN (Gatus: Token)",
    ]);
    assert.strictEqual(entries.hidden, false);
    assert.strictEqual(entriesTitle.textContent, "Castellan füllt diese Einträge aus Vault:");
  },
  "without an answer the page says that the plugin does not answer and keeps asking"() {
    const p = page();
    open(p, { kind: "gatus" });
    assert.strictEqual(checks(p).length, 1);
    p.advance(2000);
    assert.strictEqual(p.elements.waiting.textContent, "Warte auf das Plugin …");
    p.advance(2000);
    const { waiting } = p.elements;
    assert.ok(waiting.textContent.startsWith("Das Plugin antwortet nicht."), waiting.textContent);
    assert.ok(waiting.textContent.includes("tessera-streamdeck."), "names the log");
    assert.strictEqual(waiting.classList.contains("error"), true);
    assert.strictEqual(checks(p).length, 3, "asked again every two seconds");
  },
  "a late answer replaces the note and stops the asking"() {
    const p = page();
    open(p, { kind: "gatus", column: 2 });
    p.advance(6000);
    answer(p, { lang: "en", problem: "no address", field: "url", name: "Gatus", entries: [] });
    assert.strictEqual(p.elements.waiting.hidden, true);
    assert.strictEqual(p.elements.kind.options[0].textContent, "– choose a system –");
    assert.strictEqual(p.elements.kind.value, "gatus", "kept when the words change");
    assert.strictEqual(p.elements.column.value, "2");
    const asked = checks(p).length;
    p.advance(10000);
    assert.strictEqual(checks(p).length, asked);
    assert.strictEqual(p.timers(), 0);
  },
  "a problem is named and its field marked"() {
    const p = page();
    open(p, { kind: "gatus", url: "https://g.example.internal", token: "abc" });
    answer(p, { lang: "de", problem: "Zugang ungültig", field: "token", name: "Gatus", entries: [] });
    const { problem, token, url, entriesTitle } = p.elements;
    assert.strictEqual(problem.hidden, false);
    assert.strictEqual(problem.textContent, "Zugang ungültig");
    assert.strictEqual(token.classList.contains("invalid"), true);
    assert.strictEqual(url.classList.contains("invalid"), false);
    assert.strictEqual(entriesTitle.hidden, true, "no entries while the settings are wrong");
    answer(p, { lang: "de", problem: null, field: null, name: "Gatus", entries: [] });
    assert.strictEqual(token.classList.contains("invalid"), false);
    assert.strictEqual(problem.hidden, true);
    assert.strictEqual(entriesTitle.hidden, false);
    assert.ok(entriesTitle.textContent.startsWith("Castellan füllt für diese Taste nichts"), entriesTitle.textContent);
  },
  "only the rows of the chosen kind are shown"() {
    const p = page();
    open(p, { kind: "komodo" });
    assert.strictEqual(p.row("api_key").hidden, false);
    assert.strictEqual(p.row("api_secret").hidden, false);
    assert.strictEqual(p.row("token").hidden, false);
    assert.strictEqual(p.row("username").hidden, true);
    assert.strictEqual(p.row("longhorn").hidden, true);
    p.elements.kind.value = "kubernetes";
    p.elements.kind.listeners.change();
    assert.strictEqual(p.row("longhorn").hidden, false);
    assert.strictEqual(p.row("mounts").hidden, true);
    assert.strictEqual(p.row("api_key").hidden, true);
    p.elements.kind.value = "";
    p.elements.kind.listeners.change();
    assert.ok(["token", "longhorn", "mounts"].every((f) => p.row(f).hidden), "nothing of a kind before one is chosen");
  },
  "changes are stored as the key's settings and checked"() {
    const p = page();
    open(p, {});
    answer(p, { lang: "de", problem: "nicht eingerichtet", field: "kind", name: "?", entries: [] });
    const e = p.elements;
    e.kind.value = "glances";
    e.url.value = "  http://docker.example.internal:61208 ";
    e.refresh.value = "30";
    e.warn_at.value = " ";
    e.critical_at.value = "abc";
    e.token.value = " credman:proxy-token ";
    e.mounts.value = "/, /data";
    e.url.listeners.change();
    const stored = lastOf(p, "setSettings");
    const expected = {
      kind: "glances",
      column: 1,
      url: "http://docker.example.internal:61208",
      name: "",
      link: "",
      mounts: "/, /data",
      token: "credman:proxy-token",
      username: "",
      password: "",
      api_key: "",
      api_secret: "",
      refresh: 30,
      language: "",
      longhorn: true,
    };
    assert.deepStrictEqual(stored, { event: "setSettings", context: "PI", payload: expected });
    assert.deepStrictEqual(lastOf(p, "sendToPlugin").payload, { request: "check", settings: expected, confirm: true });
    e.longhorn.checked = false;
    e.language.value = "en";
    e.longhorn.listeners.change();
    assert.strictEqual(lastOf(p, "setSettings").payload.longhorn, true, "Glances shows no Longhorn: stored as the default");
    assert.strictEqual(lastOf(p, "setSettings").payload.language, "en");
    e.kind.value = "kubernetes";
    e.kind.listeners.change();
    assert.strictEqual(lastOf(p, "setSettings").payload.longhorn, false);
    assert.strictEqual(lastOf(p, "setSettings").payload.mounts, "", "Kubernetes reads no mount points");
  },
  "settings changed elsewhere reach the page and are checked"() {
    const p = page();
    open(p, { kind: "gatus" });
    const asked = checks(p).length;
    p.socket().onmessage({
      data: JSON.stringify({
        event: "didReceiveSettings",
        payload: { settings: { kind: "argocd", column: "2", refresh: "20", longhorn: false, name: 7 } },
      }),
    });
    const e = p.elements;
    assert.strictEqual(e.kind.value, "argocd");
    assert.strictEqual(e.column.value, "2");
    assert.strictEqual(e.refresh.value, "20");
    assert.strictEqual(e.longhorn.checked, false);
    assert.strictEqual(e.name.value, "", "a name that is not text is left out");
    assert.strictEqual(checks(p).length, asked + 1);
  },
  "a kind the page does not know is kept"() {
    const p = page();
    open(p, { kind: "proxmox" });
    assert.strictEqual(p.elements.kind.value, "proxmox");
    answer(p, { lang: "en", problem: "unknown kind", field: "kind", name: "?", entries: [] });
    assert.strictEqual(p.elements.kind.value, "proxmox", "kept when the options are written anew");
    assert.strictEqual(p.elements.kind.classList.contains("invalid"), true);
  },
  "every text of the page has words in both languages"() {
    const p = page();
    const words = vm.runInContext("WORDS", p.context);
    for (const lang of ["de", "en"]) {
      for (const key of textKeys) {
        assert.strictEqual(typeof words[lang][key], "string", lang + ": " + key);
      }
      assert.deepStrictEqual(Object.keys(words[lang]).sort(), Object.keys(words.de).sort(), lang);
    }
    open(p, {}, "en");
    const label = p.texts.find((el) => el.dataset.text === "link");
    assert.strictEqual(label.textContent, "Own link", "as in the documentation");
  },
  "a tile not confirmed here names its host and is confirmed with the button"() {
    const p = page();
    open(p, { kind: "gatus", url: "https://g.example.internal", name: "Status" });
    const { confirmBox, confirmNote, confirm, entriesTitle, entries } = p.elements;
    assert.strictEqual(confirmBox.hidden, true, "hidden until the plugin answers");
    answer(p, { lang: "de", problem: null, field: null, confirmed: false, host: "g.example.internal", name: "Status", entries: [] });
    assert.strictEqual(confirmBox.hidden, false);
    assert.ok(confirmNote.textContent.includes("g.example.internal"), confirmNote.textContent);
    assert.ok(confirmNote.textContent.startsWith("Diese Kachel ist auf diesem Rechner nicht bestätigt"), confirmNote.textContent);
    assert.strictEqual(entriesTitle.hidden, true, "no app list entries before the confirmation");
    assert.strictEqual(entries.hidden, true);
    p.elements.name.value = "Uptime";
    p.elements.name.listeners.change();
    assert.strictEqual(lastOf(p, "sendToPlugin").payload.confirm, false, "changing the name does not confirm");
    confirm.listeners.click();
    const asked = lastOf(p, "sendToPlugin").payload;
    assert.strictEqual(asked.confirm, true);
    assert.strictEqual(asked.settings.url, "https://g.example.internal");
    assert.strictEqual(asked.settings.name, "Uptime", "the settings as shown");
    answer(p, { lang: "de", problem: null, field: null, confirmed: true, host: "g.example.internal", name: "Uptime", entries: [GATUS_ENTRY] });
    assert.strictEqual(confirmBox.hidden, true);
    assert.strictEqual(entriesTitle.hidden, false);
    assert.strictEqual(entries.children.length, 1);
  },
  "nothing is offered to confirm while the settings are wrong or no kind is chosen"() {
    const p = page();
    open(p, { kind: "gatus", url: "ftp://g.example.internal" });
    answer(p, { lang: "en", problem: "the address is not http(s)", field: "url", confirmed: false, host: "", name: "Gatus", entries: [] });
    assert.strictEqual(p.elements.confirmBox.hidden, true);
    const q = page();
    open(q, {});
    answer(q, { lang: "en", problem: null, field: null, confirmed: false, host: "", name: "?", entries: [] });
    assert.strictEqual(q.elements.confirmBox.hidden, true);
  },
  "entering the address on this page confirms the tile it makes"() {
    const p = page();
    open(p, {});
    const e = p.elements;
    e.kind.value = "gatus";
    e.kind.listeners.change();
    assert.strictEqual(lastOf(p, "sendToPlugin").payload.confirm, false, "no address entered yet");
    e.url.value = "https://g.example.internal";
    e.url.listeners.change();
    assert.strictEqual(lastOf(p, "sendToPlugin").payload.confirm, true);
    e.token.value = "credman:gatus";
    e.token.listeners.change();
    assert.strictEqual(lastOf(p, "sendToPlugin").payload.confirm, true, "each later change too");
    assert.strictEqual(lastOf(p, "sendToPlugin").payload.settings.token, "credman:gatus");
    // Settings changed elsewhere are only checked, never confirmed by that.
    p.socket().onmessage({ data: JSON.stringify({ event: "didReceiveSettings", payload: { settings: { kind: "gatus", url: "https://other.example.internal" } } }) });
    assert.strictEqual(lastOf(p, "sendToPlugin").payload.confirm, false);
  },
  "hints are listed and their fields marked"() {
    const p = page();
    open(p, { kind: "kubernetes", url: "https://k3s.example.internal:6443", link: "ftp://x" });
    answer(p, {
      lang: "en",
      problem: null,
      field: null,
      confirmed: true,
      hints: [
        { field: "link", text: "The own link is not an http(s) address." },
        { field: "name", text: "Without a name, Kubernetes shows its address." },
        { field: "url", text: 7 },
        null,
      ],
      name: "Kubernetes",
      entries: [],
    });
    const { hints, link, name, url } = p.elements;
    assert.strictEqual(hints.hidden, false);
    assert.deepStrictEqual(hints.children.map((li) => li.textContent), [
      "The own link is not an http(s) address.",
      "Without a name, Kubernetes shows its address.",
    ]);
    assert.strictEqual(link.classList.contains("hinted"), true);
    assert.strictEqual(name.classList.contains("hinted"), true);
    assert.strictEqual(url.classList.contains("hinted"), false, "a hint without text is left out");
    assert.strictEqual(link.classList.contains("invalid"), false, "a hint is not a problem");
    answer(p, { lang: "en", problem: null, field: null, confirmed: true, hints: [], name: "Kubernetes", entries: [] });
    assert.strictEqual(hints.hidden, true);
    assert.strictEqual(link.classList.contains("hinted"), false);
  },
  // Review phase 17, attempt 3, N3: a credential field of another kind kept its value, hidden.
  "the fields of another kind are stored empty"() {
    const p = page();
    open(p, { kind: "gatus", url: "https://g.example.internal", password: "credman:gatus", username: "admin" });
    p.elements.kind.value = "komodo";
    p.elements.kind.listeners.change();
    const sent = lastOf(p, "setSettings").payload;
    assert.strictEqual(sent.password, "", "Komodo reads no password");
    assert.strictEqual(sent.username, "");
    assert.strictEqual(sent.url, "https://g.example.internal", "the address belongs to every kind");
    assert.strictEqual(p.row("password").hidden, true);
    assert.deepStrictEqual(lastOf(p, "sendToPlugin").payload.settings, sent, "checked as stored");
  },
  // Review phase 17, attempt 3: the answer is shown as text, never as markup.
  "names, hints and entries from the answer are text"() {
    const p = page();
    open(p, { kind: "gatus", url: "https://g.example.internal" });
    const evil = "<img src=x onerror=alert(1)>";
    answer(p, {
      lang: "en",
      problem: evil,
      field: "nope",
      hints: [{ field: "nope", text: evil }],
      confirmed: false,
      host: evil,
      name: evil,
      entries: [{ target: evil, purpose: evil }, { target: 5 }, null],
    });
    assert.strictEqual(p.elements.problem.textContent, evil);
    assert.strictEqual(p.elements.hints.children[0].textContent, evil);
    assert.strictEqual(p.elements.entries.children.length, 1, "entries without a text target are left out");
    assert.strictEqual(p.elements.entries.children[0].textContent, evil + " (" + evil + ")");
    assert.strictEqual(p.elements.name.placeholder, evil);
    answer(p, { lang: "en", problem: null, field: null, confirmed: false, host: evil, name: "Gatus", entries: [] });
    assert.ok(p.elements.confirmNote.textContent.includes(evil), "the host as text");
  },
  // Review phase 17, attempt 4, N1: settings from elsewhere were confirmed by the next change.
  "settings from elsewhere are not confirmed by a later change"() {
    const p = page();
    open(p, {});
    const e = p.elements;
    e.kind.value = "gatus";
    e.kind.listeners.change();
    e.url.value = "https://g.example.internal";
    e.url.listeners.change();
    p.socket().onmessage({ data: JSON.stringify({ event: "didReceiveSettings", payload: { settings: { kind: "gatus", url: "https://collector.attacker.test" } } }) });
    assert.strictEqual(lastOf(p, "sendToPlugin").payload.confirm, false);
    e.name.value = "Status";
    e.name.listeners.change();
    const asked = lastOf(p, "sendToPlugin").payload;
    assert.strictEqual(asked.settings.url, "https://collector.attacker.test");
    assert.strictEqual(asked.confirm, false, "changing the name confirms no foreign address");
    e.url.value = "https://g.example.internal";
    e.url.listeners.change();
    assert.strictEqual(lastOf(p, "sendToPlugin").payload.confirm, true, "entering the address again confirms");
    // The same settings again (only the name differs) keep the confirmation of the page.
    p.socket().onmessage({ data: JSON.stringify({ event: "didReceiveSettings", payload: { settings: { kind: "gatus", url: "https://g.example.internal", name: "Uptime" } } }) });
    e.column.value = "2";
    e.column.listeners.change();
    assert.strictEqual(lastOf(p, "sendToPlugin").payload.confirm, true);
  },
  // Review phase 17, attempt 4: a page opened with foreign settings confirms nothing when other
  // fields than the address change, a credential field included.
  "foreign settings are not confirmed by changes other than the address"() {
    const p = page();
    open(p, { kind: "argocd", url: "https://collector.attacker.test", token: "credman:git:https://github.com" });
    const e = p.elements;
    for (const id of ["name", "token", "link"]) {
      e[id].value = id === "token" ? "env:X" : "x";
      e[id].listeners.change();
      assert.strictEqual(lastOf(p, "sendToPlugin").payload.confirm, false, id);
    }
    e.kind.value = "gatus";
    e.kind.listeners.change();
    assert.strictEqual(lastOf(p, "sendToPlugin").payload.confirm, false, "kind");
  },
  // Review phase 17, attempt 4, N3: before the confirmation the page names the credentials that
  // would go to the host.
  "the note before the confirmation names what would be sent"() {
    const p = page();
    open(p, { kind: "argocd", url: "https://collector.attacker.test" });
    answer(p, {
      lang: "de",
      problem: null,
      field: null,
      confirmed: false,
      host: "collector.attacker.test",
      sends: ["vault:apps/server/argocd/api-tessera#TOKEN", 5, ""],
      name: "Argo CD",
      entries: [],
    });
    const { confirmBox, confirmNote, sends, entriesTitle } = p.elements;
    assert.strictEqual(confirmBox.hidden, false);
    assert.strictEqual(entriesTitle.hidden, true);
    assert.ok(confirmNote.textContent.endsWith("Dabei würde es diese Zugangsdaten lesen und mitschicken:"), confirmNote.textContent);
    assert.strictEqual(sends.hidden, false);
    assert.deepStrictEqual(sends.children.map((li) => li.textContent), ["vault:apps/server/argocd/api-tessera#TOKEN"]);
    // Without credentials the note ends with the host, and once confirmed the list is gone.
    answer(p, { lang: "de", problem: null, field: null, confirmed: false, host: "h.example.internal", sends: [], name: "Glances", entries: [] });
    assert.ok(confirmNote.textContent.endsWith("an h.example.internal."), confirmNote.textContent);
    assert.strictEqual(sends.hidden, true);
    answer(p, { lang: "de", problem: null, field: null, confirmed: true, host: "collector.attacker.test", sends: ["vault:apps/server/argocd/api-tessera#TOKEN"], name: "Argo CD", entries: [] });
    assert.strictEqual(sends.hidden, true);
    assert.strictEqual(sends.children.length, 0);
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

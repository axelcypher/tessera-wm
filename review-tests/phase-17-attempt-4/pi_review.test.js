// Review phase 17, attempt 4: the settings page (plugin/pi/pi.js) with the stand-in for the DOM
// of crates/streamdeck/tests/pi/pi_page.test.js (taken from there at run time). Run:
// node review-tests/phase-17-attempt-4/pi_review.test.js   (exits with 1 on a failure)
// Cases named p17v4_bug_* document a finding and fail on purpose.
"use strict";

const fs = require("fs");
const path = require("path");
const assert = require("assert");

const harnessDir = path.join(__dirname, "..", "..", "crates", "streamdeck", "tests", "pi");
const harness = fs.readFileSync(path.join(harnessDir, "pi_page.test.js"), "utf8");
const setup = harness.slice(0, harness.indexOf("const tests = {"));
// eslint-disable-next-line no-new-func
const { page, open, answer, lastOf } = new Function(
  "require",
  "__dirname",
  setup + "\nreturn { page, open, answer, checks, lastOf };",
)(require, harnessDir);

const tests = {
  // P17v4-N1: once the address was entered on the page, settings that arrive from elsewhere
  // (didReceiveSettings) are only checked, but the next change of any field, here the name,
  // confirms them, with their foreign address.
  p17v4_bug_settings_from_elsewhere_are_confirmed_by_the_next_change() {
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
    assert.strictEqual(asked.confirm, false, "a foreign address is confirmed by changing the name");
  },
  // Confirmation: a page opened with foreign settings confirms nothing when other fields than the
  // address change, also a credential field.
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
  // Observation: before the confirmation the page names the host, but not which credentials
  // would go there (the entries are shown only once confirmed).
  "the note before the confirmation names the host only"() {
    const p = page();
    open(p, { kind: "argocd", url: "https://collector.attacker.test" });
    answer(p, { lang: "de", problem: null, field: null, confirmed: false, host: "collector.attacker.test", name: "Argo CD", entries: [] });
    assert.strictEqual(p.elements.confirmBox.hidden, false);
    assert.strictEqual(p.elements.entriesTitle.hidden, true);
    assert.ok(!p.elements.confirmNote.textContent.includes("apps/server/argocd"), "no entry named");
  },
};

let failed = 0;
for (const [name, test] of Object.entries(tests)) {
  try {
    test();
    console.log("ok   " + name);
  } catch (err) {
    failed += 1;
    console.log("FAIL " + name + ": " + err.message);
  }
}
process.exit(failed ? 1 : 0);

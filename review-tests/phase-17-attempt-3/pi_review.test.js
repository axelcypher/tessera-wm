// Review phase 17, attempt 3: the settings page (plugin/pi/pi.js) with the stand-in for the DOM
// of crates/streamdeck/tests/pi/pi_page.test.js (taken from there at run time). Run:
// node review-tests/phase-17-attempt-3/pi_review.test.js   (exits with 1 on a failure)
// Cases named p17v3_bug_* document a finding and fail on purpose.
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
  // P17v3-N3: a credential field of another kind keeps its value when the kind changes. The plugin
  // checks it and names it as wrong, but the page hides its row: the page and the key say
  // "invalid credential" and the user cannot see or clear the field.
  p17v3_bug_a_wrong_field_of_another_kind_is_marked_but_hidden() {
    const p = page();
    open(p, { kind: "gatus", url: "https://g.example.internal", password: "typed-secret" });
    p.elements.kind.value = "komodo";
    p.elements.kind.listeners.change();
    const sent = lastOf(p, "setSettings").payload;
    assert.strictEqual(sent.password, "typed-secret", "the hidden value is still stored and checked");
    // The plugin's answer for these settings (see plugin.rs, field_name): the password is wrong.
    answer(p, { lang: "de", problem: "Zugang ungültig", field: "password", name: "Komodo", entries: [] });
    assert.strictEqual(p.elements.password.classList.contains("invalid"), true);
    assert.strictEqual(p.row("password").hidden, false, "the marked field cannot be seen");
  },
  // Confirmation: the answer is shown as text, never as markup.
  "names and entries from the answer are text"() {
    const p = page();
    open(p, { kind: "gatus", url: "https://g.example.internal" });
    const evil = "<img src=x onerror=alert(1)>";
    answer(p, { lang: "en", problem: evil, field: "nope", name: evil, entries: [{ target: evil, purpose: evil }, { target: 5 }, null] });
    assert.strictEqual(p.elements.problem.textContent, evil);
    assert.strictEqual(p.elements.entries.children.length, 1, "entries without a text target are left out");
    assert.strictEqual(p.elements.entries.children[0].textContent, evil + " (" + evil + ")");
    assert.strictEqual(p.elements.name.placeholder, evil);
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

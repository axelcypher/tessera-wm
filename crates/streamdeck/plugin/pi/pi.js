// The settings of a key: the tile it shows (kind of system, address, name, credential
// references, details) and how (column, own link). The page stores them as the key's settings
// (setSettings) and asks the plugin what they mean ({request: "check"}): what is missing or wrong,
// hints, whether the tile is confirmed on this computer, the name the key shows and the entries of
// the Windows Credential Manager that Castellan fills. Credential fields hold references
// (credman:, env:, vault:), never a secret; the plugin refuses anything else. Fields of other
// kinds are hidden and stored empty.
//
// The plugin fetches a tile, and sends credentials to its address, only once the tile is
// confirmed on this computer (the settings of a key may come from someone else's profile). Once
// the address has been entered on this page, every change confirms the tile it makes
// ("confirm": true); otherwise the page names the host and the credentials that would go there
// and confirms with its button. Settings that arrive from elsewhere with another kind, address or
// credential field are not confirmed by later changes until the address is entered again.
//
// Until the plugin answers, the page says it is waiting, and after a few seconds that the plugin
// does not answer (it may have crashed or been blocked); it keeps asking in case the plugin starts
// later.
"use strict";

const WORDS = {
  de: {
    kind: "Art",
    choose: "– System wählen –",
    url: "Adresse",
    urlHint: "https://…",
    name: "Name",
    column: "Spalte",
    first: "erste Spalte",
    second: "zweite Spalte (falls vorhanden)",
    link: "Eigener Link",
    linkHint: "Seite der Kachel",
    credentials: "Zugangsdaten",
    token: "Token",
    username: "Benutzer",
    password: "Passwort",
    api_key: "API-Schlüssel",
    api_secret: "API-Geheimnis",
    refHint: "leer: Standardeintrag",
    refHelp: "Leer lassen liest den Standardeintrag der Anmeldeinformationsverwaltung. Sonst ein Verweis wie credman:Name, env:NAME oder vault:apps/…#FELD, nie das Geheimnis selbst.",
    entries: "Castellan füllt diese Einträge aus Vault:",
    notConfirmed: "Diese Kachel ist auf diesem Rechner nicht bestätigt, etwa weil sie aus einem importierten Profil stammt. Erst nach der Bestätigung fragt das Plugin ab und schickt die Zugangsdaten an {host}.",
    sends: "Dabei würde es diese Zugangsdaten lesen und mitschicken:",
    confirmButton: "Bestätigen",
    noEntries: "Castellan füllt für diese Taste nichts (eigene Verweise oder keine Zugangsdaten).",
    advanced: "Erweitert",
    refresh: "Abfrage alle (s)",
    warn_at: "Warnung ab (%)",
    critical_at: "Kritisch ab (%)",
    language: "Sprache",
    auto: "wie Windows",
    de: "Deutsch",
    en: "Englisch",
    longhorn: "Longhorn zeigen",
    mounts: "Laufwerke",
    mountsHint: "/, /data",
    loading: "Warte auf das Plugin …",
    noAnswer: "Das Plugin antwortet nicht. Der Grund steht in seinem Log: %LOCALAPPDATA%\\Tessera\\logs\\tessera-streamdeck.<Datum>.log",
    help: "Kurz drücken öffnet den eigenen Link oder die Seite der Kachel, lang drücken fragt die Kachel neu ab. Abgefragt und gezeichnet wird wie bei Tesseras Kacheln; Tessera muss dafür nicht laufen.",
  },
  en: {
    kind: "Kind",
    choose: "– choose a system –",
    url: "Address",
    urlHint: "https://…",
    name: "Name",
    column: "Column",
    first: "first column",
    second: "second column (if any)",
    link: "Own link",
    linkHint: "the tile's page",
    credentials: "Credentials",
    token: "Token",
    username: "User name",
    password: "Password",
    api_key: "API key",
    api_secret: "API secret",
    refHint: "empty: standard entry",
    refHelp: "Left empty, the standard entry of the Windows Credential Manager is read. Otherwise a reference such as credman:name, env:NAME or vault:apps/…#FIELD, never the secret itself.",
    entries: "Castellan fills these entries from Vault:",
    notConfirmed: "This tile is not confirmed on this computer, for example because it comes from an imported profile. Only once it is confirmed does the plugin fetch it and send the credentials to {host}.",
    sends: "It would read and send these credentials:",
    confirmButton: "Confirm",
    noEntries: "Castellan fills nothing for this key (own references or no credentials).",
    advanced: "Advanced",
    refresh: "Fetch every (s)",
    warn_at: "Warn from (%)",
    critical_at: "Critical from (%)",
    language: "Language",
    auto: "like Windows",
    de: "German",
    en: "English",
    longhorn: "Show Longhorn",
    mounts: "Mount points",
    mountsHint: "/, /data",
    loading: "Waiting for the plugin …",
    noAnswer: "The plugin does not answer. The reason is in its log: %LOCALAPPDATA%\\Tessera\\logs\\tessera-streamdeck.<date>.log",
    help: "A short press opens the own link or the tile's page, a long press fetches the tile again. Fetched and drawn like Tessera's tiles; Tessera need not run.",
  },
};

// The kinds a key can show, in the order of the plugin (setup.rs).
const KINDS = [
  ["kubernetes", "Kubernetes"],
  ["glances", "Glances"],
  ["crontab-ui", "crontab-ui"],
  ["backup-ui", "backup-ui"],
  ["gatus", "Gatus"],
  ["argocd", "Argo CD"],
  ["komodo", "Komodo"],
];
// The text fields of the settings (each an input with that id).
const TEXTS = ["url", "name", "link", "mounts", "token", "username", "password", "api_key", "api_secret"];
const REFERENCES = ["token", "password", "api_key", "api_secret"];
// The number fields (left out of the settings while empty).
const NUMBERS = ["refresh", "warn_at", "critical_at"];
// The fields the plugin may name in a problem or a hint.
const MARKABLE = ["kind", "url", "name", "link", "token", "username", "password", "api_key", "api_secret", "warn_at"];

let socket = null;
let uuid = "";
let action = "";
let settings = readSettings({});
let words = WORDS.en;
// Whether the plugin has answered once; until then the page waits for it.
let answered = false;
let waitedLong = false;
// Whether the address was entered on this page: then each change confirms the tile it makes.
let addressTyped = false;
// The host of the last answer, for the confirmation.
let host = "";

// How long the page waits for the plugin before it says that the plugin does not answer, and how
// often it asks again meanwhile.
const NO_ANSWER_AFTER_MS = 4000;
const ASK_AGAIN_MS = 2000;

const $ = (id) => document.getElementById(id);

function language(code) {
  return String(code || "").toLowerCase().startsWith("de") ? "de" : "en";
}

function option(value, text) {
  const o = document.createElement("option");
  o.value = value;
  o.textContent = text;
  return o;
}

function applyWords(lang) {
  words = WORDS[lang];
  document.documentElement.lang = lang;
  for (const el of document.querySelectorAll("[data-text]")) {
    el.textContent = words[el.dataset.text];
  }
  $("kind").replaceChildren(option("", words.choose), ...KINDS.map(([value, text]) => option(value, text)));
  showKind();
  $("url").placeholder = words.urlHint;
  $("link").placeholder = words.linkHint;
  $("mounts").placeholder = words.mountsHint;
  for (const id of [...REFERENCES, "username"]) {
    $(id).placeholder = words.refHint;
  }
  showWaiting();
}

// The note while the plugin has not answered: waiting first, then that it does not answer.
function showWaiting() {
  const note = $("waiting");
  note.hidden = answered;
  note.classList.toggle("error", waitedLong);
  note.textContent = waitedLong ? words.noAnswer : words.loading;
}

// Shows the rows that belong to the chosen kind only.
function showRows() {
  for (const row of document.querySelectorAll("[data-kinds]")) {
    row.hidden = !settings.kind || !row.dataset.kinds.split(" ").includes(settings.kind);
  }
}

function send(message) {
  if (socket && socket.readyState === WebSocket.OPEN) {
    socket.send(JSON.stringify(message));
  }
}

function check(confirm) {
  send({ action, event: "sendToPlugin", context: uuid, payload: { request: "check", settings, confirm: Boolean(confirm) } });
}

// The fields that make a tile: settings from elsewhere that differ in one of them are a new tile.
const IDENTITY = ["kind", "url", "token", "username", "password", "api_key", "api_secret"];

// The fields of the rows that the kind `kind` does not show.
function hiddenFields(kind) {
  const hidden = new Set();
  for (const row of document.querySelectorAll("[data-kinds]")) {
    if (!kind || !row.dataset.kinds.split(" ").includes(kind)) {
      hidden.add(row.dataset.field);
    }
  }
  return hidden;
}

// The settings as stored: texts trimmed, numbers only when they are numbers, the fields the kind
// does not show empty.
function readForm() {
  const s = { kind: $("kind").value, column: Number($("column").value) === 2 ? 2 : 1 };
  const hidden = hiddenFields(s.kind);
  for (const id of TEXTS) {
    s[id] = hidden.has(id) ? "" : $(id).value.trim();
  }
  for (const id of NUMBERS) {
    const text = String($(id).value).trim();
    const n = Number(text);
    if (text !== "" && Number.isFinite(n)) {
      s[id] = n;
    }
  }
  s.language = $("language").value === "de" || $("language").value === "en" ? $("language").value : "";
  s.longhorn = hidden.has("longhorn") ? true : Boolean($("longhorn").checked);
  return s;
}

function save(changed) {
  if (changed === "url") {
    addressTyped = true;
  }
  settings = readForm();
  send({ event: "setSettings", context: uuid, payload: settings });
  showRows();
  check(addressTyped);
}

function readSettings(value) {
  const v = value && typeof value === "object" ? value : {};
  const text = (x) => (typeof x === "string" ? x : "");
  const s = {
    kind: text(v.kind).trim(),
    column: v.column === 2 || v.column === "2" ? 2 : 1,
    language: v.language === "de" || v.language === "en" ? v.language : "",
    longhorn: v.longhorn !== false,
  };
  for (const id of TEXTS) {
    s[id] = text(v[id]);
  }
  for (const id of NUMBERS) {
    const n = typeof v[id] === "string" && v[id].trim() !== "" ? Number(v[id]) : v[id];
    if (typeof n === "number" && Number.isFinite(n)) {
      s[id] = n;
    }
  }
  return s;
}

// Selects the kind of the settings; one this page does not know (from an older or newer plugin)
// is kept as it is, and the plugin names it.
function showKind() {
  const kind = $("kind");
  if (settings.kind && ![...kind.options].some((o) => o.value === settings.kind)) {
    kind.append(option(settings.kind, settings.kind));
  }
  kind.value = settings.kind;
}

function showSettings() {
  showKind();
  $("column").value = String(settings.column);
  for (const id of TEXTS) {
    $(id).value = settings[id];
  }
  for (const id of NUMBERS) {
    $(id).value = settings[id] === undefined ? "" : String(settings[id]);
  }
  $("language").value = settings.language;
  $("longhorn").checked = settings.longhorn;
  showRows();
}

// A list element with one text line per item.
function showList(list, texts) {
  list.replaceChildren(
    ...texts.map((text) => {
      const li = document.createElement("li");
      li.textContent = text;
      return li;
    }),
  );
  list.hidden = texts.length === 0;
}

// The plugin's answer to "check".
function showAnswer(payload) {
  const problem = typeof payload.problem === "string" ? payload.problem : "";
  $("problem").hidden = !problem;
  $("problem").textContent = problem;
  const hints = Array.isArray(payload.hints)
    ? payload.hints.filter((h) => h && typeof h.text === "string")
    : [];
  for (const id of MARKABLE) {
    $(id).classList.toggle("invalid", payload.field === id);
    $(id).classList.toggle("hinted", hints.some((h) => h.field === id));
  }
  showList($("hints"), hints.map((h) => h.text));
  host = typeof payload.host === "string" ? payload.host : "";
  const unconfirmed = !problem && payload.confirmed === false && Boolean(settings.kind);
  const sends = unconfirmed && Array.isArray(payload.sends) ? payload.sends.filter((s) => typeof s === "string" && s) : [];
  $("confirmBox").hidden = !unconfirmed;
  $("confirmNote").textContent = unconfirmed
    ? words.notConfirmed.replace("{host}", host) + (sends.length > 0 ? " " + words.sends : "")
    : "";
  showList($("sends"), sends);
  $("name").placeholder = typeof payload.name === "string" ? payload.name : "";
  const entries = Array.isArray(payload.entries)
    ? payload.entries.filter((e) => e && typeof e.target === "string")
    : [];
  showList(
    $("entries"),
    entries.map((e) => (typeof e.purpose === "string" && e.purpose ? e.target + " (" + e.purpose + ")" : e.target)),
  );
  $("entriesTitle").hidden = Boolean(problem) || unconfirmed || !settings.kind;
  $("entriesTitle").textContent = entries.length > 0 ? words.entries : words.noEntries;
}

// Called by the Stream Deck application when the page is shown.
// eslint-disable-next-line no-unused-vars
function connectElgatoStreamDeckSocket(port, inspectorUuid, registerEvent, info, actionInfo) {
  uuid = inspectorUuid;
  let parsedInfo = {};
  let parsedAction = {};
  try { parsedInfo = JSON.parse(info); } catch (_) { /* keep the defaults */ }
  try { parsedAction = JSON.parse(actionInfo); } catch (_) { /* keep the defaults */ }
  action = parsedAction.action || "";
  settings = readSettings(parsedAction.payload && parsedAction.payload.settings);
  applyWords(language(parsedInfo.application && parsedInfo.application.language));
  showSettings();

  socket = new WebSocket("ws://127.0.0.1:" + port);
  socket.onopen = () => {
    send({ event: registerEvent, uuid: inspectorUuid });
    check();
  };
  const started = Date.now();
  const timer = setInterval(() => {
    if (answered) {
      clearInterval(timer);
      return;
    }
    if (!waitedLong && Date.now() - started >= NO_ANSWER_AFTER_MS) {
      waitedLong = true;
      showWaiting();
    }
    check();
  }, ASK_AGAIN_MS);
  socket.onmessage = (event) => {
    let message;
    try { message = JSON.parse(event.data); } catch (_) { return; }
    if (message.event === "sendToPropertyInspector" && message.payload && typeof message.payload === "object") {
      answered = true;
      if (message.payload.lang === "de" || message.payload.lang === "en") {
        applyWords(message.payload.lang);
      }
      showAnswer(message.payload);
    } else if (message.event === "didReceiveSettings" && message.payload) {
      const received = readSettings(message.payload.settings);
      if (IDENTITY.some((id) => String(received[id]).trim() !== String(settings[id]).trim())) {
        addressTyped = false;
      }
      settings = received;
      showSettings();
      check();
    }
  };
}

for (const id of ["kind", "column", "language", "longhorn", ...TEXTS, ...NUMBERS]) {
  $(id).addEventListener("change", () => save(id));
}
// Confirms the tile of the current settings (the host named above the button).
$("confirm").addEventListener("click", () => check(true));

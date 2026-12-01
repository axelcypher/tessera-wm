// The settings of a key: which tile it shows, which column and the page a short press opens.
// The tile names come from the plugin (Tessera's configuration); this page only stores the
// settings of the key (setSettings), it never sees an address of a system or a secret.
"use strict";

const WORDS = {
  de: {
    tile: "Kachel",
    column: "Spalte",
    first: "erste Spalte",
    second: "zweite Spalte (falls vorhanden)",
    link: "Seite",
    linkHint: "Seite der Kachel",
    choose: "– Kachel wählen –",
    missing: " (nicht in tessera.toml)",
    empty: "Tessera hat keine Homelab-Kacheln. Kacheln legst du in den Tessera-Einstellungen unter Widgets an.",
    error: "tessera.toml ist fehlerhaft: ",
    help: "Kurz drücken öffnet die Seite, lang drücken fragt die Kachel neu ab. Zugangsdaten liest das Plugin wie Tessera aus der Windows-Anmeldeinformationsverwaltung.",
  },
  en: {
    tile: "Tile",
    column: "Column",
    first: "first column",
    second: "second column (if any)",
    link: "Page",
    linkHint: "the tile's page",
    choose: "– choose a tile –",
    missing: " (not in tessera.toml)",
    empty: "Tessera has no homelab tiles. Add tiles in Tessera's settings under Widgets.",
    error: "tessera.toml is broken: ",
    help: "A short press opens the page, a long press fetches the tile again. Like Tessera, the plugin reads credentials from the Windows Credential Manager.",
  },
};

let socket = null;
let uuid = "";
let action = "";
let settings = { tile: "", column: 1, link: "" };
let words = WORDS.en;

const $ = (id) => document.getElementById(id);

function language(code) {
  return String(code || "").toLowerCase().startsWith("de") ? "de" : "en";
}

function applyWords(lang) {
  words = WORDS[lang];
  document.documentElement.lang = lang;
  for (const el of document.querySelectorAll("[data-text]")) {
    el.textContent = words[el.dataset.text];
  }
  $("link").placeholder = words.linkHint;
}

function send(message) {
  if (socket && socket.readyState === WebSocket.OPEN) {
    socket.send(JSON.stringify(message));
  }
}

function save() {
  settings = {
    tile: $("tile").value,
    column: Number($("column").value) === 2 ? 2 : 1,
    link: $("link").value.trim(),
  };
  send({ event: "setSettings", context: uuid, payload: settings });
}

function option(value, text) {
  const o = document.createElement("option");
  o.value = value;
  o.textContent = text;
  return o;
}

function showTiles(names, error) {
  const select = $("tile");
  select.replaceChildren(option("", words.choose));
  for (const name of names) {
    select.append(option(name, name));
  }
  if (settings.tile && !names.includes(settings.tile)) {
    select.append(option(settings.tile, settings.tile + words.missing));
  }
  select.value = settings.tile || "";
  $("error").hidden = !error;
  $("error").textContent = error ? words.error + error : "";
  $("empty").hidden = names.length > 0 || Boolean(error);
}

function showSettings() {
  $("column").value = String(settings.column === 2 ? 2 : 1);
  $("link").value = settings.link || "";
  if ([...$("tile").options].some((o) => o.value === (settings.tile || ""))) {
    $("tile").value = settings.tile || "";
  }
}

function readSettings(value) {
  const s = value && typeof value === "object" ? value : {};
  return {
    tile: typeof s.tile === "string" ? s.tile : "",
    column: s.column === 2 ? 2 : 1,
    link: typeof s.link === "string" ? s.link : "",
  };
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
  showTiles([], null);
  showSettings();

  socket = new WebSocket("ws://127.0.0.1:" + port);
  socket.onopen = () => {
    send({ event: registerEvent, uuid: inspectorUuid });
    send({ action, event: "sendToPlugin", context: uuid, payload: { request: "tiles" } });
  };
  socket.onmessage = (event) => {
    let message;
    try { message = JSON.parse(event.data); } catch (_) { return; }
    if (message.event === "sendToPropertyInspector" && message.payload) {
      const names = Array.isArray(message.payload.tiles) ? message.payload.tiles.filter((n) => typeof n === "string") : [];
      if (message.payload.lang === "de" || message.payload.lang === "en") {
        applyWords(message.payload.lang);
      }
      showTiles(names, typeof message.payload.error === "string" ? message.payload.error : null);
      showSettings();
    } else if (message.event === "didReceiveSettings" && message.payload) {
      settings = readSettings(message.payload.settings);
      showSettings();
    }
  };
}

for (const id of ["tile", "column"]) {
  $(id).addEventListener("change", save);
}
$("link").addEventListener("change", save);

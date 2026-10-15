# Review Phase 12 – RGB-Canvas: räumliche Anordnung der Geräte (Versuch 2)
**Note: 8.9 / 10** — **BESTANDEN** (Schwelle 8.5)

## Zusammenfassung

Nachgeprüft wurden die Korrekturen der Befunde aus Versuch 1 (`phase-12-attempt-1.md`). Geprüfter
Stand ist `6981f5c` auf `dev`, mit diesen Commits:

- `4ded1db` (gemergt mit `dev` in `2addb21`, auf `dev` in `6981f5c`): P12-M2 und P12-N1 bis N5.
  - Monitore des Editors aus der letzten Antwort des FX-Dienstes (`editor_monitors`,
    `snapshot_monitors`, `same_arrangement`). Der Daemon-Schnappschuss wird beim Öffnen des Tabs,
    bei „Refresh“ und bei geänderter Anordnung neu geholt.
  - `DeviceEdit::begin`/`write` gegen verschmolzene Undo-Schritte und veraltete Indizes.
  - `rotate` wieder bitgleich.
  - Effekt-`aspect` aus dem Seitenverhältnis der Fläche (`effect_aspect`, nach dem Merge mit
    Phase 11 zusätzlich `effect_view` mit `CanvasView::whole`).
  - Doku und CHANGELOG.
- `833aea5` (gemergt in `7e6e7d7`): P12-M1 zusammen mit Phase-5-Korrekturen.
  - `DeviceStatus.controller` für automatisch hinzugefügte OpenRGB-Controller;
  - `found_controllers` bietet nur solche Einträge an;
  - „Name #2“ wird zu `match = "Name"`.
  - Die übrigen Phase-5-Änderungen prüft ein anderer Reviewer.
- Übernommene Reviewer-Tests: `crates/config/tests/review_p12a1.rs`,
  `crates/settings/tests/review_p12a1_editing.rs`, `crates/settings/tests/review_p12a1_found.rs`.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-12-attempt-2-settings.rs`, `review-tests/phase-12-attempt-2-fx.rs` und
`review-tests/phase-12-attempt-2-rgb.rs`.

**Ergebnis der Prüfung:**

- **Alle sieben Befunde aus Versuch 1 sind behoben.**
  - **M1:** Die ganze Kette ist geprüft, von `tessera-rgb` gegen den Mock-OpenRGB-Server bis zum
    Editor. Konfigurierte Geräte melden kein `controller`, im JSON fehlt der Schlüssel.
    Automatisch hinzugefügte melden den Controller-Namen, gleichnamige heißen „Name“ und
    „Name #2“.
  - **M2:** Mit laufendem FX-Dienst zeigt der Editor immer die Monitore der letzten Antwort, auch
    nach Hotplug. Ohne FX-Dienst erkennt der Abgleich mit den selbst gezählten Monitoren einen
    veralteten Schnappschuss.
  - **N1 bis N5:** Undo-Schritte sind getrennt, ein Zug schreibt nie ein fremdes Gerät, die
    Drehung ist bitgleich, der Effekt hat das Seitenverhältnis seiner Fläche, die Doku stimmt.
- **Die übernommenen Tests sind nicht aufgeweicht.**
  - Sie bilden jetzt die neuen Aufrufe der Oberfläche nach (`DeviceEdit::begin`/`write`); die
    alten `bug_*`-Fassungen umgingen genau diese Aufrufe.
  - Die Oberfläche benutzt `DeviceEdit` für alle drei Zugarten (`start_drag`, `drag_to`), das
    habe ich im Code nachgesehen.
- **Phase 11:** Das Zusammenspiel in `render.rs` ist schlüssig. Der Effekt bekommt `aspect` und
  `canvas_size` derselben Fläche, über die das Bild gestreckt wird. Ohne Desktop-Platzierung
  bleibt alles wie vorher (`aspect` 2, `canvas_size` 128 × 64).
- **Last:** Neu wird der FX-Dienst auch bei abgewählten Live-Farben alle 5 s gefragt, aber nur
  mit Fokus. Das sind etwa 10 KB/s und ein Neuzeichnen alle 5 s, vertretbar.

**Neu gefunden habe ich drei niedrige Befunde, keinen mittleren:**

- **P12v2-N1 (BESTÄTIGT, Test):** Aliasnamen der Monitore werden über Index und Rechteck
  zugeordnet, nicht über die Monitor-ID. Tauschen zwei gleich große Monitore ihre Plätze, trägt
  jeder den Alias des anderen, bis der Tab neu geöffnet wird.
- **P12v2-N2 (BESTÄTIGT, Test mit Mock-Server):** Wird bei zwei gleichen RAM-Riegeln zuerst
  „… #2“ aufs Canvas gezogen, treibt das neue Gerät den **ersten** Riegel. Der Editor bietet
  danach weiter „… #2“ an.
- **P12v2-N3 (BESTÄTIGT, Code):** Kleinigkeiten:
  - Ein Monitorwechsel während eines Zugs passt die Ansicht nie an.
  - Ein veralteter Kommentar.
  - Kein regulärer Test für `DeviceStatus.controller` in `tessera-rgb`.

## Kriterien und Gewichte

Übernommen aus Versuch 1:

| Kriterium | Gewicht | Begründung des Gewichts |
|---|---|---|
| Korrektheit der Geometrie und Laufzeit | 25 % | Das legt fest, welche Farbe jede LED beim Auftraggeber bekommt. Dazu gehören Koordinaten, Drehung, Spiegelung, gedrehte Monitore, negative Koordinaten, DPI, Rahmen, Abtastung an Monitorgrenzen und die Kompatibilität alter Konfigurationen. |
| Korrektheit und Robustheit des Editors | 20 % | Der Editor schreibt die Konfiguration. Geprüft sind Datenintegrität (Undo/Redo, Speichern, Neuladen), Verhalten bei Monitor-Änderungen und die Generik über alle Backends. |
| Feature-Vollständigkeit und Bedienbarkeit | 15 % | Der Umfang ist durch den Wunsch des Auftraggebers klar umrissen. |
| Performance und geringe Last | 10 % | Ausdrücklich verlangt: keine Neuberechnung pro Frame, Last von `rgb-preview`, Neuzeichnen der Oberfläche. |
| Testqualität und Abdeckung | 10 % | Wie in den früheren Phasen. |
| Codequalität und Vorbereitung auf Phase 11 | 10 % | Das Koordinatenmodell soll den großen Wallpaper-Canvas tragen; Phase 11 ist inzwischen gemergt. |
| Dokumentation | 10 % | Wie in den früheren Phasen. |

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit der Geometrie und Laufzeit | 25 % | 9.2 | **Gut gelöst:** <ul><li>N3: `rotate` rechnet wieder Schritt für Schritt wie vorher. Der übernommene Test vergleicht 20 000 Fälle bitgleich und ist grün.</li><li>N4: `effect_aspect` und `effect_view` nehmen beide `frame.area`. Damit passen `aspect`, `canvas_size` und `canvas_uv(uv) == uv` zur Fläche, über die das Bild gestreckt wird.</li><li>Ohne Rahmen bleibt alles bei 2:1 und `canvas_size` = 128 × 64; auch ein abgeschaltetes Desktop-Gerät ändert nichts (mein Test).</li><li>Die Klemmung auf 0,1–10 ist dokumentiert. Mein Test mit einem Stapel aus Hochformat-Monitoren und einem Gerät 100 000 px weit greift sie, ohne Panik.</li><li>Von den eingebauten Effekten nutzt nur `aurora` `aspect`; die übrigen arbeiten mit `uv` und laufen gewollt über die ganze Fläche.</li></ul> **Abzüge:** <ul><li>Dokumentierte Grenzen wie in Versuch 1: kein Monitor-Anker, im Mischbetrieb nur der abgetastete Monitor.</li><li>Ohne Abzug: Jenseits von 10:1 ist `aspect` geklemmt, `canvas_size` nicht. Eigene Shader, die das Verhältnis aus `canvas_size` bilden, sehen dann ein anderes als über `aspect`.</li></ul> |
| Korrektheit und Robustheit des Editors | 20 % | 8.8 | **Behoben:** <ul><li>M1: Mein Test gegen den Mock-Server bestätigt die Kette `tessera-rgb` → JSON → `found_controllers`. Ein konfiguriertes Gerät mit dem Namen des Controllers verdeckt einen zweiten, automatisch hinzugefügten Riegel nicht. Ein konfiguriertes Gerät ohne Bindung blockiert nichts (Test).</li><li>M2: Monitore aus der letzten Antwort, auch bei Hotplug (Test). Ohne FX-Dienst und ohne Daemon zeigt der Editor die Monitore, die Windows meldet (Test). Eine Antwort mit lauter kaputten Monitoren fällt auf den Schnappschuss zurück (Test).</li><li>N1: Drehfeld, „Turn back upright“ und Pfeiltasten sind getrennte Schritte; zwei Züge sind zwei Schritte. Undo während eines Zugs ist harmlos (Tests).</li><li>N2: Drei schnelle Neuladungen hintereinander schreiben nie ein fremdes Gerät (Test). Ein Neuladen, das die Zahlen des Geräts als Gleitkomma schreibt, beendet den Zug vorsichtshalber, ohne etwas zu schreiben (Test).</li></ul> **Abzüge:** <ul><li>P12v2-N1: Aliasnamen nach Platz statt nach ID (Test).</li><li>P12v2-N2: Wird „… #2“ zuerst gezogen, treibt das Gerät den ersten Riegel (Test, auch gegen den Mock-Server).</li></ul> |
| Feature-Vollständigkeit und Bedienbarkeit | 15 % | 8.8 | <ul><li>Neu: „Refresh“ fragt FX-Dienst und Daemon. Die Ansicht passt sich einer neuen Anordnung an. Der Status zeigt „static preview“ bei abgewählten Live-Farben.</li><li>Gleich wie in Versuch 1 begrenzt: kein Monitor-Anker, Zonennamen von Hand, automatisch hinzugefügte OpenRGB-Controller nicht gezeichnet, Pixel- statt physischer Größe bei gemischter DPI.</li><li>P12v2-N2 verwirrt: Nach dem Ziehen von „… #2“ steht „… #2“ weiter in der Liste.</li></ul> |
| Performance und geringe Last | 10 % | 8.9 | <ul><li>Unverändert gut: keine Neuberechnung pro Frame, höchstens eine Anfrage unterwegs (`rgb_pending`), ohne Fokus keine Abfrage und kein Neuzeichnen.</li><li>Ohne Fokus wird nur beim Öffnen des Tabs und bei „Refresh“ gefragt.</li><li>Der Daemon wird nur beim Öffnen, bei „Refresh“ und bei geänderter Anordnung gefragt (`fetch_state` fasst Anfragen zusammen).</li></ul> **Kleinigkeiten:** <ul><li>Neu: Bei abgewählten Live-Farben holt der Editor mit Fokus alle 5 s die ganze Antwort mit Bild (~50 KB), nur um die Monitore zu verfolgen; das Bild wird dann nicht gezeichnet. Etwa 10 KB/s und ein Neuzeichnen alle 5 s, also vertretbar. Eine Anfrage ohne Bild wäre sparsamer.</li><li>Unverändert aus Versuch 1: Der Renderer kopiert das Canvas-Bild jede Sekunde in die Telemetrie.</li></ul> |
| Testqualität und Abdeckung | 10 % | 8.6 | **Vorhanden:** <ul><li>Alle `bug_*`-Tests aus Versuch 1 sind übernommen und grün.</li><li>Neu: Tests zu `editor_monitors`, Aliasnamen, `DeviceEdit` (Neuladen ohne Änderung des Geräts, mit geändertem oder gelöschtem Gerät) und `effect_aspect`/`effect_view` mit dem 3,6:1-Beispiel.</li><li>Die Umstellung auf `DeviceEdit` weicht die Tests nicht auf. Sie prüfen jetzt die Bausteine, die die Oberfläche aufruft. Die Aufrufe selbst (UI) sind wie in Versuch 1 nur durch Lesen geprüft.</li></ul> **Lücken:** <ul><li>Kein regulärer Test in `tessera-rgb`, dass automatisch hinzugefügte Einträge `controller` tragen und konfigurierte nicht. Die M1-Tests der Einstellungen bauen `LiveDevice` von Hand; das Gegenstück liefert nur mein Review-Test.</li><li>Der Fall „zuerst … #2 gezogen“ ist in `review_p12a1_found.rs` als gewollt festgeschrieben („the placed device takes the first free stick“), ohne die Folge für die Riegel zu prüfen.</li><li>`poll`/`follow_arrangement` sind ungetestet (UI).</li></ul> |
| Codequalität und Vorbereitung auf Phase 11 | 10 % | 8.9 | <ul><li>`DeviceEdit` kapselt Undo-Schritt und Index-Prüfung sauber und ist ohne Fenster testbar.</li><li>`editor_monitors` ist eine reine Funktion mit klarer Rangfolge.</li><li>`effect_view` nutzt die gemeinsame `CanvasView` von Phase 11: RGB-Effekt und Desktop-Canvas sprechen dieselbe Sprache.</li><li>Clippy 1.97 und rustfmt sind sauber.</li></ul> **Kleinigkeiten:** <ul><li>Die Antwort enthält die Monitor-`id`, `LiveData::from_json` wirft sie aber weg; daher die Zuordnung nach Platz (N1).</li><li>`new_device` leitet den Controller aus dem Anzeigenamen ab (`without_copy_number`), obwohl `LiveDevice.controller` ihn liefert.</li><li>Der Kommentar von `IDLE_POLL` nennt den neuen Fall „Live-Farben abgewählt“ nicht.</li></ul> |
| Dokumentation | 10 % | 8.9 | **Behoben:** <ul><li>`settings.md` beschreibt Pixelgröße, Undo-Schritte, Neuladen während eines Zugs, die Herkunft der Monitore und die 5-s-Abfrage richtig.</li><li>`rgb.md` stimmt jetzt („takes them from the running FX service“).</li><li>`effects.md` erklärt `aspect`, die Klemmung, `canvas_size` und `canvas_uv` für Effekte. `ipc.md` nennt `controller`. Der falsche Kommentar von `found_controllers` ist ersetzt.</li></ul> **Kleinigkeiten:** <ul><li>`settings.md` und CHANGELOG: „the view is fitted to the new arrangement“ gilt nicht, wenn die Änderung während eines Zugs kommt (N3).</li><li>Der Hinweis zu `image` bei `source = "screen"` in `ipc.md` fehlt weiter; er war schon in Versuch 1 ohne Abzug.</li></ul> |

**Rechnung:** 0.25·9.2 + 0.20·8.8 + 0.15·8.8 + 0.10·8.9 + 0.10·8.6 + 0.10·8.9 + 0.10·8.9
= 2.300 + 1.760 + 1.320 + 0.890 + 0.860 + 0.890 + 0.890 = **8.910 ≈ 8.9**

## Status früherer Befunde

| Befund | Status | Beleg |
|---|---|---|
| P12-M1: „Found by OpenRGB“ bietet konfigurierte Geräte an; „… #2“ ohne `match` | **behoben** | `crates/rgb/src/openrgb/mod.rs:330` setzt `controller` nur für automatisch hinzugefügte Einträge; `lib.rs:170` lässt den Schlüssel sonst weg. `found_controllers` (`settings/src/device_layout.rs:372-396`) überspringt Einträge ohne `controller`; `new_device` (`:822-833`) setzt für „Name #2“ `match = "Name"`. Tests: `review_p12a1_found.rs` (2, grün); mein `ok_auto_added_entries_carry_their_controller` gegen den Mock-Server (grün). Rest: P12v2-N2. |
| P12-M2: Editor zeigt nach Umordnen oder Hotplug die alten Monitore | **behoben** | `editor_monitors` (`device_layout.rs:108-125`) bevorzugt die Monitore der letzten Antwort. `poll` (`ui/device_layout.rs:179-205`) fragt beim Öffnen und bei „Refresh“ auch den Daemon. `follow_arrangement` (`:210-220`) passt die Ansicht an und fragt den Daemon erneut. Tests: `the_editor_shows_the_monitors_of_the_last_answer`, `without_the_fx_service_an_outdated_snapshot_is_not_drawn`, meine Hotplug- und „nichts läuft“-Tests (grün). Rest: P12v2-N1. |
| P12-N1: Pfeiltasten und folgender Zug sind ein Undo-Schritt | **behoben** | `DeviceEdit::begin` (`device_layout.rs:726-729`) beendet den offenen Schritt. Ebenso `replace_device`, `drop_at` und das Drehfeld (`ui/device_layout.rs:1064-1073`). Tests: `nudging_then_dragging_is_two_undo_steps`, mein `ok_rotation_field_place_and_arrow_keys_are_separate_steps` (grün). |
| P12-N2: Zug über automatisches Neuladen schreibt veralteten Index | **behoben** | `DeviceEdit::is_current`/`write` (`device_layout.rs:734-755`); `drag_to` beendet den Zug bei `Ok(false)` (`ui/device_layout.rs:567-575`); `drop_at` vergleicht die Tabelle. Tests: zwei übernommene, mein `ok_several_quick_reloads_never_write_another_device` (drei Neuladungen) und `ok_a_device_rewritten_with_floats_ends_the_drag_safely` (grün). |
| P12-N3: gedrehte Canvas-Koordinaten nicht bitgleich | **behoben** | `rgb_layout.rs` `rotate` rechnet wieder mit Differenzen; `rotated_canvas_positions_are_bit_identical_to_the_old_mapping` mit 20 000 Fällen grün. |
| P12-N4: Effekte auf das Desktop-Rechteck gestreckt | **behoben** | `rgb_frame.rs:87-100` (`effect_aspect`, `effect_view`); `render.rs:2263-2267, 2379-2380`. Test des Umsetzers mit 3,6:1, meine Tests zu den Grenzen (grün). |
| P12-N5: Doku-Reste | **behoben** | `settings.md` („size in pixels“, mit gemischter DPI erklärt), Kommentar von `found_controllers` neu. Der Hinweis zu `ipc.md`/`screen` war ohne Abzug und bleibt offen. |

## Ausgeführte Prüfungen

- **Arbeitskopie:** eigener Worktree, `git merge --ff-only dev` auf `6981f5c`. Am Ende wurde
  `cargo clean` ausgeführt.
- **Formatierung:** `cargo fmt --all -- --check` ist sauber.
- **Clippy:** `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings` ist sauber.
- **Tests (Windows 11, Debug), alle grün:**
  - `tessera-config`: 248 Unit-Tests, dazu 4 + 6 + 6 (`review_p12a1`) + 13 + 19 (3 ignoriert)
    + 4 + 19 + 3 + 26 Integrationstests;
  - `tessera-rgb`: 199 (2 ignoriert; ohne meine zwei Tests);
  - `tessera-fx`: 206 (4 ignoriert), dazu 10 + 19 + 11 + 9;
  - `tessera-settings`: 175 Unit-Tests (mit `--skip not_running_is_detected_quickly --skip
    jobs_produce_events_and_wake_the_ui --skip dropping_the_worker_completes_the_save_in_progress`),
    dazu 9 (`review_p12a1_editing`) + 2 (`review_p12a1_found`) + 7 + 23 + 18 + 3 + 4.
- **Sicherheit der Testläufe:**
  - Vorher geprüft: Alle HID-Tests von `tessera-rgb` setzen einen simulierten Bus
    (`timing.hid_bus`). Jede Test-Konfiguration schaltet OpenRGB ab oder zeigt auf einen
    Mock-Server mit eigenem Port (nie 6742). `RgbConfig::default()` ist abgeschaltet. Kein Test
    von `tessera-fx` startet einen `DeviceManager` mit Geräten.
  - Die installierten Tessera-Prozesse und ihre Pipes habe ich nicht berührt, keine
    `tesserac`-Befehle ausgeführt, keine selbst gebauten Programme gestartet. An Geräte gingen
    keine Daten.
- **Eigene Tests**, zum Lauf vorübergehend eingehängt und danach wieder entfernt:
  - **Teil A** als `crates/settings/tests/review_p12a2.rs`, 9 Tests:
    - `ok_hotplug_follows_the_last_answer_and_keeps_the_aliases`;
    - `ok_without_fx_and_daemon_the_monitors_windows_reports`;
    - `ok_rotation_field_place_and_arrow_keys_are_separate_steps`;
    - `ok_two_drags_are_two_steps_and_undo_during_a_drag_is_harmless`;
    - `ok_several_quick_reloads_never_write_another_device`;
    - `ok_a_device_rewritten_with_floats_ends_the_drag_safely`;
    - `ok_a_configured_device_named_like_the_controller`;
    - **rot:** `bug_aliases_follow_the_monitor_not_its_place` (P12v2-N1: gezeigt `["Desk",
      "Wall"]`, erwartet `["Wall", "Desk"]`);
    - **rot:** `bug_dragging_the_second_identical_controller_first_binds_the_first` (P12v2-N2:
      Bindung `[0, 1]` statt `[1, 0]`; danach bietet der Editor weiter „… #2“ an).
  - **Teil B** als `crates/fx/tests/review_p12a2.rs`, 2 Tests, beide grün:
    - `ok_extreme_areas_are_clamped_as_documented` (Fläche 100 000 × 1080: `aspect` 10,
      `canvas_size` 92,6:1);
    - `ok_disabled_desktop_devices_leave_the_effect_at_two_to_one`.
  - **Teil C** als `crates/rgb/src/tests/review_p12a2.rs` (dazu vorübergehend
    `mod review_p12a2;` in `tests/mod.rs`), gegen den Mock-OpenRGB-Server auf 127.0.0.1:
    - `ok_auto_added_entries_carry_their_controller`: `[("GPU", None, 3), ("G.Skill Trident Z
      Neo", Some(…), 4), ("G.Skill Trident Z Neo #2", Some(…), 5)]`; im JSON fehlt `controller`
      beim konfigurierten Gerät;
    - **rot:** `bug_the_device_made_from_the_second_stick_drives_the_second_stick` (P12v2-N2: das
      aus „… #2“ entstandene Gerät hat 4 LEDs, also den ersten Riegel; der zweite mit 5 LEDs heißt
      danach „G.Skill Trident Z Neo“).
- **Code-Lektüre:**
  - vollständig: die Diffs von `4ded1db` und des P12-Teils von `833aea5`;
  - `settings/src/device_layout.rs` (Monitore, `found_controllers`, `new_device`, `DeviceEdit`);
  - `settings/src/ui/device_layout.rs` (`poll`, `follow_arrangement`, `canvas`, `drag_to`,
    `drop_at`, Inspektor);
  - `fx/src/rgb_frame.rs` und `render_canvas`/`update_devices` in `fx/src/win/render.rs` nach dem
    Merge mit Phase 11;
  - `openrgb::derive`/`bind`, `fx/service.rs` (`rgb_preview`, `devices_json`), `fx/monitors.rs`;
  - `document.rs` (`reload`, `end_edit`), das automatische Neuladen in `ui/mod.rs`, die
    eingebauten Effekt-Shader und die Doku-Diffs.
- **Nicht durchgeführt:** GUI-Lauf (keine selbst gebauten Programme auf diesem Rechner), Clippy
  für `x86_64-pc-windows-gnu`, Release-Build und echte Hardware.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

**P12v2-N1 – Aliasnamen der Monitore folgen dem Platz, nicht dem Monitor** — BESTÄTIGT (`bug_aliases_follow_the_monitor_not_its_place`)
- **Fundstellen:**
  - `crates/settings/src/device_layout.rs:114`: `editor_monitors` übernimmt den Namen aus dem
    Schnappschuss, wenn Index **und Rechteck** gleich sind.
  - `:285-290`: `LiveData::from_json` liest die `id` der Antwort nicht. `Monitor` (`:36-46`) hat
    kein Feld dafür, obwohl Antwort und Schnappschuss sie enthalten.
  - `crates/settings/src/ui/device_layout.rs:210-220`: `follow_arrangement` fragt den Daemon nur
    neu, wenn sich die **Rechtecke** ändern.
- **Szenario:**
  - Zwei gleich große Monitore „Desk“ (links, Hauptmonitor) und „Wall“ werden in Windows
    getauscht: „Wall“ links als Hauptmonitor, „Desk“ rechts.
  - Die Rechtecke bleiben (0, 0) und (1920, 0); der Window-Manager nummeriert nach Position.
  - Der Editor zeigt links „Desk“ und rechts „Wall“, auch im Inspektor („Near monitor 0 (Desk)“).
  - Weil die Anordnung gleich aussieht, wird der Schnappschuss nicht neu geholt, bis der Tab neu
    geöffnet oder „Refresh“ gedrückt wird.
  - Die Geometrie stimmt (Indizes sind Plätze), falsch sind nur die Namen.
  - Dieselbe Zuordnung kann nach einem Hotplug falsch bleiben, wenn der Daemon langsamer als der
    FX-Dienst ist: `FetchState` wird nur einmal pro Änderung geschickt.
- **Fix:** `id` in `Monitor` aufnehmen und Aliasnamen über die ID zuordnen. Den Schnappschuss
  auch dann neu holen, wenn eine ID der Antwort darin fehlt.

**P12v2-N2 – Wird „… #2“ zuerst gezogen, treibt das neue Gerät den ersten Riegel** — BESTÄTIGT (`bug_dragging_the_second_identical_controller_first_binds_the_first`, `bug_the_device_made_from_the_second_stick_drives_the_second_stick`)
- **Fundstellen:**
  - `crates/settings/src/device_layout.rs:822-833` (`new_device`): `name = "… #2"`, `match =
    "G.Skill Trident Z Neo"`.
  - `crates/settings/src/ui/device_layout.rs:589-594`: Das Gerät wird ans Ende der Liste
    angehängt.
  - `crates/rgb/src/openrgb/mod.rs:168-190` (`bind`): In Dateireihenfolge nimmt jedes Gerät den
    ersten freien Controller, dessen Name `match` enthält.
- **Szenario (die G.Skill-Riegel des Auftraggebers, noch nicht konfiguriert):**
  1. Angeboten werden „G.Skill Trident Z Neo“ (Riegel 1) und „… #2“ (Riegel 2).
  2. Der Auftraggeber zieht „… #2“ an die Stelle von Riegel 2. Das neue Gerät bindet nach dem
     Speichern **Riegel 1**.
  3. Schon vor dem Speichern bietet der Editor weiter „… #2“ an: `found_controllers` rechnet
     richtig damit, dass das neue Gerät den ersten freien Riegel nimmt. Für den Benutzer sieht es
     aus, als sei nichts passiert.
  4. Zieht er diesen Eintrag an die Stelle von Riegel 1, entsteht „… #2 2“, das Riegel 2 bindet.
     Die beiden Riegel zeigen jeweils die Farben des anderen Platzes.
  - In der anderen Reihenfolge („… “ zuerst) stimmt alles.
- **Folge:** Sichtbar vertauschte Farben bei genau dem Gerätepaar, das der Auftraggeber über
  OpenRGB betreiben will. Durch Tauschen der Positionen behebbar; keine Daten gehen verloren.
- **Fix:**
  - Das neue Gerät in der Datei so einfügen, dass es unter den Geräten mit gleichem `match` an
    der Stelle seines Controllers steht. „… #k“ kommt hinter die k−1 Geräte, die frühere gleiche
    Controller binden.
  - Oder nur den jeweils ersten freien gleichen Controller anbieten und „… #2“ erst danach.
  - Den Test in `review_p12a1_found.rs`, der das jetzige Verhalten festschreibt, anpassen.

**P12v2-N3 – Kleinigkeiten** — BESTÄTIGT (Code)
- `crates/settings/src/ui/device_layout.rs:211-219`: Ändert sich die Anordnung während eines
  Zugs, wird `fit` ausgelassen. `arrangement` wird trotzdem übernommen, also passt sich die
  Ansicht auch nach dem Zug nie an. `settings.md` und CHANGELOG sagen „the view is fitted“. Abhilfe:
  den Wunsch merken und nach dem Zug ausführen.
- `crates/settings/src/ui/device_layout.rs:43`: Der Kommentar von `IDLE_POLL` nennt nur „not
  running, RGB off“, nicht die abgewählten Live-Farben.
- Testlücke: Kein regulärer Test in `tessera-rgb` prüft `DeviceStatus.controller` und die Namen
  „Name #2“. Die Einstellungen verlassen sich darauf (M1). Mein Test
  `ok_auto_added_entries_carry_their_controller` kann übernommen werden.

**Hinweise ohne Abzug:**
- `new_device` leitet den Controller-Namen aus dem Anzeigenamen ab (`without_copy_number`,
  `device_layout.rs:400-405, 823`). `LiveDevice.controller` liefert ihn direkt. Ein Controller,
  dessen echter Name auf „ #<Zahl>“ endet, bekäme sonst ein zu kurzes `match`.
- Bei abgewählten Live-Farben würde eine Anfrage ohne Bild für das Verfolgen der Monitore reichen.
- Nach einem automatischen Neuladen zeigt `ed.selected` weiter auf den Index, nicht auf das Gerät.
  Fügt ein anderes Programm vorne ein Gerät ein, verschieben die Pfeiltasten danach das neue
  Gerät an diesem Index. Der Inspektor zeigt es dabei an, deshalb ohne Abzug.
- `same_table` unterscheidet `2700` und `2700.0`. Schreibt ein anderes Programm die Zahlen als
  Gleitkomma, endet ein laufender Zug, ohne zu schreiben; das ist die sichere Seite.

## Nur am echten System prüfbar

- **Monitore:** Umordnen, Wechsel des Hauptmonitors und Hotplug bei offenem Editor, mit FX-Dienst
  und ohne. Dabei: Folgt die Ansicht, stimmen die Aliasnamen?
- **Live-Farben bei 3,6:1:** Bleibt `aurora` auf den Geräten rund und stimmen Editor-Vorschau und
  Geräte überein?
- **OpenRGB-Namen** der echten RAM-Riegel und der RTX 2070 SUPER: „… #2“ und die Reihenfolge
  (P12v2-N2).
- **Last** von Einstellungen und `tessera-fx` bei offenem Editor mit und ohne Live-Farben.

## Was für eine höhere Note nötig wäre

1. **P12v2-N2:** Gleiche Controller in der Reihenfolge des Servers einfügen oder anbieten, mit
   Test gegen die Bindungsregel.
2. **P12v2-N1:** Aliasnamen über die Monitor-ID zuordnen.
3. **Tests:** `controller` und „Name #2“ in `tessera-rgb` regulär testen.
4. **P12v2-N3:** Anpassen der Ansicht nach einem Zug nachholen; Kommentar korrigieren.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Umsetzung gegen die verbliebenen und neuen
  Befunde abgewogen und dann gewichtet gemittelt (8.910).
- **Stark:**
  - Alle sieben Befunde aus Versuch 1 sind behoben und mit Tests belegt; die übernommenen Tests
    sind grün und nicht aufgeweicht.
  - `DeviceEdit` und `editor_monitors` sind saubere, ohne Fenster testbare Bausteine.
  - Das Seitenverhältnis der Effekte fügt sich in das Canvas-Modell von Phase 11 ein.
  - Clippy 1.97, rustfmt und alle Tests sind grün.
- **Warum nicht höher:**
  - P12v2-N2 trifft genau das Gerätepaar des Auftraggebers (zwei gleiche RAM-Riegel), wenn auch
    nur bei einer Reihenfolge des Ziehens.
  - Die Aliasnamen hängen am Platz.
  - Für die M1-Kette fehlt der reguläre Test auf der Seite von `tessera-rgb`.
- **Warum nicht niedriger:**
  - Kein neuer Befund berührt die Geometrie, die Laufzeit oder die Datenintegrität der Datei.
  - Alle drei sind eng begrenzt und sichtbar.
- **Ergebnis:** 8.9 liegt über der Schwelle von 8.5, also **BESTANDEN**.

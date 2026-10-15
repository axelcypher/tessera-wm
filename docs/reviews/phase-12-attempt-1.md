# Review Phase 12 – RGB-Canvas: räumliche Anordnung der Geräte (Versuch 1)
**Note: 8.5 / 10** — **BESTANDEN** (Schwelle 8.5, knapp)

## Zusammenfassung

Geprüft wurde das neue Feature „Device layout“: Der Auftraggeber soll seine RGB-Geräte räumlich zu
den Monitoren anordnen können, damit Effekte und Wallpaper über die Bildschirme hinaus weiterlaufen.
Sein Wunsch steht in `CLAUDE.md` unter „Vorgaben des Auftraggebers“. Geprüfter Stand ist `cab45d8`
auf `dev`, mit diesen Commits:

- `867429a`: Modell, Laufzeit und IPC.
  - `tessera_config::desktop_space` (`DesktopRect`, `nearest_point`);
  - `tessera_config::rgb_layout`: die LED-Geometrie, aus `tessera-rgb` verschoben;
  - `CanvasFrame`, `fx/src/rgb_frame.rs` und die IPC-Anfrage `rgb-preview`.
- `977e719`: der Editor (`settings/src/device_layout.rs`, `settings/src/ui/device_layout.rs`).
- `ce72214`: die Doku.
- `8f9aa2f`, `f2d1cd2`, `b074566`, `4a9978a`: Korrekturen.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-12-attempt-1-config.rs` und `review-tests/phase-12-attempt-1-settings.rs`.

**Ergebnis der Prüfung:**

- **Die Laufzeit ist sauber gebaut.**
  - Editor und FX-Dienst platzieren jede LED mit demselben Code (`rgb_layout`).
  - Spiegelung und Drehung sind in Desktop-Pixeln richtig. Mein Property-Test prüft 20 000 zufällige
    Fälle über alle Layouts, mit Spiegelung und negativen Koordinaten. Dabei liegt jede LED im
    gedrehten Rechteck, das der Editor zeichnet und für Treffer prüft.
  - LEDs außerhalb der Monitore nehmen den nächsten Punkt des nächsten Monitors, nie die leere
    Ecke der Bounding Box.
  - Ein Effekt läuft ohne Sprung über die Monitorgrenze. Beim Span-Wallpaper springt die Abtasthöhe
    nur dort, wo die Unterkanten der Monitore verschieden hoch liegen; das folgt aus der Regel
    „nächster Monitor“.
  - Die LED-Positionen werden nur neu berechnet, wenn sich Konfiguration, LED-Zahl oder Rahmen
    ändern (`RenderMap::sync` vergleicht Generationen). Pro Frame wird nichts neu berechnet.
- **Alte Konfigurationen** ohne `position` bekommen keinen Rahmen und laufen durch dieselben
  Funktionen.
  - Ohne Drehung ist das Ergebnis bitgleich.
  - Mit Drehung weicht es in 16 911 von 20 000 Fällen um höchstens 1,8·10⁻⁷ ab, also um
    Rundungsfehler. Praktisch ist das unerheblich, aber „exactly as it was“ stimmt nicht
    wörtlich (P12-N3).
- **Der Editor** hat alles, was der Auftrag nennt:
  - Monitore maßstabsgetreu, auch mit negativen Koordinaten und im Hochformat;
  - Ziehen, Eckgriffe und Drehgriff;
  - Einrasten mit Hilfslinien, Zoom und Verschieben der Ansicht;
  - die Liste der Geräte und ein Inspektor;
  - Default-Formen je Gerätetyp;
  - Undo pro Zug, Speichern über den Patch mit erhaltenen Kommentaren;
  - Live-Farben mit 1 Hz bei Fokus.
- **Last:** `rgb-preview` liefert etwa 50 KB pro Sekunde (128 × 64 × 3 Byte als Hex-Text). Ohne
  Fokus zeichnet die Oberfläche nicht neu.

**Neu gefunden habe ich zwei mittlere und fünf niedrige Befunde:**

- **P12-M1 (BESTÄTIGT, Test):** Die Liste „Found by OpenRGB“ hat zwei Fehler.
  - Sie zeigt konfigurierte OpenRGB-Geräte noch einmal an, wenn ihr Name nicht ihr `match`
    enthält. Das ist genau die Schreibweise der Doku-Beispiele.
  - Bei gleichnamigen Controllern ergibt das Ziehen von „… #2“ ein Gerät, das keinen Controller
    findet.
- **P12-M2 (BESTÄTIGT, Code):** Der Editor zeichnet die Monitore aus einem einmal geholten
  Daemon-Schnappschuss. Nach Umordnen oder Hotplug zeigt er die alte Anordnung; „Refresh“ fragt
  nur den FX-Dienst. `rgb.md` verspricht das Gegenteil.
- **P12-N1 bis N5:**
  - N1: Pfeiltasten und ein folgender Zug sind ein Undo-Schritt.
  - N2: Ein Zug über ein automatisches Neuladen hinweg schreibt an einen veralteten Index.
  - N3: Die Kompatibilitätsaussage zum Bitgleichstand stimmt nicht wörtlich.
  - N4: Effekte werden auf das Desktop-Rechteck gestreckt.
  - N5: Doku-Reste.

## Kriterien und Gewichte

Die Kriterien folgen den Phasen 5 (RGB-Laufzeit) und 6 (Editor). Dieses Feature verbindet beides,
deshalb ist die Korrektheit auf zwei Kriterien verteilt:

| Kriterium | Gewicht | Begründung des Gewichts |
|---|---|---|
| Korrektheit der Geometrie und Laufzeit | 25 % | Das legt fest, welche Farbe jede LED beim Auftraggeber bekommt. Dazu gehören Koordinaten, Drehung, Spiegelung, gedrehte Monitore, negative Koordinaten, DPI, Rahmen, Abtastung an Monitorgrenzen und die Kompatibilität alter Konfigurationen. |
| Korrektheit und Robustheit des Editors | 20 % | Der Editor schreibt die Konfiguration. Geprüft sind Datenintegrität (Undo/Redo, Speichern, Neuladen), Verhalten bei Monitor-Änderungen und die Generik über alle Backends. Zusammen mit dem ersten Kriterium wiegt die Korrektheit 45 % (Phasen 5 und 6: 35 %), weil es zwei Schichten sind. |
| Feature-Vollständigkeit und Bedienbarkeit | 15 % | Der Umfang ist durch den Wunsch des Auftraggebers klar umrissen; etwas weniger als die 20 % der Phasen 5 und 6. |
| Performance und geringe Last | 10 % | Ausdrücklich verlangt: keine Neuberechnung pro Frame, Last von `rgb-preview`, Neuzeichnen der Oberfläche. |
| Testqualität und Abdeckung | 10 % | Wie in den früheren Phasen, etwas weniger, weil die Logik gut vom UI getrennt ist. |
| Codequalität und Vorbereitung auf Phase 11 | 10 % | Das Koordinatenmodell soll den großen Wallpaper-Canvas tragen. |
| Dokumentation | 10 % | Wie in den früheren Phasen. |

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit der Geometrie und Laufzeit | 25 % | 8.9 | **Gut gelöst:** <ul><li>Ein Koordinatensystem für alles: physische Pixel des virtuellen Desktops, Ursprung am Hauptmonitor. Daemon, FX-Dienst und Einstellungen (winit) sind Per-Monitor-v2-DPI-aware.</li><li>Drehung im Uhrzeigersinn, die Spiegelung vor der Drehung, `circle` dreht sich auf dem Desktop als Ganzes. Mein Property-Test zeigt mit 20 000 Fällen: Alle LEDs liegen im gedrehten Rechteck.</li><li>`nearest_point` meidet die leeren Ecken der Bounding Box, `CanvasFrame::sample_point` hält das Ergebnis immer in `0..=1`, auch bei unsinnigen Rahmen (Test).</li><li>Ein Effekt deckt Monitore und Geräte ab und springt nicht. Das Span-Wallpaper wird als Ganzes abgetastet (`FULL_REGION`). Bei einem Wallpaper pro Monitor und bei `screen` wird nur `sample_monitor` abgetastet; das ist dokumentiert.</li><li>Hotplug: Der Rahmen kommt aus dem Plan, der sich mit den Monitoren ändert. `set_canvas_frame` erhöht `frame_gen` nur bei echter Änderung.</li><li>„Place“ lässt die LEDs von Linien, Ringen, Matrizen und Tastenlayouts auch gedreht dort, wo sie abtasten (Test).</li></ul> **Abzüge:** <ul><li>P12-N3: Gedrehte alte Geräte sind nur bis auf Rundungsfehler gleich.</li><li>P12-N4: Der 2:1-Effekt wird auf das Desktop-Rechteck gestreckt. Bei drei Monitoren mit Tastatur darunter werden Kreise etwa 1,8-mal so breit.</li><li>Dokumentierte Grenzen, ohne eigenen Befund: kein Anker am Monitor; im Mischbetrieb mit Effekt sehen alte Geräte nur noch den Teil des abgetasteten Monitors.</li></ul> |
| Korrektheit und Robustheit des Editors | 20 % | 7.8 | **Gut gelöst:** <ul><li>Ein Zug ist ein Undo-Schritt. Speichern über den bestehenden Patch erhält Kommentare (Test des Umsetzers). Die geschriebene Konfiguration ist gültig.</li><li>Gesperrte Geräte (Policy) lassen sich nicht ziehen; angehängte werden genannt.</li><li>Die Antwort von `rgb-preview` wird als fremde Eingabe behandelt: Bildgröße, Hex-Text, Matrix und Monitor-Rechtecke werden geprüft, ohne Panik (Test).</li><li>Fusion-2-Header und OpenRGB-Zonen lassen sich über „Duplicate for another zone“ einzeln platzieren. Bei OpenRGB wird dabei das `match` gesetzt.</li><li>HyperX bekommt eine aufrechte Form und zwei Punkte für die Zonen, Corsair, Roccat und QMK ihre eigenen Punkte.</li></ul> **Abzüge:** <ul><li>P12-M1: Die Liste der gefundenen Controller bietet konfigurierte Geräte erneut an; „… #2“ wird zu einem Gerät ohne Controller.</li><li>P12-M2: Nach Umordnen oder Hotplug zeigt der Editor veraltete Monitore.</li><li>P12-N1: Pfeiltasten und ein folgender Zug sind ein Undo-Schritt.</li><li>P12-N2: Ein Zug über ein automatisches Neuladen kann ein anderes Gerät ersetzen (Modelltest).</li></ul> |
| Feature-Vollständigkeit und Bedienbarkeit | 15 % | 8.7 | **Vorhanden ist alles, was der Auftrag nennt:** <ul><li>Monitore maßstabsgetreu mit Nummer, Name, „primary“ und „sampled“;</li><li>Ziehen, Eckgriffe (Shift hält die Proportionen) und Drehgriff mit 15°-Raster;</li><li>Einrasten an Kanten und Mitten mit Hilfslinien, Raster, Alt zum freien Platzieren;</li><li>Ctrl+Mausrad zoomt, Ziehen verschiebt die Ansicht, „Fit“, Pfeiltasten;</li><li>Liste platzierter und unplatzierter Geräte, OpenRGB-Controller aufs Canvas ziehen, „Place“;</li><li>Inspektor mit Position, Größe, Drehung, Spiegelung, Form, Spalten, Reihenfolge, Controller und Zone;</li><li>Default-Formen relativ zur Monitorhöhe, Undo/Redo und Live-Farben.</li></ul> **Fehlt oder begrenzt:** <ul><li>Kein Monitor-Anker.</li><li>Bei einem Wallpaper pro Monitor nur der abgetastete Monitor; das löst Phase 11.</li><li>Zonennamen von Hand.</li><li>Automatisch hinzugefügte OpenRGB-Controller leuchten, sind aber nicht auf dem Canvas gezeichnet.</li><li>Bei gemischter DPI zeigt der Editor Pixel- statt physischer Größe.</li></ul> |
| Performance und geringe Last | 10 % | 9.0 | <ul><li>LED-Positionen: nur bei Änderung neu berechnet. Pro Frame laufen nur Vergleiche von Generationen; der Rahmen wird pro Plan verglichen.</li><li>`rgb-preview`: etwa 50 KB JSON, höchstens einmal pro Sekunde und nur bei offenem Tab und Fokus, sonst alle 5 s. Höchstens eine Anfrage ist unterwegs (`rgb_pending`).</li><li>Die Oberfläche zeichnet ohne Fokus nicht neu. Die Textur wird nur bei einer neuen Antwort neu geladen.</li><li>Span mit Desktop-Geräten: Der Proxy wird nicht größer, eher kleiner. Für die Anordnung aus den Tests (1920 × 1080, 2560 × 1440 und Hochformat, Bounding Box 5920 × 2560) sind es 148 × 64 statt 296 × 128 (`proxy_size`).</li></ul> **Kleinigkeiten:** <ul><li>Der Renderer kopiert das Canvas-Bild (98 KB) jede Sekunde in die Telemetrie, auch wenn kein Editor offen ist.</li><li>Ohne FX-Dienst zählt der Editor die Monitore alle 5 s selbst auf.</li></ul> |
| Testqualität und Abdeckung | 10 % | 8.2 | **Vorhanden:** <ul><li>20 Tests der Geometrie, 5 zu `desktop_space`, 5 zu `rgb_frame` und 2 zum Dienst (Rahmen im Plan, `rgb-preview`).</li><li>1 Manager-Test (Neuberechnung beim Rahmenwechsel) und 2 zur Validierung.</li><li>13 zur Editor-Logik, darunter Undo mit Kommentaren und Gültigkeit der geschriebenen Konfiguration.</li><li>Keiner der neuen Tests spricht echte Pipes an (`Fetched::fetch` und `ipc::rgb_preview` werden in keinem Test aufgerufen).</li></ul> **Lücken:** <ul><li>`openrgb_controllers_and_zones_are_placed_one_by_one` (`device_layout.rs:919-921`) nimmt für zwei RAM-Riegel denselben Namen an. `tessera-rgb` nennt den zweiten aber „… #2“, so verdeckt der Test P12-M1.</li><li>Kein Test für Geräte, deren Name nicht ihr `match` enthält.</li><li>Keine Tests der Bedienfolgen (Pfeiltasten und Zug, Neuladen während eines Zugs).</li><li>Kein Vergleich mit der alten Abbildung und kein Property-Test der Geometrie.</li></ul> |
| Codequalität und Vorbereitung auf Phase 11 | 10 % | 8.8 | <ul><li>Die Logik ist vom UI getrennt (`device_layout` ohne egui). Die Geometrie liegt einmal in `tessera-config`, die Re-Exporte in `rgb::mapping` sind schlank.</li><li>`CanvasFrame` (`area`, `legacy`, `visible`) ist allgemein und als JSON stabil.</li><li>Clippy 1.97 und rustfmt sind sauber, ohne `unwrap`.</li><li>Für Phase 11 ist das Modell gut vorbereitet (siehe unten).</li></ul> **Kleinigkeiten:** <ul><li>`found_controllers` errät die Zuordnung über Namen (Ursache von M1).</li><li>`monitors()` bevorzugt einen veralteten Schnappschuss (M2).</li><li>`Drag` hält Index und Tabelle (N2).</li><li>`Shows::Span` hängt an `SurfaceKey::Span`.</li></ul> |
| Dokumentation | 10 % | 8.5 | **Gründlich:** <ul><li>`rgb.md` erklärt das Koordinatensystem mit Skizze, das Verhalten je Quelle, den Mischbetrieb und den fehlenden Anker.</li><li>`settings.md` beschreibt den Editor vollständig.</li><li>`ipc.md` beschreibt `rgb-preview`; dazu `effects.md`, `configuration.md` und das CHANGELOG.</li><li>Zahlen wie 1 Hz/5 s, ±100000 und 1–10000 stimmen mit dem Code überein.</li></ul> **Abzüge:** <ul><li>`rgb.md:109-111`: „the device layout shows where they are now“ stimmt bei laufendem Daemon nicht (M2).</li><li>`settings.md:233-234`: „every value is one undo step“ stimmt nicht ganz (N1).</li><li>`settings.md:195`: „real size“, obwohl Pixelgröße gezeigt wird.</li><li>`effects.md:21`: `aspect` bleibt 2, obwohl die Fläche anders proportioniert ist (N4).</li><li>Der Kommentar von `found_controllers` („holds before and after“) stimmt nicht (M1).</li></ul> |

**Rechnung:** 0.25·8.9 + 0.20·7.8 + 0.15·8.7 + 0.10·9.0 + 0.10·8.2 + 0.10·8.8 + 0.10·8.5
= 2.225 + 1.560 + 1.305 + 0.900 + 0.820 + 0.880 + 0.850 = **8.540 ≈ 8.5**

## Status früherer Befunde

Das ist der erste Versuch dieser Phase; eigene frühere Befunde gibt es nicht. Zwei offene Punkte
anderer Phasen berührt das Feature:

| Befund | Status | Beleg |
|---|---|---|
| P5v2-N10: grafischer Layout-Editor fehlt (`README.md`, Phase 5) | **erledigt** durch dieses Feature (Philips Hue bleibt außen vor) | `settings/src/ui/device_layout.rs`; `rgb.md:23-27` ersetzt „there is no graphical layout editor“. |
| P5v4-N2: Geräte-Register erkennt Besitzer am Namen, doppelte Namen | **unverändert**, aber vom Editor nicht verschärft | `unique_name` (`device_layout.rs:337-345`) vergibt für neue Geräte und Duplikate immer eindeutige Namen. |

## Ausgeführte Prüfungen

- **Arbeitskopie:** eigener Worktree, `git merge --ff-only dev` auf `cab45d8`. Am Ende wurde
  `cargo clean` ausgeführt.
- **Formatierung:** `cargo fmt --all -- --check` ist sauber.
- **Clippy:** `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings` ist sauber.
- **Tests (Windows 11, Debug), alle grün:**
  - `tessera-config`: 232 Unit-Tests, dazu 4 + 6 + 13 + 19 (3 ignoriert) + 4 + 19 + 3 + 26
    Integrationstests;
  - `tessera-rgb`: 180 (2 ignoriert);
  - `tessera-fx`: 190 + 10 + 19 + 11;
  - `tessera-ipc`: 21 + 5;
  - `tessera-cli`: 22 + 16 + 5 + 4;
  - `tessera-settings`: 173 Unit-Tests (mit `--skip not_running_is_detected_quickly --skip
    jobs_produce_events_and_wake_the_ui --skip dropping_the_worker_completes_the_save_in_progress`),
    dazu 7 + 23 + 18 + 3 + 4.
- **Sicherheit der Testläufe:**
  - Vorher habe ich geprüft, dass die RGB-Tests nur Mocks und simulierte HID-Busse verwenden. Alle
    USB-Backends setzen `timing.hid_bus`, OpenRGB läuft gegen lokale Mock-Server, die übrigen Tests
    schalten `openrgb` ab. Die Tests der IPC nutzen eigene Pipe-Namen (`wintest-…`), die
    Daemon-Tests der CLI sind `#[cfg(unix)]`.
  - Die installierten Tessera-Prozesse und ihre Pipes habe ich nicht berührt. An Geräte gingen
    keine Daten.
- **Eigene Tests**, zum Lauf vorübergehend eingehängt und danach wieder entfernt:
  - **Teil A** als `crates/config/tests/review_p12a1.rs`, 6 Tests:
    - `ok_unrotated_canvas_positions_are_unchanged`;
    - `ok_desktop_leds_stay_inside_the_turned_rectangle` (20 000 Fälle);
    - `ok_mirroring_and_full_turns`;
    - `ok_strips_across_two_monitors`;
    - `ok_degenerate_frames_stay_on_the_canvas`;
    - **rot:** `bug_rotated_canvas_positions_are_bit_identical_to_the_old_mapping` (P12-N3: 16 911
      von 20 000 abweichend, höchstens 1,79·10⁻⁷).
  - **Teil B** als `crates/settings/tests/review_p12a1.rs`, 7 Tests:
    - `ok_place_keeps_the_leds_where_they_sample`;
    - `ok_live_data_tolerates_odd_answers`;
    - `ok_default_shapes_for_the_owners_devices`;
    - **rot:** `bug_a_configured_openrgb_device_is_not_offered_as_found` (P12-M1: angeboten werden
      `["Keyboard", "Front fans"]`);
    - **rot:** `bug_identical_controllers_found_by_openrgb_get_a_match_that_binds` (P12-M1:
      „G.Skill Trident Z Neo #2“ ohne `match`);
    - **rot:** `bug_nudging_then_dragging_is_two_undo_steps` (P12-N1);
    - **rot:** `bug_a_drag_across_an_automatic_reload_replaces_another_device` (P12-N2: Ergebnis
      `["Lamp", "Mouse", "Mouse"]`).
- **Monitore, nur lesend** (EnumDisplayMonitors mit Per-Monitor-v2): Zur Zeit des Reviews meldet
  Windows nur einen Platzhalter „WinDisc“ mit 1920 × 1080 bei 96 dpi; vermutlich ist kein
  physischer Monitor angeschlossen oder die Sitzung ist entfernt. Die echte Anordnung des
  Auftraggebers ließ sich daher nicht ansehen.
- **Code-Lektüre:**
  - vollständig: `desktop_space.rs`, `rgb_layout.rs`, `rgb_frame.rs`, `settings/src/device_layout.rs`
    und `settings/src/ui/device_layout.rs`;
  - die Diffs aller Commits in `fx/service.rs`, `win/render.rs`, `rgb/manager.rs`, `validate.rs`,
    `fx.rs`, `ipc` und `settings` (`ui/mod.rs`, `worker.rs`, `backend/ipc.rs`);
  - die Zuordnung der OpenRGB-Controller (`openrgb/mod.rs`, `bind`, `derive`), die Fusion-2-Zonen
    (`spec.rs`, `fusion2.rs`), die HID-Geometrie (`hid.rs`, `hyperx.rs`);
  - der Undo-Mechanismus (`document.rs`) und das automatische Neuladen (`ui/mod.rs`);
  - die Doku-Diffs.
- **Nicht durchgeführt:** GUI-Lauf (keine selbst gebauten Programme auf diesem Rechner), Clippy für
  `x86_64-pc-windows-gnu`, Release-Build und echte Hardware.

## Stärken

- **Eine Geometrie für Editor und Dienst:** `rgb_layout` liegt in `tessera-config`. Der Editor
  zeichnet LEDs und Live-Farben mit genau dem Code, mit dem der FX-Dienst abtastet, auch mit
  derselben bilinearen Filterung (`CanvasImage::sample`). Abweichungen zwischen Vorschau und
  Wirklichkeit gibt es nur, solange etwas ungespeichert ist; das ist dokumentiert.
- **Das Rahmenmodell ist durchdacht:**
  - `area` ist der Desktop-Ausschnitt des Bildes.
  - `legacy` ist das Ziel der alten Koordinaten.
  - `visible` sind die Flächen, die wirklich ein Bild zeigen.
  - Damit sind Effekt, Span und Einzelmonitor drei Fälle derselben Funktion. Ohne `position` gibt
    es keinen Rahmen, und alte Konfigurationen laufen durch denselben Pfad wie vorher.
- **Last bedacht:** Die Positionen hängen an Generationen. `rgb-preview` läuft nur bei sichtbarem
  Tab und Fokus. Der Span-Proxy wird mit Desktop-Geräten sogar kleiner.
- **Editor-Logik ohne Fenster testbar:** Ansicht, Treffer, Einrasten, Größe, Drehung, Tabellen und
  Live-Daten sind reine Funktionen. Die Rundung auf ganze Pixel und Zehntelgrad hält die Datei
  lesbar.

## Vorbereitung auf Phase 11 (großer Wallpaper-Canvas)

- **Gut vorbereitet:**
  - `desktop_space` nennt den Wallpaper-Canvas schon als zweiten Nutzer. `DesktopRect` mit
    `to_unit`/`from_unit` bildet beliebige Desktop-Rechtecke auf Bildkoordinaten ab.
  - Die RGB-Abtastung liest das **gerenderte** Bild, nicht die Quelle. Wie Phase 11 das Bild auf den
    Canvas legt (Fit, Fill, Verschiebung), ist daher für die LEDs gleichgültig.
  - Physische Pixel sind auch für Wallpaper-Fenster der richtige Raum.
- **Anzupassen:**
  - `Service::shows` und `wallpaper_sample` erkennen den Fall „ganzer Desktop“ nur an
    `SurfaceKey::Span`.
  - Rendert Phase 11 pro Monitor ein eigenes Fenster mit seinem Ausschnitt, fällt die RGB-Abtastung
    auf `Shows::Monitor` zurück, also nur auf `sample_monitor`. Sie braucht dann einen Proxy über
    den ganzen Canvas mit `area` = Desktop-Rechteck des Canvas.
  - Der fehlende Monitor-Anker trifft Phase 11 genauso; eine gemeinsame Lösung liegt nahe.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel

**P12-M1 – Die Liste „Found by OpenRGB“ bietet konfigurierte Geräte erneut an und macht aus „… #2“ ein Gerät ohne Controller** — BESTÄTIGT (`bug_a_configured_openrgb_device_is_not_offered_as_found`, `bug_identical_controllers_found_by_openrgb_get_a_match_that_binds`)
- **Fundstellen:**
  - `crates/settings/src/device_layout.rs:306-335` (`found_controllers`): Es geht über **alle**
    OpenRGB-Einträge von `rgb-preview`, auch über die konfigurierten. Diese meldet der FX-Dienst
    unter ihrem eigenen Namen (`crates/rgb/src/openrgb/mod.rs:242-248, 278`). Ein Eintrag gilt nur
    als vergeben, wenn **sein Name** ein `match` enthält.
  - `crates/rgb/src/openrgb/mod.rs:286-290`: Gleichnamige, automatisch hinzugefügte Controller
    heißen „Name“, „Name #2“, „Name #3“.
  - `device_layout.rs:690-704` (`new_device`): Der Name wird zum `match`, wenn kein Gerät so heißt.
- **Szenario 1, Doku-Schreibweise:**
  - `name = "Keyboard"`, `match = "huntsman"` und `name = "Front fans"`, `match = "motherboard"`,
    `zone = …` (`rgb.md:379-396`).
  - Beide stehen unter „Not placed yet“ zweimal: als gestricheltes Gerät der Datei und als
    „Found by OpenRGB and added automatically“.
  - Wer den zweiten Eintrag zieht, bekommt `name = "Keyboard 2"`, `match = "Keyboard"`. Das findet
    keinen Controller. Enthält ein anderer Controller zufällig „keyboard“, bindet es diesen.
- **Szenario 2, gleichnamige RAM-Riegel (die G.Skill Trident Z Neo des Auftraggebers), noch nicht
  konfiguriert:**
  - Angeboten werden „G.Skill Trident Z Neo“ und „G.Skill Trident Z Neo #2“.
  - Wird „… #2“ zuerst gezogen, entsteht `name = "G.Skill Trident Z Neo #2"` ohne `match`. Nach dem
    Speichern meldet das Gerät „no controller … matches "g.skill trident z neo #2"“.
  - Der Riegel bleibt automatisch hinzugefügt, also unplatziert. Der Kommentar „This holds before and
    after the FX service applied a newly placed device“ (`:303-304`) stimmt nicht.
- **Folge:**
  - Genau der verlangte Fall „OpenRGB mit mehreren gleichnamigen Controllern“ und die
    dokumentierte Schreibweise führen zu doppelten Einträgen und zu Geräten, die nichts binden.
  - Lässt sich reparieren (Feld „Controller“), ist aber verwirrend. Der Test des Umsetzers
    (`device_layout.rs:919-921`) nimmt gleiche Namen für beide Riegel an und verdeckt das.
- **Fix:**
  - Konfigurierte Geräte ausschließen. Am sichersten liefert `rgb-preview` pro Eintrag die Art
    (`configured`/`auto`) und den Namen des gebundenen Controllers.
  - Für automatisch hinzugefügte Einträge den echten Controller-Namen übergeben (ohne „ #n“) und
    `new_device` daraus Name und `match` bilden lassen.
  - Meine Tests übernehmen und den vorhandenen Test auf die echten Namen umstellen.

**P12-M2 – Nach Umordnen oder Hotplug zeigt der Editor die alten Monitore** — BESTÄTIGT (Code)
- **Fundstellen:**
  - `crates/settings/src/ui/device_layout.rs:142-162` (`monitors`): Der Daemon-Schnappschuss hat
    Vorrang vor den Monitoren, die `rgb-preview` jede Sekunde frisch liefert.
  - `crates/settings/src/ui/mod.rs:966-970`: Der Schnappschuss wird beim Betreten der Seite nur
    geholt, wenn noch keiner da ist. Erneuert wird er sonst nur auf den Seiten Monitors und Rules
    (`ui/monitors.rs:42`, `ui/rules_page.rs:317`).
  - `ui/device_layout.rs:276-280`: „Refresh“ fragt nur den FX-Dienst.
- **Folge:**
  - Ordnet der Auftraggeber die Monitore in Windows um, wechselt den Hauptmonitor oder schaltet
    einen Monitor ab, während die Einstellungen offen sind, zeichnet der Editor die alten Umrisse.
  - Das frische Canvas-Bild liegt dann am neuen `frame.area` neben den alten Umrissen. Wer danach
    Geräte an den Umrissen ausrichtet, setzt sie auf falsche Desktop-Koordinaten.
  - `rgb.md:109-111` empfiehlt nach dem Umordnen genau diesen Weg: „the devices need to be moved too
    (the device layout shows where they are now)“.
  - Mittel, weil es das Verhalten bei Monitor-Änderungen betrifft und still falsch ist. Ein Ausweg
    besteht: Seite Monitors → Refresh, oder die Einstellungen neu öffnen.
- **Fix:**
  - Die Monitore von `rgb-preview` bevorzugen; sie stammen ohnehin aus der Daemon-Reihenfolge.
  - Oder den Schnappschuss bei „Refresh“ und bei jeder neuen Antwort mit abweichenden Monitoren
    neu holen. Ändern sich die Monitore, die Ansicht anpassen („Fit“).

### Niedrig

**P12-N1 – Pfeiltasten und ein folgender Zug desselben Geräts sind ein Undo-Schritt** — BESTÄTIGT (`bug_nudging_then_dragging_is_two_undo_steps`)
- **Fundstellen:**
  - `crates/settings/src/ui/device_layout.rs:594-622`: Pfeiltasten setzen `rgb.devices[i]` ohne
    `end_edit`.
  - Der Zug setzt denselben Pfad (`:516`).
  - `crates/settings/src/document.rs:490-499`: Gleicher Pfad heißt gleicher Schritt.
- **Folge:** Nach zwei Pfeiltasten und einem Zug nimmt ein Undo beides zurück.
  `settings.md:233-234` verspricht „every drag … is one undo step“.
- **Fix:** In `start_drag` (oder bei `drag_started`) `end_edit` aufrufen. Dasselbe gilt vor Klicks im
  Inspektor, die die ganze Tabelle setzen (Drehung).

**P12-N2 – Ein Zug über ein automatisches Neuladen hinweg schreibt an einen veralteten Index** — VERMUTET (Ablauf aus dem Code; Modelltest `bug_a_drag_across_an_automatic_reload_replaces_another_device`)
- **Fundstellen:**
  - `crates/settings/src/ui/device_layout.rs:43-54, 478-517`: `Drag` hält `index` und `table` vom
    Beginn des Zugs und schreibt bei jeder Bewegung `rgb.devices[index]`.
  - `crates/settings/src/ui/mod.rs:495-507`: Ist das Dokument sauber, wird eine fremde Änderung
    automatisch geladen; `ed.drag` bleibt dabei bestehen.
- **Szenario:**
  1. Ein Gerät wird gezogen und, etwa durch Einrasten, genau an den Startpunkt zurückgeführt. Das
     Dokument ist dann sauber.
  2. Ein anderes Programm fügt ein Gerät vorne ein; die Einstellungen laden es automatisch.
  3. Die nächste Bewegung schreibt die alte Tabelle an den alten Index. Im Modell wird
     `["Lamp", "Strip", "Mouse"]` zu `["Lamp", "Mouse", "Mouse"]`; Undo stellt es wieder her.
- **Fix:** Beim Neuladen `ed.drag` beenden, oder in `drag_to` prüfen, dass `rgb.devices[index]` noch
  die Starttabelle ist.

**P12-N3 – Gedrehte Geräte mit Canvas-Koordinaten sind nicht bitgleich wie vorher** — BESTÄTIGT (`bug_rotated_canvas_positions_are_bit_identical_to_the_old_mapping`)
- **Fundstellen:**
  - `crates/config/src/rgb_layout.rs:429-437`: `rotate` addiert und subtrahiert jetzt den
    Mittelpunkt über `rotate_point` (`desktop_space.rs:174-181`). Das alte `rotate` rechnete direkt
    mit Differenzen.
  - `crates/fx/src/rgb_frame.rs:15-17`: „everything stays exactly as it was“.
- **Folge:**
  - 16 911 von 20 000 gedrehten Platzierungen weichen um höchstens 1,79·10⁻⁷ ab, also um
    Rundungsfehler und weit unter einem Canvas-Pixel. Sichtbar ist das nicht.
  - Ungedrehte Platzierungen und `circle` sind bitgleich.
- **Fix:** Die alte Rechnung für Canvas-Koordinaten wiederherstellen oder die Aussage auf
  „bis auf Rundung“ ändern.

**P12-N4 – Effekte werden auf das Desktop-Rechteck gestreckt** — BESTÄTIGT (Code)
- **Fundstellen:**
  - `crates/fx/src/rgb_frame.rs:55-64`: `area` ist die Bounding Box aus Monitoren und Geräten mit
    beliebigem Seitenverhältnis.
  - Der Effekt rendert weiter 128 × 64 mit `aspect = 2` (`effects.md:21`).
- **Folge:**
  - Drei 1920er-Monitore nebeneinander und eine Tastatur darunter ergeben etwa 5760 × 1600, also
    3,6:1. Ein runder Effekt wird auf dem Desktop etwa 1,8-mal so breit wie hoch.
  - `effects.md:14-21` nennt die neue Fläche, aber nicht die Streckung.
- **Fix:** Den Effekt mit dem Seitenverhältnis von `area` rendern (z. B. 128 × ⌈128/aspect⌉) und
  `aspect` entsprechend setzen, oder die Streckung dokumentieren.

**P12-N5 – Doku-Reste** — BESTÄTIGT
- `docs/settings.md:195`: „every monitor in its real size“. Gezeigt wird die Pixelgröße; bei
  gemischter DPI ist ein 4K-Monitor doppelt so groß wie ein gleich großer 1080p-Monitor.
  `rgb.md:66-67` und `desktop_space.rs:12-15` sagen das richtig.
- `crates/settings/src/device_layout.rs:300-304`: Die Kommentare „two identical RAM sticks have the
  same name“ und „This holds before and after …“ sind falsch (P12-M1).
- Ohne Abzug: `ipc.md` nennt nicht, dass `image` bei `source = "screen"` ein 128 × 64 kleines Bild
  des Bildschirms ist. Das ist für Prozesse desselben Benutzers keine neue Preisgabe; ein Hinweis
  wäre trotzdem ehrlich.

**Hinweise ohne Abzug:**
- „Place“ eines `circle` mit Drehung auf einem nicht quadratischen Rechteck ändert die LED-Lage. Auf
  dem Canvas verschiebt die Drehung die erste LED, auf dem Desktop dreht sich die Ellipse. Selten.
- `Job::RgbPreview` läuft auf dem IPC-Thread der Einstellungen. Hängt der FX-Dienst, blockiert jede
  Anfrage den Thread bis zu 7 s (`DEFAULT_IO_TIMEOUT`); Status-Ping und Befehle warten dann.
  Gespeichert wird auf einem eigenen Thread, das ist also nicht betroffen.
- Automatisch hinzugefügte OpenRGB-Controller leuchten als Zeilen auf dem abgetasteten Monitor,
  der Editor zeichnet sie aber nicht. Ein gestricheltes Rechteck wie bei den alten Geräten wäre
  ehrlicher.

## Nur am echten System prüfbar

- **Bedienung unter Windows:**
  - Ziehen aus der Liste (Drop am Zeiger), Alt, Ctrl+Mausrad, mittlere Maustaste, Pfeiltasten;
  - Lesbarkeit von Beschriftungen und Griffen bei 100 %, 150 % und 200 % Skalierung.
- **Live-Farben mit dem echten FX-Dienst:**
  - Verzögerung und Übereinstimmung der Vorschau mit den Geräten;
  - Span-Abtastung über `FULL_REGION` auf der GPU.
- **Die echte Monitoranordnung des Auftraggebers:** gemischte DPI, Hochformat, Monitor links vom
  Hauptmonitor, Hotplug und Wechsel des Hauptmonitors (M2). Zur Zeit des Reviews meldete Windows
  nur einen Platzhalter-Monitor.
- **Echte Geräte:** Stimmen Lage und Reihenfolge der LEDs nach dem Platzieren?
  - GMMK V2 96 mit `layout_file`, Kone Aimo 16K, H115i Platinum (Pumpe und Lüfter);
  - QuadCast S (obere und untere Zone), Fusion-2-Header (`D_LED1`, `LED…`), WLED;
  - OpenRGB-Namen von RAM und RTX 2070 SUPER (betrifft M1).
- **Last von `tessera-fx`** mit offenem Editor (CPU, Pipe-Durchsatz). Erwartet wird wenig, gemessen
  habe ich es nicht.

## Was für eine höhere Note nötig wäre

1. **M1:** Konfigurierte Geräte nicht als „found“ anbieten. Für automatisch hinzugefügte Controller
   den echten Controller-Namen übergeben und daraus `match` bilden. Meine zwei Tests übernehmen und
   den vorhandenen Test auf die echten Namen („#2“) umstellen.
2. **M2:** Die Monitore aus `rgb-preview` nehmen, oder den Schnappschuss bei „Refresh“ und bei
   geänderten Monitoren neu holen. Dazu ein Test, dass der Editor die Monitore der letzten Antwort
   zeigt.
3. **N1, N2:** Den Undo-Schritt zu Beginn eines Zugs beenden und einen Zug beim Neuladen
   abbrechen; meine Tests übernehmen.
4. **N3, N4:** Die Rundung angleichen oder die Aussage korrigieren; Effekte im Seitenverhältnis der
   Fläche rendern oder die Streckung dokumentieren.
5. **Doku (N5)** und, als Vorbereitung auf Phase 11, der Fall „ganzer Canvas, aber Fenster pro
   Monitor“ in `Service::shows`.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Stärke der Umsetzung gegen die bestätigten
  Fehler abgewogen und dann gewichtet gemittelt (8.540).
- **Stark:**
  - Die Laufzeit ist korrekt und sparsam. Geometrie, Rahmen und Abtastung sind gemeinsamer Code
    von Dienst und Editor. Mein Property-Test findet keine LED außerhalb ihres Rechtecks.
  - Alte Konfigurationen bleiben bis auf Rundung gleich.
  - Der Editor deckt den ganzen Auftrag ab, mit Undo pro Zug und erhaltenen Kommentaren.
  - Clippy, rustfmt und alle Tests sind grün; kein neuer Test berührt echte Pipes.
- **Warum nicht höher:**
  - Zwei mittlere Befunde treffen genau die verlangten Prüfpunkte: gleichnamige
    OpenRGB-Controller (M1) und Monitor-Änderungen (M2).
  - Beide sind im Code der Einstellungen, nicht in der Laufzeit, aber sie führen zu falsch
    platzierten oder nicht bindenden Geräten.
  - Der vorhandene Test zu M1 bildet die echten Namen nicht ab.
- **Warum nicht niedriger:**
  - Kein Befund berührt Hardware oder die laufende Ausgabe an die Geräte.
  - Beide mittleren Befunde sind sichtbar und mit wenigen Zeilen behebbar; es gibt einen Ausweg.
  - Die niedrigen Befunde sind eng begrenzt oder kosmetisch.
- **Ergebnis:** Der gewichtete Mittelwert ist 8.5 und liegt auf der Schwelle von 8.5, also
  **BESTANDEN**, knapp. M1 und M2 sollten vor der Übernahme in den Release-Kanal behoben werden.

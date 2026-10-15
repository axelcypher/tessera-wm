# Review Phase 5 – Animierte Wallpaper und RGB (Versuch 3, Nachtrag)
**Note: 8.2 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Dieser Nachtrag prüft den Code, der nach dem bestandenen Versuch 2 in `rgb`, `fx`, `config`,
`cli` und `firmware` hinzukam und den bisher kein Reviewer gesehen hat (Befund M6 aus
`phase-7-attempt-1.md`). Geprüft wurde der Stand `c429a8f` (Branch
`claude/windows-window-manager-multimonitor-c4z0gh`). Im Umfang sind:

- **QMK über Raw HID** (`e8d4b1e`, `3fcf89d`): `crates/rgb/src/qmk.rs` mit Tessera- und
  SignalRGB-Protokoll, der Parser für `layout_file` und `firmware/qmk/tessera_rgb.{c,h}`;
- **HID-Schicht** (`e03af4c`): `hid.rs` und `hid_windows.rs` (SetupAPI, Overlapped-I/O,
  Feature-Reports, Auswahl der Schnittstelle, USB-Liste);
- **Roccat Kone Aimo** (`roccat.rs`) und **Corsair Hydro Platinum** (`corsair.rs`, CRC-8, Erkennung
  nicht unterstützter Modelle);
- **`tesserac fx usb-devices`** (`94922bf`, `crates/cli/src/usb.rs`) und die Doku (`879a3d4`);
- **Wallpaper-Szenen mit Parallax-Ebenen** (`4d60358`, `753600b`, `bd09aa5`, `923294f`,
  `65f8fb6`): `config/src/parallax.rs`, Validierung, `fx/src/layers.rs`, Composite-Shader,
  Tick- und Leerlauflogik in `win/render.rs`.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in `review-tests/phase-5-attempt-3.rs`.

**Was gut gelungen ist:**

- **Protokolle stimmen mit den öffentlichen Quellen überein.** Ich habe sie gegen den Quelltext
  geprüft:
  - SignalRGB-Modul (`SRGBmods/QMK_Community_Module`, `signalrgb.c/.h`): Befehle `0x22`–`0x27`,
    Version 1.0.6, höchstens 9 LEDs pro Paket, Bereichsprüfung, Moduswechsel ohne EEPROM,
    Rückkehr über `reload_from_eeprom`, kein Timeout. Mit VIA hängt das Modul an `via_command_kb`.
  - liquidctl `hydro_platinum.py`: Präfix `3F`, Sequenz 1–31, CRC-8 (Poly 0x07, Init 0) über
    die Bytes 1–62, BGR mit 20 LEDs pro Befehl 4/5/6, die drei LED-Setup-Tabellen
    byte-genau, alle zwölf Produkt-IDs mit Lüfter-LEDs.
  - OpenRGB `RoccatKoneAimoController`: `0E 06 01 01 00 FF` und `0D 2E` + 11 × 4 Byte.
  - Die Asetek- und CoolIT-IDs stimmen mit liquidctl und OpenCorsairLink überein.
- **Windows-HID-Code ist sauber.** Überlappte Lese- und Schreibvorgänge haben Timeouts. Bei einem
  Timeout wird abgebrochen und auf das Ende gewartet; erst danach werden Puffer und `OVERLAPPED`
  freigegeben. Handles und Gerätelisten werden per RAII geschlossen, und die Puffer der
  SetupAPI sind richtig ausgerichtet und bemessen. Clippy ist auf Linux und
  `x86_64-pc-windows-gnu` sauber.
- **Simulierte Geräte für alle drei Backends**, auch für Fehlerpfade: Kühler ohne Antwort oder
  mit falscher CRC, eine Maus in Benutzung, fehlgeschlagene Reports, Tastaturen ohne Modul.
- **Szenen:** Renderer und Vorschau der Einstellungen teilen sich die Parallax-Mathematik.
  `plan_tick` ist eine reine Funktion, und ruhende Ebenen über einem statischen Hintergrund
  erzeugen keine GPU-Arbeit. Mein Property-Test mit 20 000 Fällen bestätigt, dass eine Ebene mit
  `scale = 1` bei jeder gültigen Stärke, Tiefe, Bild- und Flächengröße die Fläche immer
  vollständig bedeckt.

**Was neu gefunden wurde:** zwei mittlere und sieben niedrige Befunde.

- **P5v3-M1 (BESTÄTIGT):** Bekommt eine QMK-Tastatur mit Tessera-Modul unveränderte Frames,
  verschiebt jeder dieser Frames den Keepalive. Das passiert bei einem ruhenden Bildschirm mit
  `source = "screen"`, bei einem statischen Effekt und bei pausierter Quelle, wenn fx zweimal pro
  Sekunde denselben Frame schickt. Die Tastatur bekommt dann gar keinen Report mehr. Ihre Firmware
  holt sich die LEDs nach 2,5 s zurück.
- **P5v3-M2 (Aussage widerlegt):** Die Begründung, warum die CoolIT-Kühler (`1b1c:0c04`, darunter
  H110i und H110i GT) nicht unterstützt werden, ist falsch. Laut Doku und Fehlermeldung sind ihre
  Lichtbefehle „nicht öffentlich dokumentiert“. OpenCorsairLink, aus dem die IDs stammen,
  implementiert sie aber. Die AIO des Auftraggebers ist sehr wahrscheinlich eines dieser Modelle.
- **Niedrig:**
  - Zwei Geräte desselben USB-Backends treiben dasselbe Gerät (BESTÄTIGT).
  - Das Firmware-Modul ignoriert `RGB_MATRIX_MAXIMUM_BRIGHTNESS`.
  - Roccat liest anders als OpenRGB und Swarm keinen Status-Report.
  - Die Glättung kommt bei extremen, aber gültigen Werten nie zur Ruhe (BESTÄTIGT).
  - Szenen überdecken Pakete gleichen Namens ohne Warnung.
  - Kleine Ungenauigkeiten in der Doku.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.0 | **Gut gelöst:** Alle drei Protokolle sind byte-genau gegen ihre Quellen geprüft (SignalRGB-Modul, liquidctl, OpenRGB). Die HID-I/O kann den Worker nicht blockieren: Lesen und Schreiben haben Timeouts, und `join` beim Beenden ist zeitlich begrenzt. Nicht unterstützte Kühler werden mit Namen gemeldet. Der Handshake verträgt VIA-Echos (`0xFF`, eigener Test), und der `layout_file`-Parser liest in 2 000 Zufallsdateien mit Kommentaren, Kommas und Fallen in Strings exakt. Die Freigabe beim Beenden ist sicher: Tessera-Modul `E3`, SignalRGB `26`, Roccat `m = 0`, Corsair Schwarz. **Abzüge:** <ul><li>M1: QMK-Keepalive bei unveränderten Frames, bestätigt.</li><li>N1: zwei Worker auf einem Gerät, bestätigt.</li><li>N2: Stromgrenze der Tastatur, vermutet.</li><li>N3: Roccat ohne Status-Read, vermutet.</li><li>N4: f32-Stillstand der Glättung, bestätigt, extrem.</li></ul> |
| Feature-Vollständigkeit | 20 % | 8.3 | **Neu:** <ul><li>QMK mit eigener Firmware oder ohne neue Firmware über SignalRGBs Modul; damit ist die Tastatur des Auftraggebers abgedeckt.</li><li>Roccat Kone Aimo und Remastered.</li><li>Hydro Platinum, Pro XT und Elite RGB.</li><li>Eine USB-Diagnose, die ohne laufendes Tessera arbeitet.</li><li>Szenen mit bis zu vier Ebenen, Parallax, Validierung, Status (`scene`, `layer_errors`) und Fallback ohne Composite-Shader.</li></ul> **Fehlt:** <ul><li>Die H110i des Auftraggebers ist mit großer Wahrscheinlichkeit ein CoolIT-Modell (`0c04`) und bleibt ungetrieben, mit falscher Begründung (M2).</li><li>Geräte werden nur über den Backoff gefunden (bis 30 s), nicht über Geräteankündigungen.</li><li>Keine Dateiauswahl für Ebenenbilder.</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.0 | Simulierte Geräte für QMK (7 Tests, beide Protokolle), Roccat (6) und Corsair (8). Dazu Unit-Tests der Paketformate, der CRC (Prüfwert `0xF4`), der Pfad-Parser, der Parallax-Mathematik (6) und von `plan_tick` (5). **Lücken:** <ul><li>Der Keepalive-Test hört auf zu rendern und übersieht deshalb M1.</li><li>Keine Property-Tests für Parser und Parallax; meine Tests fanden den f32-Stillstand (N4).</li><li>Kein Test mit zwei Geräten pro Backend (N1) und keiner mit VIA-Echo.</li><li>Die Windows-HID-Schicht ist naturgemäß ungetestet.</li><li>Die C-Firmware wird nirgends kompiliert; ich habe nur eine Syntaxprüfung mit Stub-Headern gemacht.</li></ul> |
| Performance / geringe Last | 10 % | 8.5 | <ul><li>HID-Enumeration nur beim Verbinden. Corsair braucht keinen Keepalive.</li><li>QMK und Roccat senden im Aus-Zustand einmal pro Sekunde einen Frame; das ist dokumentiert und begründet.</li><li>Szenen: Der Hintergrund läuft mit eigener Rate und Auflösung. Komponiert wird nur bei Bewegung oder neuem Hintergrund, und über einem statischen Hintergrund ruht die GPU.</li><li>Bildgrenzen 8192 px und 128 MiB.</li></ul> **Abzüge:** <ul><li>Im statischen Fall wird der Cursor 15-mal pro Sekunde abgefragt; das steht nicht in der Doku.</li><li>N4: Bei extremen Werten bleibt die Tick-Rate auf der Ebenenrate statt 15 Hz.</li><li>Nach der Behebung von M1 bekäme SignalRGB einen Keepalive, den sein Modul nicht braucht (bei 100 LEDs 12 Reports pro Sekunde).</li></ul> |
| Codequalität | 10 % | 8.7 | Klare Abstraktion `HidBus`/`HidLink` mit `SimBus` für Tests. Konsequente `SAFETY`-Kommentare und RAII für Handles. Gemeinsame Parallax-Mathematik, reine Tick-Planung, gute Fehlermeldungen mit Abhilfe. **Kleinigkeiten:** <ul><li>`qmk.rs` setzt `last_send` auch ohne Senden, anders als Roccat und WLED; das ist die Ursache von M1.</li><li>`get_feature` ist toter Code.</li><li>Eine Validierungsmeldung lautet „between 0.10000000149011612 and 10“ (f32 → f64).</li></ul> |
| Dokumentation | 10 % | 8.2 | `rgb.md` ist ausführlich und ehrlich. Es gibt Listen „Needs hardware verification“ für Roccat und Corsair, die Firmware-Einbindung mit VIA-Variante, eine H110i-Tabelle und eine Diagnose mit Beispiel. `wallpapers.md` beschreibt Platzierung, Bewegung und Last der Szenen korrekt. **Falsch oder unvollständig:** <ul><li>CoolIT „not publicly documented“ (M2).</li><li>„the whole frame is repeated once a second“ (M1).</li><li>„never blocks the worker“ gilt nicht für Feature-Reports.</li><li>Das Verhalten der Roccat-Maus nach einem Absturz fehlt.</li><li>Die Stromgrenze der Tastatur fehlt (N2).</li></ul> |

**Rechnung:**
0.35 × 8.0 + 0.20 × 8.3 + 0.15 × 8.0 + 0.10 × 8.5 + 0.10 × 8.7 + 0.10 × 8.2
= 2.800 + 1.660 + 1.200 + 0.850 + 0.870 + 0.820 = **8.200 ≈ 8.2**

## Bezug zu früheren Befunden

- Dieser Nachtrag ersetzt kein erneutes Review der Befunde aus Versuch 2 (P5v2-M1, N1–N8). Deren
  Behebung kam mit dem Merge `f4a47df` und liegt außerhalb des Umfangs.
- Nebenbei beobachtet: Die übernommenen Reviewer-Tests `crates/fx/tests/review_p5v2.rs` (10)
  und `crates/rgb/src/tests/review_p5v2.rs` laufen jetzt grün. In Versuch 2 waren davon
  fünf rot.
- M6 aus `phase-7-attempt-1.md` (unbegutachteter RGB- und Szenen-Code) ist mit diesem Bericht
  für `rgb`, `fx`, `config`, `cli` und `firmware` begutachtet.

## Ausgeführte Prüfungen

- **Arbeitskopie:** `git merge --ff-only claude/windows-window-manager-multimonitor-c4z0gh`
  (bereits auf `c429a8f`). Ein eigenes `target`-Verzeichnis, am Ende gelöscht.
- **Clippy:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: sauber.
  - `cargo clippy --target x86_64-pc-windows-gnu -p tessera-rgb -p tessera-fx -p tessera-settings -p tessera-cli --all-targets -- -D warnings`:
    sauber.
- **Tests:** `cargo test -p tessera-rgb -p tessera-fx -p tessera-config -p tessera-settings -p tessera-cli`
  ist grün:
  - rgb 142;
  - fx 163 + 10;
  - config 166 + 101 Integrationstests;
  - cli 17 + 26;
  - settings 134 + 47 (3 ignoriert).
- **Protokolle gegen Quelltext geprüft** (abgerufen am 15.10.2026):
  - SignalRGB: `SRGBmods/QMK_Community_Module` (`signalrgb.c`, `signalrgb.h`,
    `signalrgb_anim.h`).
  - liquidctl: `hydro_platinum.py` (`_MATCHES`, `_send_command`, Sequenz, Setup-Tabellen,
    Statusoffsets), `coolit.py` (H110i GT: `set_color` nicht unterstützt) und `asetek_pro.py`.
  - OpenRGB: `RoccatKoneAimoController.cpp`.
  - OpenCorsairLink: `device.c` (IDs `0c14` H110i Pro und `0c16` H80i Pro bestätigt) und
    `protocol/coolit/led.c`.
- **Firmware:** `gcc -fsyntax-only -Wall -Wextra -Wconversion` mit Stub-Headern für `quantum.h`
  und `raw_hid.h` ist sauber. Gegen echtes QMK gebaut habe ich nicht.
- **Eigene Tests** in `review-tests/phase-5-attempt-3.rs`, zum Lauf vorübergehend eingehängt:
  - **Teil A** als `crates/config/tests/review_p5a3.rs`:
    - `ok_layers_at_scale_1_never_uncover_the_surface`: 20 000 Fälle, Abdeckung und
      UV-Transformation;
    - `ok_smoothing_settles_on_a_single_monitor`: 20 000 Fälle, Schranke mit 10 % Spielraum für
      f32;
    - **rot:** `bug_smoothing_settles_at_the_largest_valid_shift` (N4).
  - **Teil B** als `crates/rgb/src/tests/review_p5a3.rs`:
    - `ok_random_lenient_layout_files_are_read_exactly`: 2 000 Dateien;
    - `ok_signalrgb_behind_via_is_found_and_a_plain_via_keyboard_is_reported`: VIA-Echo
      `0xFF`; eine Tastatur ohne Modul wird in unter 2 s gemeldet;
    - **rot:** `bug_tessera_keyboards_keep_the_colours_while_the_frame_repeats` (M1,
      „no report for 4.0 s“);
    - **rot:** `bug_two_devices_never_drive_the_same_mouse` (N1, „2 takeovers“).
- **Code-Lektüre:**
  - vollständig: `qmk.rs`, `hid.rs`, `hid_windows.rs`, `roccat.rs`, `corsair.rs`, `cli/src/usb.rs`,
    `parallax.rs`, `layers.rs`, die Firmware;
  - die neuen Teile von `worker.rs`, `spec.rs`, `validate.rs`, `service.rs`, `shader.rs`
    (`COMPOSITE_PS`, Layout des Konstantenpuffers), `win/compile.rs` (Bilddekodierung, Grenzen),
    `win/render.rs` (Ebenen, Tick-Planung, Cursor, RGB-Fütterung mit `RGB_KEEPALIVE_FPS`) und
    `win/gpu.rs`;
  - die Doku in `docs/rgb.md` (QMK, Roccat, Corsair, USB, Verbindungen) und `docs/wallpapers.md`
    (Szenen).
- **Nicht durchgeführt:**
  - Ausführung unter Windows und auf echter Hardware.
  - Kompilieren des Composite-Shaders; DXC und FXC sind nicht installiert.
  - rustdoc.
- **Aufräumen:** Eingehängte Testdateien und die proptest-Regressionsdatei entfernt,
  `crates/rgb/src/tests/mod.rs` wiederhergestellt, `target` gelöscht. Im Repository sind nur
  `review-tests/phase-5-attempt-3.rs` und dieser Bericht neu.

## Stärken

- **Zwei Wege für QMK:** Mit eigener Firmware liefert die Tastatur ihre LED-Positionen aus
  `g_led_config` selbst. SignalRGBs Modul braucht keine neue Firmware; dort kommen die
  Positionen aus `keyboard.json`, und eine falsche Datei wird an der LED-Zahl erkannt. Die
  Befehlsbytes `E0`–`E3` kollidieren weder mit VIA (`0x01`–`0x15`, `0xFF`) noch mit Vial
  (`0xFE`) oder SignalRGB (`0x21`–`0x28`). Das eigene Modul hat einen Timeout, so dass ein
  abgestürztes Tessera keine eingefrorene Tastatur hinterlässt.
- **Robuste Handshakes:** Fremde Reports wie VIA-Echos werden übersprungen, und für jede Antwort
  gilt eine Frist. Corsair wiederholt den Status dreimal und akzeptiert zwei fehlende Antworten.
  Wie bei liquidctl leert es vor jeder Anfrage den Eingangspuffer. Die Sequenznummer beginnt bei
  einem wechselnden Wert.
- **Ehrliche Grenzen:** Was ohne Hardware nicht prüfbar ist, steht als Liste in Code und Doku.
  Dazu gehören der Roccat-Release-Report, die LED-Reihenfolge, der Bedarf an Keepalive und die
  Bedeutung der Corsair-Setup-Tabellen.
- **Diagnose:** `tesserac fx usb-devices` braucht kein laufendes Tessera. Es listet HID- und
  USB-Geräte samt Treiber und erkennt auch Asetek-Kühler, die nicht als HID erscheinen. Ein
  konfiguriertes, aber nicht unterstütztes Gerät wird mit Namen und Grund gemeldet.
- **Szenen mit wenig Last:** Der Hintergrund rendert mit eigener Rate und Auflösung in eine
  Textur, die Ebenen werden in Monitorauflösung darübergelegt. Komponiert wird nur, wenn sich
  etwas sichtbar ändert. Ein ersetztes Bild bleibt sichtbar, bis die neue Version geladen ist,
  und ohne Composite-Shader fällt die Szene sauber auf den Hintergrund zurück.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel

**P5v3-M1 – QMK-Tastaturen mit Tessera-Modul fallen bei unverändertem Bild nach 2,5 s auf ihren eigenen Effekt zurück** — BESTÄTIGT (`bug_tessera_keyboards_keep_the_colours_while_the_frame_repeats`)
- **Fundstellen:**
  - `crates/rgb/src/qmk.rs:368-386`: `send_colors` überspringt unveränderte Pakete, setzt aber
    danach immer `last_send = now`, auch wenn kein einziger Report ging.
  - `qmk.rs:546-556`: Der Keepalive wird erst eine Sekunde nach `last_send` fällig.
  - `crates/fx/src/win/render.rs:67, 1966`: Kann sich der Inhalt nicht ändern, schickt fx den
    Geräten trotzdem zweimal pro Sekunde denselben Frame (`RGB_KEEPALIVE_FPS = 2`). Bei
    dynamischen Quellen mit gleichem Inhalt geschieht das mit `fps`.
  - Roccat (`roccat.rs:183`) und WLED (`wled.rs:251`) kehren bei unveränderten Farben früh
    zurück und haben das Problem nicht.
- **Szenario:**
  - Der Auftraggeber liest ein Dokument mit `source = "screen"`, nutzt einen statischen Effekt,
    oder die Quelle ist pausiert.
  - Die Tastatur bekommt nach dem ersten Frame keinen Report mehr. `tessera_rgb_active()` wird
    nach 2,5 s falsch, und die Tastatur zeigt wieder ihren eigenen Effekt.
  - Erst wenn sich eine LED ändert, übernimmt Tessera wieder. Bei leicht bewegtem Inhalt wechselt
    die Tastatur deshalb zwischen beiden Effekten hin und her.
  - Im Test kam 4 s lang kein Report.
  - `docs/rgb.md:417, 739` versprechen „the whole frame is repeated once a second“.
  - Die Tastatur des Auftraggebers nutzt SignalRGBs Modul ohne Timeout und ist nicht betroffen.
    Betroffen ist der von der Doku empfohlene eigene Weg.
- **Fix:**
  - `last_send` nur setzen, wenn mindestens ein Report gesendet wurde, wie bei Roccat.
  - Den bestehenden Keepalive-Test um weiterlaufende Frames ergänzen und meinen Test
    übernehmen.

**P5v3-M2 – CoolIT-Kühler (H110i, H110i GT) werden mit falscher Begründung abgelehnt; die AIO des Auftraggebers bleibt vermutlich ungetrieben** — Aussage WIDERLEGT, Machbarkeit VERMUTET
- **Fundstellen:**
  - `crates/rgb/src/corsair.rs:29-31, 88-91`: Laut Code-Doku und Fehlermeldung nutzen sie
    „another HID protocol whose lighting commands are not publicly documented“.
  - Ebenso `docs/rgb.md:474-484`.
- **Beleg:**
  - OpenCorsairLink implementiert die Lichtbefehle der CoolIT-Geräte über HID (`1b1c:0c04`,
    unterschieden per `device_id`: H80i, H100i, H100i GT, H110i GT, H110i).
  - Die Funktion ist `corsairlink_coolit_change_led` in `protocol/coolit/led.c`, mit
    `LED_SelectCurrent`, `LED_Mode` und `LED_CycleColors`.
  - Die Doku nennt OpenCorsairLink selbst als Quelle der IDs. liquidctl unterstützt nur die
    Lüftersteuerung (`coolit.py`, `set_color` „not supported by this driver“). „Nicht öffentlich
    dokumentiert“ trifft also nicht zu.
- **Folge:**
  - Laut eigener Doku hat der Auftraggeber eine H110i; Tessera hält sie selbst für ein
    CoolIT-Gerät (`0c04`).
  - Für dieses Gerät gibt es eine öffentliche Vorlage. Wahrscheinlich ist nur eine Farbe für die
    Pumpe möglich, kein adressierbarer Ring; das ist VERMUTET.
  - Doku und Meldung schließen diesen Weg trotzdem mit einer falschen Begründung aus.
- **Fix:**
  - Die Begründung korrigieren: „lighting protocol known from OpenCorsairLink, not implemented
    yet; one colour for the pump“.
  - Mit `tesserac fx usb-devices` beim Auftraggeber die Variante klären.
  - Für `0c04` ein Backend mit einer LED nach OpenCorsairLink erwägen, das die
    `device_id`-Abfrage berücksichtigt.

### Niedrig

- **P5v3-N1 – Zwei konfigurierte Geräte eines USB-Backends treiben dasselbe Gerät gleichzeitig** — BESTÄTIGT (`bug_two_devices_never_drive_the_same_mouse`)
  - **Fundstelle:** `crates/rgb/src/spec.rs:331-344`. Doppelt erkannt werden nur gleiche
    `match`-Texte. `Mouse` (ohne `match`) und `Remastered` (`match = "1e7d:2e2c"`) werden zwei
    Worker.
  - **Szenario:**
    - Ist nur eine Remastered angeschlossen, öffnen beide Worker sie. Der Test zählt zwei
      Übernahmen, und beide melden `connected`.
    - Die Maus bekommt abwechselnd zwei Frames, und beim Beenden gibt ein Worker sie frei,
      während der andere noch sendet.
    - Für QMK und Corsair gilt dasselbe, laut Code.
  - **Fix:** Pro Backend in einem Prozess-Register festhalten, welcher Gerätepfad schon
    verbunden ist, und das nächste Gerät nehmen bzw. „already driven by …“ melden.
- **P5v3-N2 – Das Firmware-Modul umgeht `RGB_MATRIX_MAXIMUM_BRIGHTNESS`** — VERMUTET
  - **Fundstelle:** `firmware/qmk/tessera_rgb.c:92-98`: `rgb_matrix_set_color` mit den
    empfangenen Werten.
  - **Szenario:**
    - Viele Tastaturen begrenzen mit `RGB_MATRIX_MAXIMUM_BRIGHTNESS` den Strom der LEDs auf das
      USB-Budget.
    - Bei vollem Weiß auf allen LEDs kann eine solche Tastatur einbrechen oder neu starten.
    - `docs/rgb.md:415-417` sagt nur, dass die Helligkeit der Tastatur nicht gilt.
    - SignalRGBs Modul verhält sich gleich.
  - **Fix:** In `tessera_rgb_render` mit `RGB_MATRIX_MAXIMUM_BRIGHTNESS / 255` skalieren und die
    Grenze in der Doku nennen.
- **P5v3-N3 – Roccat: kein Status-Read wie bei OpenRGB und Swarm** — VERMUTET
  - **Fundstelle:** `crates/rgb/src/roccat.rs:150, 186-189`.
  - **Beleg:** OpenRGB liest vor `SendInit` und nach jedem Farbreport einen 3-Byte-Feature-Report
    („swarm does it“). Tessera liest nie; `HidLink::get_feature` ist als „no backend reads
    feature reports yet“ markiert.
  - **Folge:** Braucht die Maus das Lesen als Quittung, könnten schnelle Updates verloren gehen.
    In der Liste „Needs hardware verification“ (`docs/rgb.md:451-461`) fehlt der Punkt.
  - **Fix:** Wie OpenRGB den Status lesen, oder den Punkt in die Prüfliste aufnehmen.
- **P5v3-N4 – Die Parallax-Glättung kommt bei extremen, gültigen Werten nie zur Ruhe** — BESTÄTIGT (`bug_smoothing_settles_at_the_largest_valid_shift`)
  - **Fundstelle:** `crates/config/src/parallax.rs:54-62` (`smooth`), `:76-79` (`settled`).
  - **Szenario:**
    - Mit `strength = 0.25`, `depth = 2`, Span über 3 × 4K (11 520 px), `smoothing = 5` und
      60 fps bleibt die f32-Position bei 0.999 991 stehen.
    - Die Schwelle von 0,05 px wird nie unterschritten. Die Ebenen gelten als bewegt, und die
      Fläche tickt mit Ebenenrate statt 15 Hz; GPU-Arbeit entsteht dabei nicht.
    - Für einzelne Monitore bis 4K hält die Schranke in 20 000 Fällen.
  - **Fix:** Auch als ruhend werten, wenn sich die Position in einem Schritt nicht mehr ändert,
    oder in f64 rechnen.
- **P5v3-N5 – Szenen überdecken gleichnamige Pakete ohne Warnung; f32-Artefakt in einer Meldung** — BESTÄTIGT (Code und vorhandener Test)
  - **Fundstellen:**
    - `crates/fx/src/service.rs` (`wallpaper_for`): `scenes.get(&name)` hat Vorrang.
    - `crates/config/src/validate.rs` (`wallpaper_scenes`): prüft Namen nur gegen Szenen.
  - **Folgen:**
    - Eine Szene `aurora` versteckt das Paket `aurora` überall, auch in Zeitplänen.
    - Die Bereichsmeldung für `scale` lautet „between 0.10000000149011612 and 10“; der
      Unit-Test `scenes_are_validated` erwartet diesen Text sogar.
  - **Fix:** Warnung bei Namensgleichheit mit einem bekannten Paket. Grenzen als f64-Literal
    übergeben.
- **P5v3-N6 – Ressourcen-Kleinigkeiten** — BESTÄTIGT (Code)
  - Ruht eine Szene über einem statischen Hintergrund, wird der Cursor weiter 15-mal pro Sekunde
    abgefragt (`layers.rs:20`, `render.rs:1641`). Die Doku sagt dazu nur „nothing is drawn at
    all“ (`wallpapers.md:625-628`).
  - SignalRGB-Tastaturen bekommen den Keepalive, obwohl ihr Modul keinen Timeout hat. Nach der
    Behebung von M1 wären das bei 100 LEDs jede Sekunde 12 Reports, auch im Aus-Zustand.
  - **Fix:** Den Keepalive pro Protokoll schalten, ohne Keepalive für SignalRGB. Die 15-Hz-Abfrage
    in der Doku nennen oder durch Raw Input (`RIDEV_INPUTSINK`) ersetzen.
- **P5v3-N7 – Doku-Ungenauigkeiten** — BESTÄTIGT (Lektüre)
  - `hid_windows.rs:1-3` behauptet, ein Gerät, das nicht antwortet, blockiere den Worker nie.
    `HidD_SetFeature`, das die Roccat-Maus nutzt, läuft aber synchron ohne Timeout. Begrenzt ist
    nur das Beenden, durch den `join` mit Frist.
  - Was die Roccat-Maus nach einem Absturz von `tessera-fx` zeigt, steht nicht in der Doku
    (vermutlich die letzten Farben bis zum Abziehen).
  - Die JSON-Ausgabe von `usb-devices` enthält Gerätepfade und Instanz-IDs, also
    Seriennummern. Die Doku empfiehlt, „die ganze Ausgabe“ zu schicken; für die Textausgabe ist
    das unkritisch.

## Was für eine höhere Note nötig wäre

1. **M1:** QMK-Keepalive nur nach echtem Senden zurücksetzen; Test mit weiterlaufenden Frames
   übernehmen.
2. **M2:** Die CoolIT-Begründung in Code und Doku korrigieren und die H110i-Variante des
   Auftraggebers klären. Ist es `0c04`, ein Backend mit einer Farbe nach OpenCorsairLink
   bauen.
3. **N1:** Ein Gerät nur von einem Worker öffnen lassen und eine Doppelbelegung melden.
4. **N2, N3:** Die Firmware an die Helligkeitsgrenze der Tastatur binden. Den Status-Read der
   Roccat wie OpenRGB ergänzen oder in die Prüfliste aufnehmen.
5. **Tests:** Property-Tests für den `layout_file`-Parser und die Parallax-Mathematik ins
   Repository übernehmen. Einen Test mit VIA-Echo und einen mit zwei Geräten pro Backend
   ergänzen. Die Firmware in CI gegen QMK bauen (siehe Phase 7, N7).
6. **Kleinigkeiten:** N4–N7.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Stärke der Umsetzung gegen die
  bestätigten Fehler abgewogen und dann gewichtet gemittelt (8.20).
- **Stark:**
  - Die drei Protokolle stimmen byte-genau mit ihren öffentlichen Quellen überein.
  - Der unsichere Windows-Code ist korrekt.
  - Die Fehlerpfade sind mit simulierten Geräten getestet.
  - Die Szenen sind sparsam und sauber geplant.
- **Warum nicht höher:**
  - M1 macht den empfohlenen Firmware-Weg in alltäglichen Situationen unzuverlässig: ruhender
    Bildschirm, statischer Effekt, pausierte Quelle. Der vorhandene Test übersieht genau das.
  - M2 betrifft das wichtigste offene Gerät des Auftraggebers. Die Begründung, es nicht zu
    unterstützen, ist widerlegt.
  - Dazu kommen ein bestätigter Konflikt zweier Worker (N1) und zwei vermutete
    Hardware-Risiken (N2, N3).
- **Warum nicht niedriger:**
  - Kein Befund beschädigt Geräte nachweislich. N2 ist ein Risiko, das SignalRGBs Modul ebenso
    hat.
  - Die Tastatur des Auftraggebers mit SignalRGB-Modul, die Roccat-Maus und alle Platinum-Kühler
    funktionieren nach Lektüre und Simulation wie dokumentiert.
  - M1 lässt sich mit einer Zeile beheben.
- **Ergebnis:** Der gewichtete Mittelwert ist 8.2 und liegt unter der Schwelle von 8.5, also
  **NICHT BESTANDEN**.

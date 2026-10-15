# Review Phase 5 – Animierte Wallpaper und RGB (Versuch 5, Nachtrag)
**Note: 8.4 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Dieser Nachtrag prüft die zwei nativen HID-Treiber, die nach Versuch 4 dazukamen. Kriterien,
Gewichte und Aufbau sind dieselben wie in Versuch 3 und 4. Geprüft wurde `dev` auf `93c05d7`
(enthält `0a1d506`):

- **HyperX-Mikrofone** (`backend = "hyperx-mic"`): Commit `0f93b2a`, gemergt in `15dbd4c`.
  `crates/rgb/src/hyperx.rs`, `crates/rgb/src/tests/hyperx.rs` und die Anbindung in `hid.rs`,
  `spec.rs`, `worker.rs`, `cli/src/usb.rs`, `config` (Backend, Validierung, Schema) und Doku.
- **Gigabyte RGB Fusion 2** (`backend = "gigabyte-fusion2"`): Commit `1ba9b33`, gemergt in
  `3a495fe` mit Konfliktauflösung in zehn gemeinsamen Dateien. `crates/rgb/src/fusion2.rs`,
  `crates/rgb/src/tests/fusion2.rs`, `hid_windows::mainboard` (Registry, nur lesend) und dieselbe
  Anbindung.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in `review-tests/phase-5-attempt-5.rs`.

**Was gut gelungen ist:**

- **Die Protokolle stimmen byte-genau mit den Quellen überein.** Geprüft gegen den Quelltext,
  abgerufen am 15.10.2026:
  - QuadCast S/DuoCast:
    - Der Display-Header `04 F2 00 00 00 00 00 00 01` entspricht quadcastrgb (`devio.c`:
      `HEADER_CODE`, `DISPLAY_CODE`, `PACKET_CNT`) und OpenRGBs `SendToRegister(0xF2, 0, 1)`.
    - Der Farbreport `81 R G B 81 R G B` entspricht OpenRGBs `SendDirect`; beides sind
      Feature-Reports mit Report-ID 0 und 64 Datenbytes.
    - Keepalive: OpenRGB wiederholt nach mehr als 50 ms, quadcastrgb alle 55 ms. Tessera wählt
      40 ms, gemessen 41–48 ms.
  - QuadCast 2 S:
    - Header `44 01 06`, Farbreports `44 02 n 00` mit 20 × RGB; das Echo der ersten zwei Bytes
      an Offset 14, die Antwort mit Report-ID `FF` (quadcastrgb `qs2s_rsp_check`).
    - Collection `ff13:ff00` auf Interface 1, Keepalive 1 s (OpenRGB `KeepaliveThread`).
    - Die LED-Anordnung stimmt in allen geprüften Zellen mit OpenRGBs `led_mapping` überein.
  - Fusion 2, verglichen mit OpenRGBs Strukturen in `GigabyteRGBFusion2USBController.h`:
    - `IT8297Report`: Zählerklassen an 8–10, Name an 12–39, Farbfolgen an 44/48, Chip-ID an 56.
    - `IT5711Calibration`: D_LED3/4 an 4/8.
    - `PktEffect`: Zonenmaske an 2–5, Effekt an 11, Helligkeit 12/13, Farbe `b g r 00` an 14–17.
    - `PktEffectApply` (`28` + Maske) und `PktRGB` (Offset `u16`, Bytezahl, 19 LEDs).
    - `SetStripBuiltinEffectState`: `32` mit den Bits `01 02 08 10`, Pause 50 ms.
    - `SetLedCount`: `34` mit Nibbles nach `LedCountToEnum`.
    - Die Kodierung der Farbfolge ist dieselbe wie bei `DecodeCalibrationBuffer`.
    - Die Antwort auf `60` darf mit `CC` oder `00` beginnen, wie liquidctl es zulässt.
  - Die Zonen des X570 AORUS ELITE stimmen mit OpenRGBs Layout 9 überein: D_LED1, D_LED2,
    LED1 I/O-Cover, LED2 LED_CPU, LED4 PCIe, LED5 LED_C1/C2.
- **Es gehen nur Lichtbefehle an die Geräte.**
  - Fusion 2 kennt genau `60`, `61` (nur 5711), `20`–`27`, `28`, `32`, `34` und `58`/`59`/`62`/`63`.
    OpenRGBs Befehle mit Speicher- oder Kalibrierwirkung kommen nicht vor: `33` (Kalibrierung,
    danach `5E`), `5E` (in den Flash), `47` (Persistenz), `31` (Beat), `48` (Lamp Array) und die
    Gen2-Scans `38`+.
  - Mein Zufallstest bestätigt das (24 Szenarien, zwei Läufe, je 800–1 300 Reports, keine
    Verletzung):
    - Variiert: Chips, Controller 0 und 1, bekannte, unbekannte und fehlende Boards, gültige und
      ungültige Zonen und LED-Zahlen, „aus“ sowie fehlschlagende Reports mit Reconnects.
    - Ergebnis: Effekt- und Farbreports gehen nur an Zonen des jeweiligen Layouts. Die
      Effektregister der D_LED-Header (LED6/LED7 von Controller 0) werden nie geschrieben.
      Zählerklassen werden nur angehoben und am Ende zurückgeschrieben, und alle Header stehen
      danach wieder auf ihrem eigenen Effekt.
  - HyperX sendet nur Header und Farben. Die Speicherfolgen (`04 53 …`, `08 … AA 55`,
    `44 03 …`, `42 …`, `40 …`) fehlen.
- **Das Audiogerät wird nicht angesteuert.**
  - `03f0:0294` hat die Rolle `Audio`, `lighting()` lehnt es ab.
  - Mein Test gibt dem Audiogerät zusätzlich eine Hersteller-Collection mit Feature-Reports auf
    Interface 0. Auch dann wird nur `028c`/Interface 0 geöffnet. Fehlt der LED-Controller,
    öffnet Tessera gar nichts und nennt das Audiogerät in der Meldung.
  - Am Rechner des Auftraggebers lesend geprüft: `03f0:028c` hat genau eine Collection
    `ff90:ff00` auf Interface 0 (Report-Längen 65/65/65). `03f0:0294` hat auf Interface 0 den
    Audiotreiber (`usbaudio`) und nur auf Interface 3 eine HID-Collection (`000c`).
- **Die Rückgabe beim Beenden ist durchdacht.**
  - Fusion 2:
    - Die Effektregister der D_LED-Header bleiben unberührt. Mit `32 00` zeigen die Header
      deshalb wieder ihren eigenen Effekt.
    - Angehobene Zählerklassen werden über Reconnects hinweg gemerkt und zurückgeschrieben.
    - Feste Zonen werden dunkel; das ist dokumentiert.
  - QuadCast 2 S: Bleibt eine Antwort aus, wird der Frame nach 30 ms wiederholt. Die Lehre aus
    P5v4-N1 ist hier also umgesetzt.
- **Board-Erkennung:** `BaseBoardProduct` lautet am Rechner des Auftraggebers exakt
  `X570 AORUS ELITE`, wie in Tessera-Tabelle und OpenRGB. Die ITE-Collections `ff89:0010` und
  `ff89:00cc` (Feature 64) passen zum Filter und zur Simulation.

**Was neu gefunden wurde:** zwei mittlere und drei niedrige Befunde.

- **P5v5-M1 (BESTÄTIGT, Simulation und Quellen):** Mit der geplanten Konfiguration des
  Auftraggebers (RAM und Grafikkarte über OpenRGB) werden Mikrofon und Mainboard doppelt
  angesteuert.
  - Tesseras `auto_add` fügt OpenRGBs Controller „HyperX Quadcast S“ und „Gigabyte RGB Fusion 2
    USB“ zusätzlich hinzu.
  - Außerdem schickt OpenRGB dem Mikrofon dauerhaft eigene Keepalive-Frames.
  - Die Doku verlangt, OpenRGB zu schließen. Für den Auftraggeber ist das nicht möglich.
- **P5v5-M2 (VERMUTET an Hardware, Tesseras Verhalten BESTÄTIGT):** Nach dem Aufwachen aus dem
  Standby setzt sich der ITE-Controller zurück (laut liquidctl). Tessera schaltet die D_LED-Header
  danach nicht wieder auf seine Farben. Unveränderte Farben fester Zonen schickt es nicht erneut.
- **Niedrig:**
  - N1: `wait_off` meldet bei Fusion 2 „schwarz gesendet“, bevor das Schwarz rausging.
  - N2: Der 5702 nimmt bis 1024 LEDs, OpenRGB begrenzt IT57xx auf 256.
  - N3: Doku- und Merge-Reste.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.3 | **Gut gelöst:** <ul><li>Beide Protokolle sind byte-genau gegen OpenRGB, quadcastrgb und liquidctl geprüft.</li><li>Nur Lichtbefehle, belegt durch einen Zufallstest über alle Chips, Boards, Zonen und Fehlerpfade.</li><li>Das Audiogerät wird nie angesteuert, auch nicht mit Köder-Collection.</li><li>Fusion 2: Fehlschläge werden wiederholt; nach drei in Folge Reconnect mit Rückgabe. Zählerklassen überleben Reconnects, die Header kehren zu ihrem Effekt zurück.</li><li>QuadCast 2 S: Frames ohne Antwort werden wiederholt.</li><li>Claims verhindern, dass zwei Worker denselben Controller öffnen.</li></ul> **Abzüge:** <ul><li>P5v5-M2: kein Neuaufsetzen nach einem Reset des Controllers; die Header bleiben auf eigenem Effekt.</li><li>P5v5-N1: `wait_off` bestätigt zu früh.</li><li>P5v5-N2: Grenze des 5702.</li><li>P5v4-N2 gilt auch für die neuen Backends (bestätigt).</li></ul> |
| Feature-Vollständigkeit | 20 % | 8.4 | **Neu:** <ul><li>Mikrofon und Mainboard des Auftraggebers sind nativ abgedeckt; das Board steht genau so in der Tabelle.</li><li>Jede Fusion-Zone ist ein eigenes Gerät auf dem Canvas.</li><li>Dazu QuadCast 2 S und DuoCast; die nicht steuerbaren Modelle werden erkannt und benannt.</li><li>`usb-devices` nennt LED-Controller und Audiogerät.</li></ul> **Fehlt:** <ul><li>Das Zusammenspiel mit OpenRGB, das der Auftraggeber für RAM und Grafikkarte braucht (P5v5-M1).</li><li>Kein Neuaufsetzen nach dem Standby (P5v5-M2).</li><li>Lamp Array und Beat werden nicht abgeschaltet, anders als bei OpenRGB. Ein Hinweis auf Dynamic Lighting steht in der Doku.</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.6 | **Gut:** <ul><li>20 Integrationstests mit simulierten Geräten, die jeden Report byte-genau prüfen und fremde Befehle als Verletzung zählen.</li><li>Fehlerpfade: Ausstecken, stummes Gerät, verlorene Antworten, fehlgeschlagene Mode- und Count-Reports, Reconnect mit Rückgabe.</li><li>Ratenbegrenzung, Keepalive, `match`, generische Layouts, 5711 mit vier Headern.</li><li>Unit-Tests für Report-Formate, Info-Parser, Farbfolgen, Klassen und Board-Tabelle.</li></ul> **Lücken:** <ul><li>Kein Test für einen Reset des Controllers (M2).</li><li>Kein Test der Zusage von `wait_off` (N1).</li><li>Keiner mit doppelten Namen, keiner mit OpenRGB daneben (M1).</li><li>Die Simulationen stammen vom selben Autor wie der Treiber. Ich habe sie gegen die Quellen nachgeprüft; sie stimmen.</li></ul> |
| Performance / geringe Last | 10 % | 8.8 | <ul><li>Fusion 2 gemessen mit der Konfiguration des Auftraggebers (Mainboard plus 30 und 24 LEDs): bei bewegtem Effekt 30 Updates mit 270 Feature-Reports pro Sekunde.</li><li>Fusion 2 ohne Änderung: 0 Reports und 2 Wakeups pro Sekunde. Im Aus-Zustand: 0 und 0.</li><li>QuadCast S: 24,5 Frames bzw. 49 Reports pro Sekunde; so viele Wakeups wie Frames, auch im Aus-Zustand. Das braucht das Gerät; es ist dokumentiert.</li><li>Keine Busy-Loops; alles läuft im Worker-Thread.</li></ul> **Kleinigkeiten:** <ul><li>Feature-Reports sind synchron. Bei 1024 LEDs sind es 54 Reports pro Update, die Rate sinkt dann von selbst; die Doku rät zu weniger `fps`.</li><li>Einmal trat eine Keepalive-Lücke von 88 ms auf; in Einzelläufen war die längste 48 ms.</li></ul> |
| Codequalität | 10 % | 8.8 | <ul><li>Klare Module mit Protokolltabelle im Kopf.</li><li>`State`-Differenzen statt kompletter Frames.</li><li>Die Board-Tabelle ist sauber typisiert und gegen Widersprüche getestet.</li><li>Meldungen nennen die vorhandenen Zonen.</li><li>Die Claims und `Selector` sind gemeinsam genutzt.</li></ul> **Kleinigkeiten:** <ul><li>Besitzer werden weiter am Namen erkannt (P5v4-N2).</li><li>`Info::parse` prüft das Produktbyte nicht; liquidctl verlangt `01`.</li><li>Zeilenumbruch-Reste des Merges in `hid.rs:1-4` und `lib.rs:12-15`.</li></ul> |
| Dokumentation | 10 % | 8.1 | **Gut:** <ul><li>Beide Abschnitte sind ausführlich, mit Geräte- und Board-Tabelle, Beispielkonfiguration, Protokoll unter „More tips“ und ehrlichen „Needs hardware verification“-Listen.</li><li>Die Quellen der HyperX-Protokolle stehen mit Lizenzen da.</li></ul> **Falsch oder unvollständig:** <ul><li>„Close … OpenRGB“ widerspricht der Konfiguration des Auftraggebers; der richtige Weg fehlt (M1).</li><li>Zum Standby steht nichts da (M2).</li><li>Vom Merge doppelt: ein Absatz und ein Listenpunkt außerhalb der Liste (N3).</li><li>README ohne HyperX, `configuration.md` ohne Fusion 2 bei `match` (N3).</li><li>„nur `ff90`“ stimmt nicht genau mit dem Code überein (N3).</li></ul> |

**Rechnung:**
0.35 × 8.3 + 0.20 × 8.4 + 0.15 × 8.6 + 0.10 × 8.8 + 0.10 × 8.8 + 0.10 × 8.1
= 2.905 + 1.680 + 1.290 + 0.880 + 0.880 + 0.810 = **8.445 ≈ 8.4**

## Status der Befunde aus Versuch 4

| Befund | Status | Beleg |
|---|---|---|
| **P5v4-N1** Farbe ohne Antwort gilt als gezeigt (CoolIT, Hydro Platinum) | **OFFEN**, nicht berührt | <ul><li>`coolit.rs` und `corsair.rs` sind seit `f65923b` unverändert.</li><li>Das betrifft jetzt die H115i Platinum (`0c17`) des Auftraggebers: dasselbe Muster in `corsair.rs`.</li><li>Der neue QuadCast-2-S-Treiber vermeidet das Muster (`hyperx.rs:368-375`, `unconfirmed`).</li></ul> |
| **P5v4-N2** Besitz über Namen | **OFFEN**, gilt auch für die neuen Backends | <ul><li>`validate.rs` prüft Namen von `[[rgb.devices]]` weiter nicht auf Eindeutigkeit.</li><li>Der Besitzer ist der Name des ersten Geräts: `hyperx.rs:546`, `fusion2.rs:1058`.</li><li>Bestätigt mit `bug_two_microphone_devices_of_the_same_name_never_drive_one_microphone`: zwei Geräte „Mic“ mit `match = "03f0:028c"` und `match = "quadcast"` öffnen das Mikrofon zweimal gleichzeitig.</li></ul> |
| **P5v4-N3** Unbekannte Geräte-IDs an `0c04` | **OFFEN**, nicht berührt | `coolit.rs` ist unverändert. Für den Auftraggeber belanglos: er hat keinen CoolIT-Kühler. |

## Prüfung des Merges `3a495fe`

- **Code:**
  - Die Diffs des Merges gegen beide Eltern (`8fa35fe` und `1ba9b33`) zeigen in jeder
    Konfliktdatei nur die Zusätze der jeweils anderen Seite: `fx.rs`, `validate.rs`, `hid.rs`,
    `lib.rs`, `spec.rs`, `worker.rs`, Schema, `configuration.md` und CHANGELOG.
  - `identify` fragt nacheinander Roccat, Corsair, HyperX und Fusion 2 ab. `WorkerKey`,
    `backend`, `same_peer`, `thread_name`, `label`, `selector`, `derive` und `worker_main`
    enthalten beide Backends genau einmal.
  - Validierung, Schema und CHANGELOG sind vollständig. Es ging nichts verloren.
- **Doku:** Der Merge hat in `docs/rgb.md` Reste hinterlassen (siehe P5v5-N3):
  - Der Absatz „The … backends were developed against …“ steht zweimal (`rgb.md:1079-1083` und
    `1102-1106`).
  - Der Listenpunkt zu Fusion 2 (`rgb.md:1084-1100`) steht außerhalb der Liste, zwischen den
    beiden Absätzen.
  - Dazu kommen holprige Umbrüche in `rgb.md:150-152` und `175`.

## Ausgeführte Prüfungen

- **Arbeitskopie:** `git merge --ff-only dev`, zuerst auf `0a1d506`, dann auf `93c05d7`. Seither
  kamen nur Review-Dateien der Phase 10 dazu. Ein eigenes `target`-Verzeichnis, am Ende gelöscht.
- **Formatierung:** `cargo fmt --all -- --check` ist sauber.
- **Clippy:** `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings` ist sauber (nativ
  Windows/MSVC, schließt also den Windows-Code ein).
- **Tests** (Toolchain 1.97.0), alle grün:
  - `tessera-rgb`: 192 bestanden, 2 ignoriert. Vorher geprüft: Alle Tests mit USB-Backends
    ersetzen den System-Bus durch einen simulierten. Kein Test öffnet echte HID-Geräte.
  - `tessera-config`: 200 Unit-Tests plus Integrationstests (4, 6, 13, 19 mit 3 ignorierten, 4,
    19, 3, 26).
  - `tessera-cli`: die `usb`-Tests (4).
  - `tessera-settings` nicht, weil es nicht betroffen ist und Teile davon mit dem laufenden
    Tessera sprechen.
- **Eigene Tests** in `review-tests/phase-5-attempt-5.rs`, zum Lauf vorübergehend als
  `crates/rgb/src/tests/review_p5a5.rs` eingehängt. Die Simulationen (ITE-Controller, QuadCast S)
  sind für diesen Review neu aus den Quellen geschrieben.
  - **Grün:**
    - `ok_fusion2_sends_only_lighting_commands_in_random_sessions`: 24 Szenarien, keine
      Verletzung (Zahlen in der Zusammenfassung).
    - `ok_fusion2_rate_and_idle_on_the_owner_s_board`: 30 Updates bzw. 270 Reports pro Sekunde;
      in Ruhe 0 Reports und 2 Wakeups; im Aus-Zustand 0 und 0.
    - `ok_hyperx_opens_only_the_lighting_collection_of_the_led_controller`.
    - `ok_hyperx_keepalive_rate_and_wakeups`: 49 Frames, 98 Reports und 49–50 Wakeups in 2 s;
      längste Lücke 41–48 ms. Ein Lauf hatte im Aus-Zustand einmal 88 ms. In drei Einzelläufen
      kam das nicht wieder. Die Schranke steht danach auf 150 ms; diese Fassung lief nicht mehr
      im Gesamtlauf.
    - `ok_quadcast_2s_cells_follow_openrgbs_map`.
  - **Rot (Befunde):**
    - `bug_a_natively_driven_microphone_is_not_driven_again_through_openrgb` (M1): OpenRGB
      bekam 51 Farb-Updates für das Mikrofon. „HyperX Quadcast S“ steht als drittes Gerät mit
      `Connected` in der Liste.
    - `bug_fusion2_d_led_headers_are_taken_back_after_a_controller_reset` (M2): nur ein
      `32`-Report insgesamt, 124 unsichtbare D_LED1-Farbreports, Status `Connected`.
    - `bug_fusion2_unchanged_colours_are_shown_again_after_a_controller_reset` (M2): 0 von 4
      Zonen rot, alle blau.
    - `bug_fusion2_off_is_confirmed_only_after_the_black_was_sent` (N1): in 5 von 5 bzw. 4 von 5
      Runden zu früh.
    - `bug_fusion2_the_5702_drives_at_most_256_leds_per_header` (N2): `Ok((Strip(0), 300))`.
    - `bug_two_microphone_devices_of_the_same_name_never_drive_one_microphone` (P5v4-N2): zwei
      gleichzeitige Öffnungen.
  - Der erste Lauf hing in meinem eigenen Test (doppelter Mutex-Lock in einer Zeile). Ich habe
    das korrigiert und nur den Testprozess aus meinem `target` beendet.
- **Am echten Rechner, nur lesend:**
  - Die PnP-Hardware-IDs von `03f0`- und `048d`-Geräten, ohne Instanz-IDs.
  - `tesserac fx usb-devices` aus meinem Build, als Textausgabe. Vorher geprüft: Es listet nur
    lokal, öffnet die Geräte ohne Zugriffsrechte und liest Caps und Namen.
  - `BaseBoardProduct` aus der Registry.
  - Die Prozessliste: SignalRGB läuft (`com.billzbawb.signalrgb`, `SignalRgbService`), OpenRGB
    nicht.
  - An die Geräte wurde nichts gesendet. Die laufenden Tessera-Prozesse und ihre Pipes blieben
    unberührt.
- **Quellen** (abgerufen am 15.10.2026, nur gelesen):
  - OpenRGB `Controllers/HyperXMicrophoneController`, `HyperXMicrophoneV2Controller` und
    `GigabyteRGBFusion2USBController` (Controller, Header, Detect, `GigabyteFusion2USB_Devices.cpp`,
    `RGBController_*`), GPL-2.0-or-later.
  - quadcastrgb (`devio.c/.h`, `rgbmodes.c/.h`, README), GPL-2.0-only.
  - liquidctl `rgb_fusion2.py` und `docs/gigabyte-rgb-fusion2-guide.md`, GPL-3.0-or-later.
  - Tessera übernimmt keinen Code: eigene Struktur und Namen (`display_header`/`zone_colors`
    statt `SendToRegister`/`SendDirect`, `static_color` statt `PktEffect`). Übereinstimmend sind
    nur Protokollfakten, IDs, LED-Zuordnung und Zonentabelle. Die Quellen sind genannt.
- **Code-Lektüre:**
  - vollständig: `hyperx.rs`, `fusion2.rs` und beide Testdateien;
  - die Diffs in `hid.rs`, `hid_windows.rs`, `spec.rs`, `worker.rs`, `lib.rs`, `cli/src/usb.rs`,
    `config/src/fx.rs`, `validate.rs`, Schema, `rgb.md`, `configuration.md`, README und
    CHANGELOG;
  - die Laufschleife `worker::run`/`stream` und der Suspend/Resume-Pfad in `fx/src/win/render.rs`.
- **Aufräumen:** Die eingehängte Testdatei ist entfernt, `crates/rgb/src/tests/mod.rs`
  wiederhergestellt und `cargo clean` ausgeführt. Neu sind nur
  `review-tests/phase-5-attempt-5.rs` und dieser Bericht.

## Stärken

- **Hardware-Sicherheit als Entwurfsprinzip:**
  - Fusion 2 schreibt nie die Effektregister der D_LED-Header. Damit kommt deren eigener Effekt
    beim Beenden ohne Zurücklesen wieder.
  - Zählerklassen werden nur angehoben und mit dem gemerkten Original zurückgeschrieben.
  - Befehle mit Flash-, Persistenz- oder Kalibrierwirkung gibt es im Code nicht. Die Simulation
    des Projekts zählt sie als Verletzung.
- **Genaue Geräteauswahl:**
  - Der QuadCast S wird über die Rolle des Geräts (LED-Controller oder Audiogerät) und über
    Interface, Usage-Page und Report-Länge gefunden.
  - Die Simulation entspricht exakt dem, was Windows am Rechner des Auftraggebers zeigt.
  - Die Meldung „not found“ nennt die stattdessen gefundenen HyperX-Geräte.
- **Wenig Last:**
  - Fusion 2 sendet nur geänderte 19-LED-Blöcke und geänderte Zonen und nutzt ein Apply für
    alle. Ohne Änderung schweigt es.
  - Die Keepalive-Intervalle sind begründet: 40 ms wegen der Windows-Timer, 1 s wie bei OpenRGB.
- **Ehrliche Prüflisten** in `rgb.md` für beide Geräte. Sie nennen die Reihenfolge der Reports,
  das Timeout des Mikrofons, `0294`, die Farbfolge, die Zählerklassen und die Rate.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel

**P5v5-M1 – Mit OpenRGB für RAM und Grafikkarte werden Mikrofon und Mainboard doppelt angesteuert; die Doku verlangt, OpenRGB zu schließen** — BESTÄTIGT (Tessera-Seite: `bug_a_natively_driven_microphone_is_not_driven_again_through_openrgb`), Verhalten von OpenRGB aus dem Quelltext
- **Fundstellen:**
  - `crates/rgb/src/openrgb/mod.rs:281-283`: `auto_add` (Standard `true`) fügt jeden freien
    OpenRGB-Controller hinzu, auch einen, dessen `location`
    (`HID: \\?\hid#vid_03f0&pid_028c&mi_00…`) ein HID-Gerät nennt, das ein nativer Worker
    beansprucht.
  - Der Claim (`hid.rs:337-348`) gilt nur zwischen Tesseras USB-Workern.
  - Die Doku verlangt „Close NGENUITY, OpenRGB, SignalRGB …“ (`docs/rgb.md:629-630`) bzw.
    „Close RGB Fusion 2.0, Gigabyte Control Center, OpenRGB and SignalRGB first“
    (`rgb.md:773-774`).
- **Szenario (die Konfiguration aus `CLAUDE.md`):**
  - RAM und Grafikkarte laufen über `backend = "openrgb"`; QuadCast S und Fusion 2 laufen
    nativ.
  - OpenRGB hat seine Detektoren standardmäßig an. „HyperX Quadcast S“ erkennt
    `03f0:028c`/Interface 0, „Gigabyte RGB Fusion 2 USB“ erkennt `048d:8297` `ff89:cc`.
  - In OpenRGB startet `RGBController_HyperXMicrophone` mit der Erkennung einen
    `KeepaliveThread`. Er sendet die eigenen Farben (anfangs schwarz), sobald 50 ms ohne Update
    vergangen sind, und das, solange OpenRGB läuft. Das Mikrofon bekommt damit abwechselnd
    Tesseras Frames (alle 40 ms) und OpenRGBs Frames: Es flackert.
  - In OpenRGB ruft der Konstruktor von `RGBFusion2USBController` `ResetController()` auf (alle
    Effekte `20`–`27` auf null, `28 FF`), danach `SetLedCount` und `32`. Startet oder scannt
    OpenRGB nach Tessera, ist Tesseras Zustand veraltet (siehe M2).
  - Zusätzlich fügt Tesseras `auto_add` beide OpenRGB-Controller als eigene Geräte hinzu. Im
    Test bekam OpenRGB in 0,5 s 51 Farb-Updates für das Mikrofon, das zugleich nativ läuft.
  - Am Rechner läuft derzeit SignalRGB, das beide Geräte ebenfalls nativ steuert. Das sagt die
    Doku richtig.
- **Fix:**
  - Doku in den Abschnitten zu HyperX, Fusion 2, Roccat und Corsair: Wer OpenRGB für andere
    Geräte braucht, schaltet dort die Detektoren dieser Geräte ab (Settings → Supported
    Devices: „HyperX Quadcast S“, „Gigabyte RGB Fusion 2 USB“, ggf. Kone Aimo und Hydro
    Platinum) und scannt neu.
  - Code: `auto_add` lässt OpenRGB-Controller aus, deren `location` VID/PID eines Geräts nennt,
    das ein konfiguriertes natives Backend treibt. Im Log und in `tesserac fx devices` darauf
    hinweisen.

**P5v5-M2 – Nach einem Reset des ITE-Controllers (Aufwachen aus dem Standby, Start oder Scan von OpenRGB) schaltet Tessera die D_LED-Header nicht wieder auf seine Farben** — VERMUTET (Hardware, laut liquidctl), BESTÄTIGT (Tesseras Verhalten: `bug_fusion2_d_led_headers_are_taken_back_after_a_controller_reset`, `bug_fusion2_unchanged_colours_are_shown_again_after_a_controller_reset`)
- **Beleg für den Reset:** liquidctls Guide, entwickelt u. a. auf dem X570 AORUS ELITE: „On
  wake-from-sleep, the ITE controller will be reset and all color modes will revert to fixed
  blue. … should be adapted to also handle resuming from sleep states.“ Ein zweiter, im Code
  belegter Auslöser ist OpenRGBs `ResetController()` (M1).
- **Fundstellen:**
  - `crates/rgb/src/fusion2.rs:818-822`: `32` wird nur gesendet, wenn ein Header neu
    dazukommt (`wanted & !self.strip_bits`). `strip_bits` wird nur in einer neuen Sitzung
    zurückgesetzt.
  - `fusion2.rs:757-769, 841-861`: Farben, die Tessera für gezeigt hält, werden nicht wieder
    gesendet. Es gibt keinen Keepalive und keine periodische Auffrischung.
  - `crates/fx/src/win/render.rs:821-826`: Beim Resume setzt fx nur `suspended` und den Pacer
    zurück. Die Worker merken nichts.
- **Szenario:**
  - Der PC wacht auf. Mit `off_when_idle = true` bekommen die festen Zonen danach neue Farben,
    die D_LED-Header bleiben aber auf dem Effekt des Controllers.
  - Im Test gingen 124 Farbreports an D_LED1, unsichtbar; insgesamt gab es einen einzigen
    `32`-Report, der Status blieb `Connected`.
  - Bei unverändertem Bild bleiben auch die festen Zonen blau: statischer Effekt,
    `off_when_idle = false` oder ein Reset durch OpenRGB.
  - Erst ein Neustart von `tessera-fx` oder eine Änderung von Zonen oder `led_count` heilt das.
  - Wird das Gerät beim Aufwachen neu enumeriert, scheitern die Reports, und der Reconnect
    heilt es. Ob das passiert, ist an Hardware offen.
- **Fix:**
  - Beim Resume (und auf Anforderung) den Zustand der nativen Worker verwerfen: für Fusion 2
    `strip_bits = 0`, `sent = State::default()` und die Zählerklassen neu lesen. Das geht z. B.
    über eine Manager-Methode, die wie `specs_changed` im `tick` ankommt.
  - Zusätzlich robust gegen fremde Eingriffe: `32` und den vollen Zustand in langen Abständen
    erneut senden, etwa alle 2–5 s (wenige Reports).
  - Den Standby in `rgb.md` erwähnen.

### Niedrig

- **P5v5-N1 – `wait_off` bestätigt bei Fusion 2 „schwarz gesendet“, bevor das Schwarz gesendet ist** — BESTÄTIGT (`bug_fusion2_off_is_confirmed_only_after_the_black_was_sent`, 5/5 und 4/5 Runden)
  - **Fundstellen:**
    - `crates/rgb/src/fusion2.rs:1064-1076`: Das Schwarz läuft über `show()`. Liegt das letzte
      Update weniger als 33 ms zurück, wird es nur vorgemerkt (`fusion2.rs:764-767`).
    - `worker.rs:851-854` ruft danach `off_sent()` auf.
    - `manager.rs:270-274` verspricht „has been sent the black“. fx verlässt sich vor dem
      Standby darauf (`render.rs:835-847`, „waits up to 0.4 s until the black was sent“ in
      `rgb.md:176`).
  - **Folge:** Das Schwarz kommt bis zu 33 ms nach der Bestätigung. Friert der Standby den
    Worker in diesem Fenster ein, bleibt das Board in Tesseras Farben. HyperX macht es richtig
    (`hyperx.rs:564-576`: erst warten, dann schreiben).
  - **Fix:** Wie bei HyperX: Im Aus-Pfad bis `last_write + MIN_INTERVAL` schlafen
    (`ctx.sleep_until`) und dann sofort schreiben.
- **P5v5-N2 – Der 5702 nimmt bis 1024 LEDs pro Header; OpenRGB begrenzt IT57xx auf 256** — BESTÄTIGT (Code, `bug_fusion2_the_5702_drives_at_most_256_leds_per_header`)
  - **Fundstelle:** `crates/rgb/src/fusion2.rs:124-129`: `It8297 | It5702 => 1024`.
  - **Beleg:** OpenRGB `GigabyteRGBFusion2USBController.h`: „IT57xx only supports 256 LED
    strings“ (`RGBFUSION2_57XX_LEDS_MAX`). Alle ARGB_V2-Zonen der 5702-Boards nutzen diese
    Grenze.
  - **Folge:** Bei `led_count` über 256 schreibt Tessera Zählerklasse 3 oder 4 an einen Chip,
    der sie laut OpenRGB nicht kennt. Das ist ein Lichtregister, also ein geringes Risiko; die
    Wirkung ist unbekannt. Die Doku (`rgb.md:238, 676`) nennt 1024 und 256 nur für 5711 und 8950.
  - **Fix:** `It5702 => 256`; Doku und Validierungshinweis anpassen.
- **P5v5-N3 – Doku- und Merge-Reste** — BESTÄTIGT (Lektüre)
  - `docs/rgb.md:1079-1083` und `1102-1106`: derselbe Absatz zweimal. Der Fusion-2-Punkt
    (`1084-1100`) steht außerhalb der Liste „More tips“. Dazu holprige Umbrüche in
    `rgb.md:150-152, 175`, `hid.rs:1-4` und `lib.rs:12-15`.
  - `README.md:43-47`: Die Liste der nativen Treiber nennt die HyperX-Mikrofone nicht.
  - `docs/configuration.md:1155`: `match` nennt Fusion 2 nicht, obwohl `rgb.md:235` es tut.
  - `rgb.md:597-599` sagt, nur die Collection mit Usage-Page `ff90` auf Interface 0 werde
    geöffnet. `hyperx.rs:216-218` nimmt aber jede Hersteller-Page ab `0xFF00` auf Interface 0
    mit Feature-Reports über 64 Byte. `ff90` wird nur bevorzugt (wie bei OpenRGB, das
    Interface 0 ohne Usage-Page öffnet). Am Rechner des Auftraggebers gibt es dort nur `ff90`.
  - „The audio device is never opened“ (`rgb.md:599`) gilt für Lesen und Schreiben. Beim
    Auflisten wird seine HID-Collection ohne Zugriffsrechte geöffnet, und ihre Namen werden
    gelesen; harmlos, aber so genauer beschrieben.
  - Die Quellen zu Fusion 2 (`rgb.md:1097-1100`) nennen keine Lizenzen (OpenRGB
    GPL-2.0-or-later, liquidctl GPL-3.0-or-later). Bei HyperX steht das.
  - **Fix:** Merge-Reste entfernen, README und `configuration.md` ergänzen, die zwei Sätze
    präzisieren.

**Hinweise ohne Abzug:**
- Die Keepalive-Lücke von einmal 88 ms trat auf dem belasteten Rechner des Auftraggebers auf,
  sonst lag sie bei höchstens 48 ms. Das Timeout des Mikrofons ist unbekannt (Prüfliste). Falls
  es nahe 50 ms liegt, kann es selten kurz flackern. Ein Thread mit erhöhter Priorität oder ein
  kürzeres Intervall wären dann die Abhilfe.
- OpenRGB schaltet beim Start Lamp Array (`48 00`, falls Support-Bit `02`) und Beat (`31 00`)
  ab. Tessera sendet das bewusst nicht (vielleicht persistent) und weist auf Dynamic Lighting hin.
  Ist der Controller im Beat-Modus, wirken Tesseras Farben vermutlich nicht. Das wäre in die
  Prüfliste aufzunehmen.
- `Info::parse` (`fusion2.rs:296-311`) nimmt jede 64-Byte-Antwort mit `CC`/`00` an. liquidctl
  prüft zusätzlich `data[1] == 0x01`. Bei einer unsinnigen Antwort würde Tessera unsinnige
  Zählerklassen später „zurückschreiben“. Das ist unwahrscheinlich und betrifft nur ein
  Lichtregister.
- Die festen Zonen werden beim Beenden dunkel, weil ihr Effekt nicht lesbar ist. Das ist
  vertretbar und dokumentiert.

## Was nur an echter Hardware prüfbar bleibt

Vorher am Rechner des Auftraggebers **SignalRGB beenden**: Es läuft derzeit und steuert beide
Geräte selbst. Dann mit `TESSERA_LOG=tessera_rgb=debug,info`:

- **QuadCast S (`03f0:028c`):**
  - Reihenfolge Header/Farben: Hängen die Farben einen Frame hinterher?
  - Timeout des Mikrofons und Flackern bei 40 ms.
  - Rückkehr zur eigenen Beleuchtung beim Beenden.
  - Ungestörte Aufnahme beim Streamen.
  - Verhalten nach dem Standby.
- **Fusion 2 am X570 AORUS ELITE:**
  - Info-Antwort, Firmware und Farbfolgen der Header.
  - Welche feste Zone was beleuchtet (LED1 I/O-Cover, LED2 LED_CPU, LED4 PCIe, LED5 LED_C1/C2).
  - Ob die Header Tesseras Farben ohne Keepalive halten.
  - Ob die Zählerklassen ein Ausschalten überdauern.
  - Verträgliche Rate: 270 Reports pro Sekunde mit zwei kurzen Strips.
  - Der Zustand nach dem Standby (M2) und nach einem Start von OpenRGB (M1).
  - Was die festen Zonen nach dem Beenden und nach Aus/Ein zeigen.
- **Mit OpenRGB für RAM und Grafikkarte:**
  - Bleibt das Bild ruhig, wenn die beiden Detektoren in OpenRGB aus sind?
  - Was passiert mit ihnen an (M1)?

## Was für eine höhere Note nötig wäre

1. **P5v5-M1:**
   - Doku: OpenRGB-Detektoren abschalten statt OpenRGB schließen.
   - `auto_add` überspringt OpenRGB-Controller, deren `location` ein nativ getriebenes Gerät
     nennt.
   - Meinen Test übernehmen.
2. **P5v5-M2:**
   - Die nativen Worker beim Resume neu aufsetzen lassen (Fusion 2: Header-Modus, Zustand und
     Zählerklassen neu).
   - Optional `32` und den Zustand selten auffrischen.
   - Meine zwei Tests übernehmen.
3. **P5v5-N1:** Das Schwarz bei Fusion 2 im Aus-Pfad sofort senden (wie HyperX).
4. **P5v5-N2:** 5702 auf 256 LEDs begrenzen.
5. **P5v5-N3:** Die Merge-Reste in `rgb.md` beseitigen, README und `configuration.md`
   ergänzen.
6. **Offen aus Versuch 4:**
   - P5v4-N1 betrifft jetzt die H115i Platinum des Auftraggebers.
   - P5v4-N2: doppelte Namen ablehnen; gilt auch für die neuen Backends.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Stärke der Umsetzung gegen die
  bestätigten und vermuteten Fehler abgewogen und dann gewichtet gemittelt (8.445).
- **Stark:**
  - Beide Treiber sind protokolltreu, byte-genau gegen drei öffentliche Quellen geprüft.
  - Nachweislich gehen nur Lichtbefehle an die Geräte, auch über zufällige Konfigurationen und
    Fehlerpfade.
  - Das Audiogerät wird nie angesteuert.
  - Die Rückgabe beim Beenden ist sorgfältig gelöst.
  - Last und Rate sind gemessen niedrig.
- **Warum nicht höher:**
  - M1 trifft genau die Konfiguration, die der Auftraggeber am 15.10.2026 festgelegt hat (RAM
    und Grafikkarte über OpenRGB, Mikrofon und Mainboard nativ). Mit den Standardeinstellungen
    beider Programme werden beide Geräte doppelt angesteuert, und die Doku gibt dafür eine
    Anweisung, die der Auftraggeber nicht befolgen kann.
  - M2 lässt die D_LED-Header nach dem Aufwachen bis zum Neustart von `tessera-fx` auf dem
    Effekt des Controllers stehen. Dafür reicht ein alltäglicher Standby, wenn sich der
    Controller, wie liquidctl für genau dieses Board beschreibt, zurücksetzt.
  - Dazu kommen drei niedrige Befunde, und P5v4-N2 reicht in die neuen Backends.
- **Warum nicht niedriger:**
  - Kein Befund kann ein Gerät beschädigen, Firmware, Flash oder Kalibrierung berühren oder die
    Aufnahme stören.
  - M1 lässt sich in der Doku sofort umgehen, und für M2 ist der Weg zur Behebung klein.
  - Die Doku sagt ehrlich, was an Hardware ungeprüft ist.
- **Ergebnis:** Der gewichtete Mittelwert ist 8.4 und liegt unter der Schwelle von 8.5, also
  **NICHT BESTANDEN**.

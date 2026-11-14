# Review Phase 5 – Animierte Wallpaper und RGB (Versuch 12, Nachtrag: Gerätestatus)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Geprüft wird `b27f66c` auf `dev` („device status with cause, retry and WLED reachability
check“). Der Auftrag: ein Status je RGB-Gerät, der zeigt, ob es läuft, und wenn nicht, ob die
Ursache im Netz bzw. Gerät liegt oder bei Tessera. Am konkreten WLED-Fall des Auftraggebers
(schwaches WLAN) kommen dazu: die gelernte LED-Zahl bleibt über Neuverbindungen erhalten, die
HTTP-Frist beträgt 3 s und das Rückgabe-Frame wird dreimal gesendet.

Kriterien und Gewichte sind dieselben wie in Versuch 3 bis 11. Am Produktcode habe ich nichts
geändert. Meine Tests liegen in `review-tests/phase-5-attempt-12.rs` und
`review-tests/phase-5-attempt-12-roccat.rs`. Ausgeführt habe ich sie vorübergehend als
`crates/rgb/src/tests/review_p5a12.rs` bzw. als Kindmodul von `tests/roccat.rs`; danach ist
alles zurückgesetzt.

**Ergebnis:** Die Anforderungen sind vollständig und sauber umgesetzt.

- Jeder Fehler wird dort eingeordnet, wo er entsteht (`Problem` → `Cause`). Nur `Internal`
  belastet Tessera.
- Der Erreichbarkeitstest für WLED läuft in einem eigenen Thread und verzögert nie ein Frame. Er
  hat Backoff, setzt aus, solange die LEDs aus sind, und entprellt `live`/`lip` über zwei Prüfungen.
- `status_generation` ändert sich nicht mit jedem Frame (gemessen).
- IPC, `tesserac fx rgb-status`/`rgb-retry` sowie Punkt, Zeile, Details und „Retry now“ in den
  Einstellungen sind vorhanden. Doku und CHANGELOG stimmen.

Abzüge gibt es für eine falsche Zuordnung bei QMK-`layout_file`-Fehlern (betrifft die Tastatur
des Auftraggebers) und für vier kleinere Unschärfen im Status.

## Prüfung im Einzelnen

| Bereich | Befund |
|---|---|
| Einordnung Netz | `net::resolve` → `NameNotResolved`. `connect_error`: Absage → `Refused`, Timeout/unerreichbar → `Unreachable`, Timeout auf Loopback → `Refused` (wie bisher). HTTP: Timeout/E/A → `Unreachable`, kaputte Antwort → `Protocol`, URL → `Config`. Richtig. |
| Einordnung OpenRGB | Zeitüberschreitung/geschlossen → `NoReply`, Verbindungsabbruch → `Unreachable`, fehlender Controller/fehlende Zone → `Config`. Richtig. |
| Einordnung USB | `usb_problem` (Win32 2/3/1167/433 → `NotFound`, 5/32/170 → `InUse`) beim Senden von QMK und Roccat; Roccat beim Öffnen mit `InUse` nur, wenn nicht alle `NotFound` sind. Corsair und Fusion 2 melden Handshake-Fehler pauschal als `NoReply` (P5v12-N5). QMK `layout_file` falsch (P5v12-M1). |
| Tessera belastet | nur Thread-Start, UDP-Socket, Socket-Einrichtung, HID-Aufzählung, `ExitGuard`: zu Recht. |
| WLED-Prüfung | eigener Thread, `PROBE_POLL` 50 ms nur solange er läuft. Abbruch über `cancel` beim Drop der Sitzung; `HttpClient` prüft ihn nur beim Verbindungsaufbau, ein Lesen endet spätestens nach 3 s (ohne Abzug). `lip` wird mit `local_addr` des verbundenen UDP-Sockets verglichen, das ist die Adresse, die WLED sieht. |
| `since` | neu bei Wechsel von Zustand oder Problem, nicht bei neuem Text gleicher Art (getestet). Bei flatternden Verbindungen irreführend (P5v12-N2). |
| Retry | ein fehlgeschlagenes Warten endet sofort und der Backoff fängt neu an; eine laufende Verbindung wird neu geöffnet. Ohne Namen: nur Worker mit Problem. Für Geräte ohne Worker passiert nichts, die Antwort sagt trotzdem „tries to connect again“ (P5v12-N3). |
| IPC | `RgbRetry { device }`: der Name wird gekürzt, leer heißt „alle“, unbekannte Namen und RGB aus ergeben `error`. Ändert keine Einstellung (getestet). |
| Einstellungen | Abfrage alle 3 s nur bei Fokus und vorhandenen Geräten. Keine doppelte Anfrage (`queued`, `rgb_pending`); nach „Retry now“ `ask_soon`. Die egui-IDs hängen am Index (beim Umsortieren wandert der Aufklappzustand mit, ohne Abzug). |
| Last | `last_frame` ist ein `AtomicU64` außerhalb der Sperre. Die Telemetrie liest `devices()` ohnehin im Telemetrie-Takt. |

**Ausgeführt:**

- `cargo +1.97.0 fmt --all -- --check` und `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings`:
  sauber.
- `cargo +1.97.0 test -p tessera-rgb -p tessera-fx -p tessera-cli -p tessera-settings -p tessera-ipc`:
  alle grün (rgb 266, settings 378, fx 240 …).
- Meine Tests: 2 grün (`ok_p5a12_frames_do_not_bump_the_status_generation`,
  `ok_p5a12_retry_of_a_misconfigured_device_asks_nobody`), 3 rot (Befunde M1, N1, N2).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.6 | Netz, OpenRGB und WLED sind richtig eingeordnet; Tessera wird nur für eigene Fehler genannt. Die WLED-Prüfung ist sauber entkoppelt. **Abzüge:** M1 (QMK-`layout_file` als Gerätefehler), N1 (veraltetes „Not answering“), N2 (flatternde Verbindung), N4 (grün nach Retry). |
| Feature-Vollständigkeit | 20 % | 9.2 | Alle sieben Backends, IPC, CLI, Einstellungsseite mit Punkt, Details und Retry, Punkt auf der Canvas. Dazu die drei WLED-Änderungen. |
| Testqualität & Abdeckung | 15 % | 8.9 | **Gut:** Mock-Tests für die WLED-Prüfung (stumm, verweigert, nicht live, fremde Quelle, Karenzzeit, aus), Retry, Zählung, LED-Zahl, drei Rückgabe-Frames, UI-Klick. **Lücken:** keine Einordnung von QMK-, Corsair- und Fusion-2-Öffnungsfehlern, kein Flattern, kein Zustand „aus“ nach einer Warnung. |
| Performance / geringe Last | 10 % | 9.3 | Kein Generationssprung je Frame, kein zusätzliches Abfragen außer der WLED-Prüfung mit Backoff, Einstellungen alle 3 s nur bei Fokus. |
| Codequalität | 10 % | 9.0 | `Failure`/`Problem`/`Cause` sind klar getrennt. Der Text kommt aus einer Quelle (`summary`) für CLI und Einstellungen. Gute Kommentare. |
| Dokumentation | 10 % | 9.1 | `docs/rgb.md` mit Tabelle aller Zustände, Zeiten der Prüfung und Retry. `docs/ipc.md` und `docs/cli.md` (generiert) stimmen, der CHANGELOG ist genau. |

**Rechnung:**
0.35 × 8.6 + 0.20 × 9.2 + 0.15 × 8.9 + 0.10 × 9.3 + 0.10 × 9.0 + 0.10 × 9.1
= 3.010 + 1.840 + 1.335 + 0.930 + 0.900 + 0.910 = **8.925 ≈ 8.9**

## Status der früheren Befunde

| Befund | Status | Beleg |
|---|---|---|
| P5v11-N1: `Conn::recv` liest nach der Frist ohne Grenze | **BEHOBEN** (laut Code, nicht erneut gemessen) | `4454136`; `crates/rgb/src/openrgb/mod.rs:583-599` (`Wait::over`: nach der Frist genau ein Lesen, dann `parse`). |
| P5v4-N3: unbekannte Geräte-IDs an `0c04` | nicht Gegenstand | – |

## Gefundene Probleme

### P5v12-M1 (Mittel, Test rot): QMK-`layout_file`-Fehler werden dem Gerät zugeschrieben

- `crates/rgb/src/qmk.rs:534`: `read_layout_file` nutzt `WorkerError::failed`, also
  `Problem::Protocol`. Eine fehlende oder kaputte Datei erscheint deshalb als „Protocol error ·
  the device or its settings – not Tessera“ mit dem Hinweis „firmware or version“.
- `qmk.rs:462` (Datei passt nicht zur LED-Zahl der Tastatur) landet in `problems` und wird bei
  `qmk.rs:367` zu `NoReply`, also „Not responding … stopped replying“.
- Beides ist ein Fehler in Tessera's Konfiguration (`Problem::Config`). Anforderung 4 verlangt
  genau diese Unterscheidung, und die GMMK des Auftraggebers mit SignalRGB-Firmware nutzt
  `layout_file`.
- **Beleg:** `bug_p5a12_a_missing_layout_file_is_blamed_on_the_device`: `problem: Some(Protocol)`,
  `cause: Device`.
- **Korrektur:** `Problem::Config` für `read_layout_file` und für die Abweichung der LED-Zahl
  (z. B. als eigener Fehler, der nicht in `problems` landet). Dazu ein Test.

### P5v12-N1 (Niedrig, Test rot): „Not answering“ bleibt stehen, während die LEDs aus sind

- `wled.rs:364`: Während `off` startet keine Prüfung. Die letzte Warnung (`wled.rs:456`) bleibt
  deshalb unbegrenzt stehen, mit dem Text „Tessera keeps sending“, obwohl nichts gesendet wird.
- **Beleg:** `bug_p5a12_not_answering_stays_while_off`: 1,5 s nach `all_off` gilt weiter
  `Some(Unreachable)`.
- **Korrektur:** beim Wechsel auf „aus“ das Problem der Prüfung löschen oder als „nicht geprüft“
  kennzeichnen.

### P5v12-N2 (Niedrig, Test rot): Eine flatternde Verbindung setzt `since` und `attempts` jedes Mal zurück

- `worker.rs:1072-1074`: Jedes erfolgreiche `open` setzt `attempts = 0` und den Zustand
  „Connected“; jeder Fehler danach setzt `link_since` neu (`worker.rs:792`).
- Folgen bei einem Gerät, das öffnet und sofort scheitert:
  - Der Status zeigt dauerhaft „since 1 s, 1 failed attempt“.
  - Ist früher einmal ein Frame durchgekommen (`last_frame` gesetzt), bleibt es nach
    `status.rs:249-253` für immer gelb „Reconnecting“ statt rot, weil `since` nie älter als
    60 s wird.
- **Beleg:** `bug_p5a12_a_flapping_connection_stays_reconnecting` (Roccat, jeder LED-Bericht
  scheitert): über 4 s 1160 × „failed“, höchstens 1 Versuch, `since` stets jünger als 1,1 s.
- **Korrektur:** `attempts`/`since` erst nach einer stabilen Verbindung (`connection_stable`)
  zurücksetzen.

### P5v12-N3 (Niedrig): „Retry now“ für Geräte ohne Worker verspricht etwas, das nicht passiert

- `crates/settings/src/device_layout.rs:261`: `can_retry` ist für jedes `failed` wahr, also auch
  für `Config`-Fehler wie einen fehlenden `host`.
- `crates/fx/src/service.rs:1447` antwortet „'No host' tries to connect again now“, aber
  `DeviceManager::retry` fragt 0 Worker (`ok_p5a12_retry_of_a_misconfigured_device_asks_nobody`).
- **Korrektur:** den Knopf bei `Config`/`Internal` ohne Worker ausblenden; ehrlicher antworten.

### P5v12-N4 (Niedrig): Nach „Retry now“ auf ein nicht antwortendes WLED ist der Punkt einige Sekunden grün

- „Retry now“ öffnet die Sitzung neu; `worker.rs:1074` setzt `Connected` ohne Problem.
- Die erste Prüfung folgt erst nach `first` (4 s) plus Frist (3 s). Die Einstellungen fragen
  nach `ask_soon` sofort und zeigen grün „Connected“, also scheinbaren Erfolg. Das ist genau der
  WLAN-Fall des Auftraggebers.
- **Korrektur:** das Problem der Prüfung bis zur ersten Antwort der neuen Sitzung behalten oder
  den Zustand „Prüfung läuft“ zeigen.

### P5v12-N5 (Niedrig): Corsair und Fusion 2 melden Öffnungsfehler pauschal als „Not responding“

- `corsair.rs:507` und `fusion2.rs:1111` fassen alle Handshake-Fehler zu `NoReply` (Ursache
  „Gerät“) zusammen.
- Hält iCUE oder RGB Fusion das Gerät, wäre `InUse` („another program“) richtig.
  `usb_problem` steht dafür bereit (wie bei Roccat).

### Hinweise ohne Abzug

- Der Prüf-Thread wird nicht gejoint. `cancel` wirkt nur beim Verbindungsaufbau, ein laufendes
  Lesen endet nach höchstens 3 s.
- `rgb_retry` ohne Namen zählt nur `failed` oder `connected` mit Problem;
  `Shared::has_problem` nimmt auch Statusfehler hinzu. Die Zahl in der Antwort kann deshalb
  abweichen.

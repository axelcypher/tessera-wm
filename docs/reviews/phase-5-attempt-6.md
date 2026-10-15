# Review Phase 5 – Animierte Wallpaper und RGB (Versuch 6, Nachprüfung)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Dieser Versuch prüft die Korrekturen zu Versuch 5. Kriterien, Gewichte, Aufbau und Strenge
sind dieselben wie in Versuch 3 bis 5. Geprüft wurde der Korrektur-Commit `833aea5` „RGB: native
drivers next to OpenRGB, set-up after standby, review fixes“ (gemergt in `7e6e7d7`), also
`git diff 833aea5^ 833aea5`. Gelesen wurde er im Kontext von `crates/rgb` auf `dev`, Stand
`ca45bf2`. Seit dem Merge kamen auf `dev` nur Review-Dateien der Phasen 8 und 9 dazu; `crates/rgb`
ist seit `833aea5` unverändert.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in `review-tests/phase-5-attempt-6.rs`.

**Was gut gelungen ist:**

- **P5v5-M1 ist im Code und in der Doku gelöst.**
  - `spec::plan` gibt OpenRGB-Workern eines Servers auf diesem PC die Liste der nativ
    konfigurierten Geräte mit (`Settings.native`). `openrgb::derive` lässt deren Controller bei
    `auto_add` aus und meldet sie als `disabled` mit Warnung.
  - Erkannt wird an VID:PID im `location`, groß und klein geschrieben, auch mit `&ColNN`. Mein
    Test mit zwölf Location-Formaten ergibt keinen falschen Treffer:
    - Ausgelassen werden QuadCast S (`028c` und das von OpenRGB zusätzlich gelistete `0294`),
      X570 AORUS ELITE, H115i Platinum und Kone Aimo 16K.
    - Hinzugefügt werden RTX 2070 SUPER und Trident Z Neo, beide über I2C. Ebenso hinzugefügt
      werden „Gigabyte RGB Fusion 2 GPU/SMBus“ (I2C; der Name allein zählt nur bei HID ohne
      IDs), eine K70 RGB Platinum, ein Bluetooth-HID-Pfad (`_VID&0002…`) und ein
      `USB:`-Location.
  - Ein ausdrücklich konfiguriertes `openrgb`-Gerät darf einen solchen Controller weiter nutzen.
  - Der neue Abschnitt „Native drivers next to OpenRGB and SignalRGB“ beschreibt den Weg, den der
    Auftraggeber gehen kann: die Detektoren in OpenRGB abhaken und neu scannen. Die Verweise in den
    Geräteabschnitten und in der Fehlertabelle sind angepasst.
- **P5v5-M2 ist zweifach gelöst.**
  - `DeviceManager::resumed()` lässt alle USB-Worker neu öffnen (`Ended::Reopen`), ohne vorherige
    Rückgabe. Danach geht das letzte Frame raus, bei ausgeschalteten LEDs Schwarz.
  - Fusion 2 sendet zusätzlich alle 2 s alles erneut, solange Frames kommen (`forget`). fx
    schickt auch bei stehendem Bild 2 Frames pro Sekunde, die Auffrischung läuft also dauerhaft.
  - Doppelte Resume-Ereignisse sind abgefangen:
    - fx ruft `resumed()` nur nach einem vorausgegangenen Suspend auf (`render.rs:1018`).
    - Mehrere Anforderungen vor dem nächsten Durchlauf des Workers ergeben ein einziges
      Neuöffnen; gemessen: zwei Aufrufe, einmal geöffnet.
- **Die Sicherheit der Hardware bleibt gewahrt.**
  - Auffrischung und Neuöffnen nutzen ausschließlich die bisherigen Befehle: `60`, `32`, `34`
    (nur angehobene Klassen), `20`–`27`, `28` und `58`/`59`. Neu ist keiner.
  - Mein Test am Board des Auftraggebers:
    - keine Verletzung;
    - `32 00` (Rückgabe der Header) genau einmal, am Ende;
    - jedes `34` während des Laufs schreibt die angehobene Klasse, keines eine kleinere; beim
      Beenden kommt die alte zurück;
    - nach einem Resume bei ausgeschalteten LEDs geht nur Schwarz raus. Die Register, die nicht
      zum Layout gehören (LED3, LED6–LED8), bleiben unberührt.
  - Der Zufallstest des Vorgängers läuft weiter grün. Seine Lockerung für LED7 ist richtig:
    OpenRGBs `GigabyteFusion2USB_Devices.cpp` gibt dem Z390 AORUS XTREME (Layout 13)
    `common_dled1_dled2_zone` auf `HDR_D_LED1` und `common_chip_acc_7_zone` auf `LED7`. Dort ist
    LED7 also eine feste Zone, kein Effektregister eines D_LED-Headers. Für das X570 AORUS ELITE
    bleiben LED6 und LED7 verboten.
- **Die Last der Auffrischung ist gering** (gemessen am Board des Auftraggebers: feste Zonen,
  D_LED1 mit 30, D_LED2 mit 24 LEDs):
  - stehendes Bild: 40 Reports in 8,2 s, also 4 Auffrischungen mit genau 10 Reports. Die Doku
    nennt „about ten“.
  - bewegter Effekt: 1 109 Reports in 4,2 s (264/s; Versuch 5: 270/s), davon 2 Modus-Reports.
  - aus: 0 Reports in 3 s.
- **Kleine Befunde sauber behoben:**
  - N1: `show_now` wartet `MIN_INTERVAL` ab und schreibt dann sofort.
  - N2: 5702 auf 256 LEDs; Validierung, Schema und Doku sind angepasst.
  - P5v4-N1: Platinum wiederholt nach 50 ms, CoolIT nach `MIN_INTERVAL`, pro LED.
  - P5v4-N2: Claim über den Gerätepfad, auch gegen denselben Namen; `waits_for` für alle
    ausscheidenden Worker desselben USB-Backends; Warnung bei doppelten Namen.
  - P12-M1: `DeviceStatus.controller`, `found_controllers` nur über automatisch hinzugefügte
    Einträge, „Name #2“ → `match = "Name"`.
- **Die Reviewer-Tests sind übernommen**, beide Anpassungen sind begründet und weichen nichts auf
  (siehe „Prüfung der übernommenen Tests“).

**Was neu gefunden wurde:** drei niedrige Befunde, kein mittlerer.

- **P5v6-N1:** Nach einem Neuöffnen ohne Gerät (Neu-Enumeration nach dem Aufwachen) wartet der
  Worker mit dem Backoff aus der Startphase, bis zu 30 s statt 1 s.
- **P5v6-N2:** Lücken der Native-Erkennung:
  - QMK mit Text-`match` wird nicht erkannt.
  - Ein Text-`match` bei HyperX lässt jedes HyperX-Mikrofon aus.
  - „Same PC“ heißt nur Loopback, und das steht nicht in der Doku.
- **P5v6-N3:** Umbruchreste in Kommentaren (`lib.rs:62`, `manager.rs:149-151`).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.9 | **Gut gelöst:** <ul><li>M1: Native Geräte werden an VID:PID erkannt, ohne falsche Treffer bei I2C, Bluetooth und `USB:` (12 Formate).</li><li>M2: Neuöffnen nach dem Resume und Auffrischung alle 2 s. Doppelte Ereignisse ergeben ein Neuöffnen; bei ausgeschalteten LEDs geht nur Schwarz raus.</li><li>Nur Lichtbefehle, kein `32 00` während des Laufs, angehobene Klassen bleiben angehoben (eigene Tests).</li><li>Kein Deadlock: Resume während eines Worker-Wechsels, rot nach 0,26 s, Beenden in 51 ms. Die Wartezeit auf Vorgänger ist gemeinsam begrenzt (`worker.rs:997-1005`). Ein neuer Worker wartet nur auf ältere, ausscheidende; ein Zyklus ist nicht möglich.</li><li>20 Neuöffnungen am QuadCast S ohne halben Frame.</li><li>N1, N2, P5v4-N1 und P5v4-N2 sind behoben.</li></ul> **Abzüge:** <ul><li>P5v6-N1: Der Backoff wird nach einem Neuöffnen nicht zurückgesetzt.</li><li>P5v6-N2: QMK mit Text-`match` wird nicht erkannt.</li><li>Ob das erneute `32` alle 2 s an echter Hardware flackert, ist offen; es steht in der Prüfliste.</li></ul> |
| Feature-Vollständigkeit | 20 % | 8.8 | **Neu:** <ul><li>Die Konfiguration des Auftraggebers ist jetzt vorgesehen: RAM und Grafikkarte über OpenRGB, Mikrofon und Mainboard nativ.</li><li>`tesserac fx devices` und das Log nennen OpenRGB-Controller, die noch an nativ getriebenen Geräten hängen.</li><li>Alle USB-Geräte werden nach dem Standby neu eingerichtet.</li><li>P12-M1: Der Layout-Editor bietet nur echte Funde an.</li></ul> **Fehlt oder begrenzt:** <ul><li>Erkennung bei QMK nur mit `vid:pid`-`match`.</li><li>Ein OpenRGB-Server über die LAN-Adresse des eigenen PCs gilt als entfernt (P5v6-N2).</li><li>Lamp Array und Beat werden weiterhin nicht abgeschaltet; das steht jetzt in der Prüfliste.</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.8 | **Gut:** <ul><li>Alle Reviewer-Tests sind übernommen und grün.</li><li>Neue reguläre Tests: Resume bei Fusion 2 und Roccat, Auffrischung mit Report-Zählung, `wait_off` über 5 Runden, verlorene Antworten bei Platinum und CoolIT, eine Maus pro Sitzung (gleicher Name, geändertes `match`), Native-Erkennung in `derive`, doppelte Namen in der Validierung, P12-M1.</li><li>Die zwei Anpassungen der Reviewer-Tests sind belegt (siehe unten).</li></ul> **Lücken:** <ul><li>Kein regulärer Test für ein Resume bei ausgeschalteten LEDs, für ein Neuöffnen ohne Gerät (N1) oder für ein Resume am Mikrofon.</li><li>Kein Test für `is_local`.</li></ul> |
| Performance / geringe Last | 10 % | 9.0 | <ul><li>Auffrischung: 10 Reports alle 2 s bei stehendem Bild, gemessen.</li><li>Bewegt: 264 Reports/s, praktisch unverändert gegenüber Versuch 5.</li><li>Aus: 0 Reports, keine Auffrischung.</li><li>Neuöffnen nur bei einem Resume, gebündelt.</li></ul> **Kleinigkeit:** <ul><li>Jede Auffrischung blockiert den Fusion-Worker 50 ms (`MODE_SETTLE`, `fusion2.rs:867`). Andere Geräte laufen in eigenen Threads, das ist harmlos.</li></ul> |
| Codequalität | 10 % | 8.8 | <ul><li>`Ended::{Stopped, Reopen}` macht den Ablauf von `run` klar.</li><li>`forget`/`showing`/`show_now` sind schmal.</li><li>`waits_for` und `is_usb` liegen an einer Stelle.</li><li>`NativeDevice` ist vom OpenRGB-Code getrennt.</li><li>Die Statusschlüssel sind sauber getrennt (`StatusKey::Native`).</li></ul> **Kleinigkeiten:** <ul><li>Die Namensheuristik in `has_name` (`spec.rs:119-140`) ist pro Backend handgeschrieben; sie greift nur bei HID ohne IDs, unter Windows praktisch nie.</li><li>Umbruchreste (P5v6-N3).</li></ul> |
| Dokumentation | 10 % | 8.8 | **Gut:** <ul><li>Der neue Abschnitt (`rgb.md:412-446`) ist praxisnah und stimmt mit dem Code überein.</li><li>Standby (`rgb.md:248-253`) und die Auffrischung (`rgb.md:897-903`) sind beschrieben, die Zahl „about ten“ ist gemessen richtig.</li><li>Die Lizenzen sind ergänzt, die Merge-Reste aus Versuch 5 sind weg.</li><li>„Nur `ff90`“ ist an den Code angepasst und begründet.</li><li>README, `configuration.md`, Schema und CHANGELOG sind vollständig.</li></ul> **Ungenau:** <ul><li>„Same PC“ ist nicht erklärt (nur `localhost`, `127.x`, `::1`).</li><li>Dass QMK nur mit `vid:pid`-`match` erkannt wird, fehlt (P5v6-N2).</li></ul> |

**Rechnung:**
0.35 × 8.9 + 0.20 × 8.8 + 0.15 × 8.8 + 0.10 × 9.0 + 0.10 × 8.8 + 0.10 × 8.8
= 3.115 + 1.760 + 1.320 + 0.900 + 0.880 + 0.880 = **8.855 ≈ 8.9**

## Status der früheren Befunde

| Befund | Status | Beleg |
|---|---|---|
| **P5v5-M1** Doppelte Ansteuerung mit OpenRGB | **BEHOBEN** | <ul><li>`openrgb/mod.rs:105-116` (`native`), `:303-356` (Auslassen, Warnung).</li><li>`spec.rs:340-366` (nur lokaler Server).</li><li>Der Reviewer-Test `bug_a_natively_driven_microphone_is_not_driven_again_through_openrgb` ist grün: 0 Updates an OpenRGB für das Mikrofon.</li><li>Mein `ok_native_detection_location_formats`: 5 ausgelassen, 7 hinzugefügt, alle richtig.</li><li>Doku: `rgb.md:412-446`.</li><li>Restlücken siehe P5v6-N2.</li></ul> |
| **P5v5-M2** Kein Neuaufsetzen nach einem Reset | **BEHOBEN** | <ul><li>`manager.rs:311-319` (`resumed`), `worker.rs:827-832` (`Ended::Reopen`), `render.rs:1014-1023`.</li><li>`fusion2.rs:777-782` (`forget`), `REFRESH` = 2 s.</li><li>Reviewer-Tests grün, dazu `a_reset_controller_is_set_up_again_when_the_pc_wakes_up` und `the_mouse_is_taken_over_again_when_the_pc_wakes_up`.</li><li>Meine Tests: Resume bei ausgeschalteten LEDs, mehrfacher Resume mit Worker-Wechsel, angehobene Klasse nach dem Reset.</li><li>Rest: P5v6-N1.</li></ul> |
| **P5v5-N1** `wait_off` zu früh | **BEHOBEN** | `fusion2.rs:804-820` (`show_now`). Reviewer-Test grün, dazu `off_is_confirmed_after_the_black_was_sent` (5 Runden). |
| **P5v5-N2** 5702 bis 1024 LEDs | **BEHOBEN** | <ul><li>`fusion2.rs` `max_leds`: `It5702 => 256`.</li><li>Validierung: Die Meldung nennt 256 für 5702, 5711 und 8950. Die harte Grenze bleibt 1024, weil der Chip erst zur Laufzeit bekannt ist; dann lehnt `assign` 257 ab (Test).</li></ul> |
| **P5v5-N3** Doku-/Merge-Reste | **BEHOBEN** | <ul><li>Der doppelte Absatz und der Listenpunkt außerhalb der Liste sind weg; README nennt HyperX, `configuration.md` nennt Fusion 2 bei `match`.</li><li>Lizenzen (GPL-2.0-or-later, GPL-3.0-or-later) und das Lesedatum sind ergänzt.</li><li>„Nur `ff90`“ beschreibt jetzt den Code (`ff90` bevorzugt, sonst eine Hersteller-Page auf Interface 0, wie OpenRGB), ebenso das Öffnen des Audiogeräts ohne Zugriffsrechte beim Auflisten. Die Anpassung der Doku statt des Codes ist richtig: Am Rechner des Auftraggebers gibt es dort nur `ff90`, und OpenRGB öffnet Interface 0 ohne Usage-Page.</li><li>Neue kleine Umbruchreste: P5v6-N3.</li></ul> |
| **P5v4-N1** Farbe ohne Antwort gilt als gezeigt | **BEHOBEN** | <ul><li>`corsair.rs` (`retry`, `RETRY` = 50 ms, `tick`/`next_tick`).</li><li>`coolit.rs` (`sent: Vec<Option<Rgb>>`, `pending`).</li><li>Tests `a_colour_without_reply_is_sent_again` (beide Familien, ohne Folgeframe).</li><li>`MAX_MISSED` begrenzt das weiter: Nach drei fehlenden Antworten wird neu verbunden, ein Wiederholungssturm ist also ausgeschlossen.</li></ul> |
| **P5v4-N2** Besitz über Namen | **BEHOBEN** | <ul><li>`hid.rs:335-350`: Ein zweiter Claim schlägt auch mit gleichem Namen fehl.</li><li>`spec.rs:229-235` (`waits_for`), `manager.rs:173-178`.</li><li>Die Validierung warnt bei doppelten Namen.</li><li>Reviewer-Test `bug_two_microphone_devices_…` grün, dazu `one_mouse_is_driven_by_one_session`.</li></ul> |
| **P5v4-N3** Unbekannte Geräte-IDs an `0c04` | **OFFEN**, nicht berührt | Für den Auftraggeber belanglos: Er hat keinen CoolIT-Kühler. |
| **P12-M1** „Found by OpenRGB“ | **BEHOBEN** | <ul><li>`device_layout.rs:303-333` (`found_controllers` über `controller`).</li><li>`without_copy_number` / `new_device`.</li><li>`tests/review_p12a1_found.rs` grün.</li><li>Native, ausgelassene Einträge (`controller: None`) werden nicht angeboten (Test).</li></ul> |

## Prüfung der übernommenen Tests

`crates/rgb/src/tests/review_p5a5.rs` gegen `review-tests/phase-5-attempt-5.rs` (`diff`):

- **Zufallstest, LED7:** Statt `0x25`/`0x26` auf jedem Board sind jetzt die Effektregister der
  D_LED-Header verboten, die das Layout des Boards hat (`0x25 + i`).
  - Für Boards mit D_LED1 und D_LED2, darunter das des Auftraggebers und die generischen Layouts,
    ist das dieselbe Prüfung wie vorher.
  - Beim Z390 AORUS XTREME ist LED7 laut OpenRGB (Layout 13, `common_chip_acc_7_zone`) der
    Chipsatz-Akzent; die Tabelle in Tessera (`fusion2.rs:495-506`) stimmt damit überein.
  - Die alte Fassung war hier falsch, nicht zu streng. Zusätzlich prüft der Test weiter, dass
    jedes `20`–`27` eine feste Zone des Layouts trifft.
- **Reset-Tests mit `REFRESH` + 1 s statt 2 s:** Diese Tests schicken kein Resume-Ereignis,
  sie simulieren einen Reset durch ein fremdes Programm. Dafür ist die Auffrischung die
  Abhilfe, und sie hat eine Periode von 2 s. Mit 2 s Messzeit wäre der Test zeitabhängig
  gewesen. Den Weg über das Resume prüft der neue Test
  `a_reset_controller_is_set_up_again_when_the_pc_wakes_up` mit der Schranke „schneller als
  `REFRESH`“. Nichts ist aufgeweicht.
- Die übrigen Änderungen sind Kommentare und `is_multiple_of`.
- `tests/review_p12a1_found.rs` ergänzt nur das neue Feld `controller` in den Live-Einträgen. Die
  Erwartungen sind die des Reviewers.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

- **P5v6-N1 – Ein Neuöffnen nach dem Aufwachen wartet bei fehlendem Gerät mit dem Backoff aus der Startphase** — BESTÄTIGT (`bug_reopen_after_a_stable_session_starts_with_the_shortest_backoff`: 172–175 ms statt höchstens 100 ms; `fast_timing` hat 20 ms Minimum und 200 ms Obergrenze)
  - **Fundstellen:**
    - `crates/rgb/src/worker.rs:827-832`: `Ended::Reopen` setzt den Backoff nicht zurück.
    - `worker.rs:839-842`: Zurückgesetzt wird er nur im Fehlerzweig, nach einer stabilen
      Sitzung.
    - Der `Backoff` lebt für die ganze Laufzeit des Workers (`worker.rs:805`).
  - **Szenario:**
    - Beim Start scheitert das Öffnen mehrmals, der Backoff wächst bis 30 s. Beispiele: SignalRGB
      hält den Fusion-Controller (die Info-Anfrage bleibt unbeantwortet), oder das Gerät ist
      nach der Anmeldung noch nicht da.
    - Danach läuft die Sitzung stundenlang.
    - Nach dem Standby enumeriert Windows das Gerät gerade neu, und der erste Versuch findet es
      nicht. Der nächste Versuch kommt erst nach bis zu 30 s statt nach 1 s, so lange zeigt das
      Gerät seinen eigenen Effekt.
  - **Fix:** Im Zweig `Ended::Reopen` wie im Fehlerzweig `backoff.reset()` aufrufen, wenn die
    Sitzung länger als `stable_after` lief. Einfacher: dort immer zurücksetzen, denn ein
    Neuöffnen ist kein Fehler.
- **P5v6-N2 – Lücken der Native-Erkennung, und „same PC“ ist nicht erklärt** — BESTÄTIGT (`obs_native_detection_gaps`, `ok_native_list_only_for_local_servers`)
  - **QMK:** `spec.rs:103-117` erkennt eine QMK-Tastatur nur an einem `vid:pid`-`match`. Mit
    einem Text-`match` (`"gmmk"`) oder ohne `match` fügt `auto_add` OpenRGBs Controller derselben
    Tastatur weiter hinzu, ohne Warnung. Die Doku (`rgb.md:433-436`) sagt nur „whose location
    names the USB ids of a device a native backend drives“. Dass das bei QMK ein
    `vid:pid`-`match` voraussetzt, steht dort nicht.
    - Beim Auftraggeber vermutlich folgenlos: OpenRGB erkennt die GMMK mit SignalRGB-Firmware
      wahrscheinlich gar nicht.
  - **Text-`match` bei HyperX** (und analog bei Roccat, Corsair, Fusion 2): Ohne IDs zählt jedes
    Gerät der Modelltabelle des Backends. `match = "duocast"` lässt deshalb auch einen
    QuadCast S aus, den Tessera nicht treibt. Er erscheint als `disabled` mit einer
    irreführenden Warnung. Das lässt sich über ein konfiguriertes `openrgb`-Gerät umgehen.
  - **Lokaler Server:** `spec.rs:149-151` erkennt `localhost`, `127.0.0.0/8` und `::1`. Nicht
    erkannt werden die Langform `0:0:0:0:0:0:0:1`, der eigene Rechnername und die LAN-Adresse des
    eigenen PCs. Dann fehlt die Liste, und `auto_add` fügt die Controller wieder hinzu. Die Doku
    sagt nur „on the same PC“.
  - **Fix:**
    - In `rgb.md` „same PC“ als `127.0.0.1`/`localhost` präzisieren.
    - Für QMK auf einen `vid:pid`-`match` hinweisen; dasselbe in der Warnung bei einem
      Text-`match`.
    - Optional `Ipv6Addr::is_loopback` statt des Literals `"::1"`.
- **P5v6-N3 – Umbruchreste in Kommentaren** — BESTÄTIGT (Lektüre)
  - `crates/rgb/src/lib.rs:62` ist 142 Zeichen lang (Satz zu `resumed` an eine Zeile angehängt).
  - `crates/rgb/src/manager.rs:149-151` bricht mitten im Satz um („A worker“ / „whose thread …“).
  - **Fix:** neu umbrechen.

**Hinweise ohne Abzug:**
- **Flackern durch die Auffrischung** ist nur an Hardware prüfbar.
  - Alle 2 s geht `32` mit denselben Bits raus, dann 50 ms Pause, dann die Farben. Löscht der
    ITE-Controller beim Moduswechsel seinen Puffer, sieht man alle 2 s 50 ms lang Schwarz oder den
    eigenen Effekt.
  - Die festen Zonen bekommen `20`–`27` und `28` erneut. Bei einem statischen Effekt sollte das
    unsichtbar sein.
  - Die Prüfliste nennt beides (`rgb.md` „Needs hardware verification“). Falls es flackert:
    - zuerst die Farben, dann `32`; oder
    - `32` nur beim Neuöffnen und bei geänderten Bits senden und die Farben weiter alle 2 s.
- **Reihenfolge von Resume-Ereignis und USB-Reset.** Das Neuöffnen läuft sofort nach
  `PBT_APMRESUME*`.
  - Setzt sich ein Gerät erst danach zurück und bleibt sein Handle gültig, holt Fusion 2 das per
    Auffrischung nach 2 s nach.
  - Roccat (Host-Modus nur beim Öffnen) und Platinum (Farben nur bei Änderung) dagegen erst beim
    nächsten Fehler oder Farbwechsel.
  - Falls die Hardware-Prüfung das zeigt: ein zweites Neuöffnen etwa 3 s nach dem Resume.
- **Bei ausgeschalteten LEDs** gibt es keine Auffrischung. Setzt OpenRGB den Controller in dieser
  Zeit zurück (Rescan), leuchtet er blau, bis wieder Frames kommen. Nach einem Standby greift
  dagegen das Neuöffnen. Die Doku sagt „Without frames … nothing is sent“.
- **Bei `auto_add = false`** meldet `derive` OpenRGB-Controller nativ getriebener Geräte trotzdem
  als `disabled` mit Warnung. Das ist richtig, denn OpenRGB treibt das Gerät auch dann, und die
  Doku beschreibt es so.

## Ausgeführte Prüfungen

- **Arbeitskopie:** eigener Worktree, `git merge --ff-only dev` auf `ca45bf2`. Am Ende wurde
  `cargo clean` ausgeführt.
- **Formatierung:** `cargo fmt --all -- --check` ist sauber.
- **Clippy:** `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings` ist sauber (nativ
  Windows/MSVC, schließt also den Windows-Code ein).
- **Tests** (Toolchain 1.97.0), alle grün:
  - `tessera-rgb`: 199 bestanden, 2 ignoriert. Vorher geprüft: Jeder Test, der USB-Worker
    startet, ersetzt den System-Bus (`hid_manager`, eigene `timing.hid_bus`). Die übrigen prüfen
    nur Pläne (`spec::plan`). Kein Test öffnet echte HID-Geräte oder verbindet sich mit Port
    6742.
  - `tessera-config`: 248 Unit-Tests plus Integrationstests (4, 6, 13, 19 mit 3 ignorierten, 4,
    19, 3, 26).
  - `tessera-settings` mit den drei vorgeschriebenen `--skip` (`not_running_is_detected_quickly`,
    `jobs_produce_events_and_wake_the_ui`, `dropping_the_worker_completes_the_save_in_progress`):
    175 Unit-Tests, `review_p12a1_found` 2, `review_p6a5` 7, `review_regressions` 23, `_2` 18,
    `_3` 3, `_4` 4.
  - `tessera-fx`, die zwei berührten Tests: `rgb_ext::tests::wrappers_accept_an_idle_manager`
    (RGB aus, kein Worker) und `service::tests::lists_status_and_devices`.
- **Eigene Tests** in `review-tests/phase-5-attempt-6.rs`, zum Lauf vorübergehend als
  `crates/rgb/src/tests/review_p5a6.rs` eingehängt. ITE- und QuadCast-Simulation stammen aus
  Versuch 5, ergänzt um Verläufe von `32`/`34` und ein Mikrofon, das verschwinden kann.
  - **Grün:**
    - `ok_native_detection_location_formats`;
    - `ok_native_list_only_for_local_servers`: `127.0.0.1`, `localhost`, ` LocalHost `,
      `127.0.0.2`, `::1` und `[::1]` sind lokal; `192.168.1.10` und `nas.local` nicht;
      `0:0:0:0:0:0:0:1` ergibt 0;
    - `ok_waits_for_only_the_same_backend_or_peer`;
    - `ok_fusion2_refresh_load_and_safety_on_the_owner_s_board` (Zahlen oben);
    - `ok_fusion2_refresh_keeps_the_raised_count_class`: `34` = `[01 00 00]` fünfmal, am Ende
      `[00 00 00]`; nach dem Reset ist der Strip mit 40 LEDs wieder rot;
    - `ok_fusion2_resume_while_off_sends_only_black`: 11 Reports, nur Schwarz, zweimal
      `resumed()` ergibt ein Neuöffnen;
    - `ok_fusion2_resumes_and_a_replacement_do_not_block`: rot nach 0,26 s, Beenden 51 ms, alle
      `Connected`;
    - `ok_hyperx_reopens_without_broken_frames`: 21 Öffnungen, kein halber Frame;
    - `obs_native_detection_gaps` (Zahlen in P5v6-N2).
  - **Rot (Befund):** `bug_reopen_after_a_stable_session_starts_with_the_shortest_backoff`
    (P5v6-N1), 172 und 175 ms in zwei Läufen.
  - Im ersten Lauf schlug mein Test zum Resume bei ausgeschalteten LEDs fehl. Der Fehler lag in
    meiner Erwartung: Ich hatte alle 8 Register schwarz erwartet, das Board hat aber nur 4 feste
    Zonen. Korrigiert, danach grün.
- **Quellen** (nur gelesen, 15.10.2026): OpenRGB `GigabyteFusion2USB_Devices.cpp` (Layout 13 des
  Z390 AORUS XTREME) und `RGBController_GigabyteRGBFusion2USB.cpp`.
- **Am echten Rechner:** nichts. Keine Geräte geöffnet, keine Prozesse oder Pipes berührt, keine
  Registry-Zugriffe. Das lesende Auflisten aus Versuch 5 war für diese Nachprüfung nicht nötig.
- **Code-Lektüre:**
  - vollständig: der Diff von `833aea5` (Code, Tests, Doku, Schema, CHANGELOG);
  - im Kontext: `worker::run`/`stream`/`wait`/`sleep_until`, `fusion2::Session`
    (`show`/`write`/`take_strips`/`restore`/`handshake`), `hid::Claims`, `manager::render`,
    `render.rs` (Suspend/Resume, Pacer mit `RGB_KEEPALIVE_FPS = 2`) und `ui.rs`
    (`power_broadcast`).
- **Aufräumen:** Die eingehängte Testdatei ist entfernt, `crates/rgb/src/tests/mod.rs`
  wiederhergestellt und `cargo clean` ausgeführt. Neu sind nur
  `review-tests/phase-5-attempt-6.rs` und dieser Bericht.

## Was nur an echter Hardware prüfbar bleibt

Vorher **SignalRGB beenden** (auch das Symbol im Infobereich). Dann mit
`TESSERA_LOG=tessera_rgb=debug,info`:

- **Fusion 2 (X570 AORUS ELITE):**
  - Flackert es alle 2 s (erneutes `32`, `20`–`27`/`28`)?
  - Ist der Controller nach dem Standby zurückgesetzt, und kommen Tesseras Farben sofort oder
    erst nach der Auffrischung wieder?
  - Dazu alle Punkte aus Versuch 5 (Info-Antwort, Zonen, Rate, Rückgabe).
- **Nach dem Standby für alle USB-Geräte:**
  - Kommt das Gerät beim ersten Neuöffnen schon wieder, oder erst nach einer Neu-Enumeration
    (dann P5v6-N1)?
  - Bleiben Kone Aimo und H115i Platinum auf Tesseras Farben, oder setzen sie sich erst nach dem
    Neuöffnen zurück?
- **Mit OpenRGB für RAM und Grafikkarte:**
  - Erscheinen QuadCast S und Fusion-Controller mit Detektoren an als `disabled` mit Warnung?
  - Sieht OpenRGBs `location` unter Windows aus wie angenommen (`HID: \\?\hid#vid_…&pid_…`)?
  - Nach dem Abhaken und dem Rescan: Verschwindet die Warnung, und bleibt das Bild ruhig?
  - Werden RAM und RTX 2070 SUPER weiter automatisch hinzugefügt?
- **QuadCast S:** Flackern, Rückgabe, ungestörte Aufnahme und Verhalten nach dem Standby (wie in
  Versuch 5).

## Was für eine höhere Note nötig wäre

1. **P5v6-N1:** Den Backoff beim Neuöffnen zurücksetzen und meinen Test übernehmen.
2. **P5v6-N2:** „Same PC“ und die QMK-Voraussetzung dokumentieren; optional eine Warnung bei
   einem Text-`match`.
3. **P5v6-N3:** die zwei Umbruchreste.
4. Ein regulärer Test für ein Resume bei ausgeschalteten LEDs und einer am Mikrofon.
5. Die Prüfung an echter Hardware nach der Liste oben, besonders das Flackern bei der
   Auffrischung.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Stärke der Umsetzung gegen die
  bestätigten und offenen Punkte abgewogen und dann gewichtet gemittelt (8.855).
- **Stark:**
  - Beide mittleren Befunde sind vollständig behoben, im Code, in der Doku und mit Tests.
  - Die Lösung von M1 passt genau zur Vorgabe des Auftraggebers (RAM und Grafikkarte über
    OpenRGB, Mikrofon und Mainboard nativ). Die Erkennung arbeitet ohne falsche Treffer bei den
    realistischen Location-Formaten.
  - M2 ist doppelt abgesichert: Neuöffnen beim Resume und eine sparsame Auffrischung (10 Reports
    alle 2 s).
  - Es gehen weiterhin nur Lichtbefehle an die Geräte; keine Rückgabe zwischendurch, angehobene
    Zählerklassen bleiben angehoben.
  - Alle niedrigen Befunde aus Versuch 4 und 5 sind behoben, bis auf P5v4-N3, der den
    Auftraggeber nicht betrifft. P12-M1 ist mit erledigt.
  - Die Anpassungen der Reviewer-Tests sind belegt und schwächen nichts ab.
- **Warum nicht höher:**
  - Nach dem Standby kann das Neuöffnen bis zu 30 s hängen, wenn der erste Versuch scheitert
    (N1).
  - Die Native-Erkennung hat dokumentationsrelevante Lücken (N2).
  - Ob das Neusenden von `32` alle 2 s an echter Hardware flackert, ist offen. Dieses Risiko
    entsteht erst durch die neue Auffrischung.
- **Warum nicht niedriger:**
  - Kein Befund berührt Firmware, Flash, Kalibrierung, Lüfter, Pumpe oder Aufnahme.
  - Alle drei Befunde sind klein und lokal zu beheben.
- **Ergebnis:** Der gewichtete Mittelwert ist 8.9 und liegt über der Schwelle von 8.5, also
  **BESTANDEN**.

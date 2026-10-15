# Review Phase 5 – Animierte Wallpaper und RGB (Versuch 4, Nachtrag)
**Note: 8.7 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Dieser Versuch prüft die Korrekturen zu `phase-5-attempt-3.md` (8.2, nicht bestanden). Umfang,
Kriterien und Gewichte sind dieselben wie in Versuch 3: der Code in `rgb`, `fx`, `config`, `cli`
und `firmware`, der nach Versuch 2 hinzukam. Geprüft wurde der Stand `f65923b` (Branch
`claude/windows-window-manager-multimonitor-c4z0gh`) mit den Korrektur-Commits:

- `7678c20`: Firmware-Modul und `RGB_MATRIX_MAXIMUM_BRIGHTNESS` (N2);
- `9429a51`: CoolIT-Backend `crates/rgb/src/coolit.rs` (M2), QMK-Keepalive (M1), Geräte-Register
  pro Manager (N1), Roccat-Status (N3), SignalRGB ohne Keepalive (N6), Doku (N7);
- `77bd358`: Glättung (N4), Namenskonflikte und Zahlenformat (N5), Cursor nur bei beweglichen
  Ebenen (N6).

Am Produktcode habe ich nichts geändert. Meine Tests liegen in `review-tests/phase-5-attempt-4.rs`.

**Was gut gelungen ist:**

- **Das CoolIT-Protokoll stimmt mit drei öffentlichen Quellen überein.** Geprüft gegen den
  Quelltext:
  - OpenCorsairLink: `protocol/coolit/led.c`, `core.c`, `include/protocol/coolit.h`, `device.c`
    und `lowlevel/coolit.c`;
  - liquidctl: `coolit.py` und `docs/developer/protocol/coolit.md`;
  - CorsairLinkPlusPlus: `DeviceNew.MakeCommand`, `BaseUSBDevice`, `LinkDeviceModern`,
    `LEDModern` und `SingleColor`.

  Das Ergebnis im Einzelnen:
  - Rahmen: Längenbyte, dann Befehle `id op register daten…`. CorsairLinkPlusPlus zählt die Länge
    genauso (`payload.Length + 2`).
  - Operationen: `06`, `07`, `09`, `0A` mit Längenbyte und `0B`.
  - Register: `00` Geräte-ID, `01` Firmware, `04` LED-Auswahl, `05` LED-Zahl, `06` LED-Modus und
    `0B` Zyklusfarben.
  - Die Farbe setzt Tessera wie OpenCorsairLinks `corsairlink_coolit_change_led`: Auswahl, Modus
    `00`, die Farbe viermal in 12 Byte.
  - Die Antwort eines Blocklesens ist `id op länge bytes…` (CorsairLinkPlusPlus `ReadRegister`).
  - Die Firmware wird wie bei liquidctl dekodiert, und die Befehls-IDs laufen wie bei
    CorsairLinkPlusPlus ab 20 um.
  - Die Geräte-IDs stimmen. OpenCorsairLink führt die H110i als `0x42`, CorsairLinkPlusPlus als
    `0x3E` und `0x3F` als Hub. Tessera nimmt für die H110i beide IDs.
- **Es wird nie ein Kühlregister geschrieben.** Geschrieben wird nur an zwei Stellen:
  - `Channel::select` schreibt Register `04`.
  - `led_request` schreibt `04`, `06` und `0B`.

  Die Temperatur-, Lüfter- und Pumpenregister `0C`–`1A` (`coolit.h`) kommen nicht vor. Die
  Simulation des Projekts bricht bei jedem anderen Schreibzugriff ab. Meine eigene Simulation
  bestätigt das: Ein Hub vor dem Kühler bekommt nur Lesezugriffe, und von sechs gemeldeten LEDs
  werden vier angesteuert.
- **Kein Code übernommen:**
  - `coolit.rs` ist eine eigenständige Rust-Umsetzung mit eigener Struktur (`Request`, `Channel`,
    `Session`, `Saved`), eigenen Namen (`WRITE_BLOCK` statt `WriteThreeBytes` bzw.
    `_OP_CODE_WRITE_THREE_BYTES`) und eigenen Kommentaren.
  - Übereinstimmend sind nur Protokollfakten: Register- und Opcode-Nummern sowie Geräte-IDs. Die
    Quellen sind im Modulkopf genannt.
  - Zu den Lizenzen: OpenCorsairLink ist GPL-2.0, liquidctl GPL-3.0-or-later, CorsairLinkPlusPlus
    LGPL-3.0 und Tessera MIT.
- **Die Befunde M1, M2 und N1–N7 sind behoben.** Drei meiner Tests aus Versuch 3 waren rot
  (`bug_*`). Sie wurden unverändert übernommen und sind grün. Ein neuer Property-Test mit 5 000
  Fällen deckt beliebige Start- und Zielpunkte ab, Flächen bis 16 384 px und 1–240 fps. Dabei
  kommt die Glättung immer zur Ruhe, und der letzte Sprung ist kleiner als 1 px. Die Firmware
  besteht den Host-Test in allen drei Varianten, auch mit `-Wconversion -Werror` und
  ASan/UBSan.

**Was neu gefunden wurde:** drei niedrige Befunde, kein mittlerer oder hoher.

- **P5v4-N1 (BESTÄTIGT):** Ein Farbwechsel ohne Antwort des Kühlers gilt trotzdem als gezeigt.
  Es gibt keinen Keepalive, deshalb behält die Pumpe bei stehendem Bild die alte Farbe. Der Status
  bleibt dabei „connected“. Hydro Platinum verhält sich gleich.
- **P5v4-N2 (BESTÄTIGT/VERMUTET):** Das neue Register erkennt Besitzer am Gerätenamen. Namen
  müssen aber nicht eindeutig sein. Ändert man `match`, wartet der neue Worker nicht auf den
  alten.
- **P5v4-N3 (Code):** Unbekannte Geräte-IDs an `0c04` werden als Kühler angesteuert; die Doku
  sagt das nicht.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.7 | **Gut gelöst:** <ul><li>M1 ist behoben; der übernommene Test lässt die Frames weiterlaufen.</li><li>Das CoolIT-Protokoll ist byte-genau gegen drei Quellen geprüft, und es werden nur LED-Register geschrieben.</li><li>Hubs werden vor jedem Schreibzugriff erkannt und abgelehnt.</li><li>Beim Beenden kommen Modus und Farben von vorher zurück, auch nach einem Reconnect.</li><li>N1: Kein Gerät wird mehr doppelt geöffnet; das Register gibt den Anspruch erst nach dem letzten Report frei.</li><li>N2: Die Firmware skaliert auf die Helligkeitsgrenze.</li><li>N4: Die Glättung kommt nachweislich zur Ruhe.</li><li>N3: Der Roccat-Status wird gelesen; scheitert das Lesen, wird es abgestellt.</li></ul> **Abzüge:** <ul><li>P5v4-N1: verlorene Farbe bei stehendem Bild, bestätigt.</li><li>P5v4-N2: Besitz über nicht eindeutige Namen, bestätigt mit doppeltem Namen; Wettlauf bei geändertem `match`, vermutet.</li><li>Echte Hardware fehlt naturgemäß: Ob die CoolIT-Kühler antworten und ihre Farben zurücklesen lassen, ist ungeprüft (die Doku listet das).</li></ul> |
| Feature-Vollständigkeit | 20 % | 8.8 | **Neu:** <ul><li>Die Pump-LED der CoolIT-Kühler (H80i, H100i, H100i GT, H110i, H110i GT) läuft über dasselbe `backend = "corsair-hydro"`. Damit ist die AIO des Auftraggebers mit großer Wahrscheinlichkeit abgedeckt.</li><li>Wählt ein anderes Gerät per `match` ein Gerät aus, lässt ein Gerät ohne `match` es aus; eine Doppelbelegung wird mit Namen gemeldet.</li><li>`usb-devices` empfiehlt für `0c04` das Backend.</li><li>Szenen warnen vor gleichnamigen Paketen.</li></ul> **Fehlt weiter:** <ul><li>Geräteankündigungen (gefunden wird nur über den Backoff).</li><li>Eine Dateiauswahl für Ebenenbilder.</li><li>Bei CoolIT nur eine Farbe, wie die Hardware es vorgibt.</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.6 | **Neu:** <ul><li>7 Tests mit simulierten CoolIT-Kühlern, deren Firmware-Parser bei jedem Fremdregister abbricht. Sie decken Hub, stummen Kühler, fehlendes Zurücklesen, Reconnect, Ratenbegrenzung und mehrere LEDs ab.</li><li>Tests für Claims und `device_key`.</li><li>Ein Keepalive-Test mit weiterlaufenden Frames und einer für SignalRGB ohne Keepalive.</li><li>Roccat-Status mit Simulation.</li><li>Ein Glättungstest für breite Flächen.</li><li>Eine dritte Firmware-Variante in CI.</li><li>Die Reviewer-Tests aus Versuch 3 wurden übernommen.</li></ul> **Lücken:** <ul><li>Kein Test für ausbleibende Antworten bei Schreibzugriffen; mein Test fand P5v4-N1.</li><li>Kein Test mit doppelten Namen oder geändertem `match` (P5v4-N2).</li><li>Die Windows-HID-Schicht ist weiter ungetestet.</li><li>Die Firmware wird nicht gegen echtes QMK gebaut.</li></ul> |
| Performance / geringe Last | 10 % | 8.9 | <ul><li>CoolIT: höchstens zehn Farbwechsel pro Sekunde, gleiche Farben werden nicht gesendet, kein Keepalive.</li><li>SignalRGB-Tastaturen bekommen keinen Keepalive mehr.</li><li>Ebenen, die sich nicht bewegen können, lesen den Cursor nicht und wecken die Fläche einmal pro Sekunde.</li><li>Die Glättung endet auch bei extremen Werten, und die Tick-Rate fällt auf 15 Hz.</li></ul> **Kleinigkeit:** <ul><li>Roccat liest nach jedem Farbreport synchron einen Feature-Report. Bei hoher `[rgb] fps` verdoppelt das die Feature-Transfers; so macht es auch die Vorlage.</li></ul> |
| Codequalität | 10 % | 8.8 | <ul><li>`coolit.rs` ist klar gegliedert (Request-Builder, Channel, Session) und hat eine Protokolltabelle im Modulkopf.</li><li>`Kind` trennt die beiden Kühlerfamilien sauber.</li><li>`Selector`, `Claims` und `skipped_message` werden von allen drei USB-Backends gemeinsam genutzt.</li><li>`get_feature` ist kein toter Code mehr.</li><li>`number()` beseitigt das f32-Artefakt.</li><li>`BUILTIN_WALLPAPERS` ist an einer Stelle definiert; ein Test hält die Liste mit fx synchron.</li></ul> **Kleinigkeiten:** <ul><li>Besitzer werden über den Gerätenamen identifiziert (P5v4-N2).</li><li>Das Verbuchen ohne Antwort ist in Platinum und CoolIT gleich kopiert (P5v4-N1).</li></ul> |
| Dokumentation | 10 % | 8.8 | **Ergänzt:** <ul><li>`rgb.md` hat einen CoolIT-Abschnitt mit Geräte-IDs, Verhalten nach Absturz, „nur LED-Register“, zu schließenden Programmen und einer ehrlichen Prüfliste für Hardware.</li><li>Das Protokoll steht unter „More tips“.</li><li>Keepalive-Text, Helligkeitsgrenze, Roccat-Status und Roccat nach Absturz sind korrigiert bzw. ergänzt, ebenso Feature-Reports ohne Timeout und Seriennummern in der JSON-Ausgabe.</li><li>`wallpapers.md` nennt die 15-Hz-Abfrage, die 1-Hz-Ruhe und den Namenskonflikt.</li></ul> **Lücken:** <ul><li>Unbekannte Geräte-IDs werden angesteuert; das steht nicht in der Doku (P5v4-N3).</li><li>Dass Gerätenamen eindeutig sein sollten, steht nirgends.</li></ul> |

**Rechnung:**
0.35 × 8.7 + 0.20 × 8.8 + 0.15 × 8.6 + 0.10 × 8.9 + 0.10 × 8.8 + 0.10 × 8.8
= 3.045 + 1.760 + 1.290 + 0.890 + 0.880 + 0.880 = **8.745 ≈ 8.7**

## Status der Befunde aus Versuch 3

| Befund | Status | Beleg |
|---|---|---|
| **P5v3-M1** QMK-Keepalive bei unveränderten Frames | **BEHOBEN** | <ul><li>`qmk.rs:382-405`: `last_send` wird nur gesetzt, wenn ein Report ging.</li><li>`qmk.rs:576-582`: Keepalive nur für Tessera-Firmware.</li><li>`bug_tessera_keyboards_keep_the_colours_while_the_frame_repeats` ist unverändert übernommen (`crates/rgb/src/tests/review_p5a3.rs`) und grün.</li><li>Der eigene Keepalive-Test lässt die Frames jetzt weiterlaufen.</li><li>Doku: `rgb.md` (Abschnitte Connections und QMK).</li></ul> |
| **P5v3-M2** CoolIT-Kühler abgelehnt | **BEHOBEN** (Machbarkeit nach Quellen bestätigt, Hardware offen) | <ul><li>`coolit.rs` (neu, 464 Zeilen).</li><li>Auswahl über die Produkt-ID: `corsair.rs:455-462`.</li><li>Protokoll gegen OpenCorsairLink, liquidctl und CorsairLinkPlusPlus geprüft (siehe Zusammenfassung).</li><li>Die falsche Begründung „not publicly documented“ ist aus Code, Meldung und Doku entfernt.</li><li>`rgb.md:537-576` mit Prüfliste.</li></ul> |
| **P5v3-N1** Zwei Worker auf einem Gerät | **BEHOBEN**, Restlücke siehe P5v4-N2 | <ul><li>`hid.rs:285-407` (`device_key`, `Claims`, `Selector`).</li><li>`spec.rs:355, 378-394` (`reserve_matched_devices`).</li><li>`bug_two_devices_never_drive_the_same_mouse` ist übernommen und grün.</li></ul> |
| **P5v3-N2** Firmware ignoriert die Helligkeitsgrenze | **BEHOBEN** | <ul><li>`tessera_rgb.c:26-28, 98-110` (`tsr_limit`).</li><li>CI-Variante `-DRGB_MATRIX_MAXIMUM_BRIGHTNESS=150`.</li><li>Lokal gebaut: 3 Varianten mit `-Wconversion -Werror` und ASan/UBSan, alle grün.</li><li>Die Grenze steht in der Doku; der Hinweis zu SignalRGB ist ehrlich.</li></ul> |
| **P5v3-N3** Roccat ohne Status-Read | **BEHOBEN** | <ul><li>`roccat.rs:120-160, 210-221`: Report `04` wird vor der Übernahme und nach jedem Farbreport gelesen. Die Antwort geht nur ins Log; scheitert das Lesen, wird es für die Sitzung abgestellt.</li><li>OpenRGB habe ich nachgelesen: Es liest 3 Byte, aber mit Report-ID 0 (`SendInit`, genullter Puffer) bzw. `0x0D` (`SendUpdate`). Report `04` mit Status 1 = bereit und 3 = beschäftigt entspricht dem Kontrollstatus der Roccat-Treiber im Linux-Kernel; diese Quelle habe ich nicht erneut abgerufen.</li><li>Der Punkt steht in der Prüfliste.</li></ul> |
| **P5v3-N4** Glättung kommt nie zur Ruhe | **BEHOBEN** | <ul><li>`parallax.rs:154-165` (`STALL_PX`).</li><li>`bug_smoothing_settles_at_the_largest_valid_shift` ist übernommen und grün.</li><li>Mein Property-Test `ok_smoothing_settles_on_every_surface` (5 000 Fälle) ist grün.</li></ul> |
| **P5v3-N5** Namenskonflikt, f32-Artefakt | **BEHOBEN** | <ul><li>Warnung in `validate.rs:623`.</li><li>Laufzeitwarnung für installierte Pakete in `service.rs:448-454`.</li><li>`number()` in `validate.rs:85`.</li><li>Mein Test `ok_scene_messages_read_as_written` ist grün.</li></ul> |
| **P5v3-N6** Cursor-Abfrage, SignalRGB-Keepalive | **BEHOBEN** | <ul><li>`render.rs:1645-1653` (`can_move`) und `layers.rs:27` (`STILL_FPS`).</li><li>`pacer.reset()` bei neuen Bildern.</li><li>Test `signalrgb_keyboards_get_no_keepalive`.</li><li>Doku `wallpapers.md` (Resource use).</li></ul> |
| **P5v3-N7** Doku-Ungenauigkeiten | **BEHOBEN** | <ul><li>`hid_windows.rs:1-8`: Feature-Reports blockieren.</li><li>`rgb.md`: Roccat nach Absturz und JSON-Ausgabe mit Seriennummern.</li></ul> |

## Ausgeführte Prüfungen

- **Arbeitskopie:** `git merge --ff-only claude/windows-window-manager-multimonitor-c4z0gh`
  (bereits auf `f65923b`). Ein eigenes `target`-Verzeichnis, am Ende gelöscht.
- **Clippy:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: sauber.
  - `cargo clippy --target x86_64-pc-windows-gnu -p tessera-rgb -p tessera-fx -p tessera-cli --all-targets -- -D warnings`:
    sauber.
- **Tests:** `cargo test -p tessera-rgb -p tessera-fx -p tessera-config -p tessera-cli` ist grün:
  - rgb 160;
  - fx 164 + 10;
  - config 167 + 104 Integrationstests;
  - cli 17 + 26.
- **Firmware:** `cc -std=gnu11 -Wall -Wextra -Wstrict-prototypes -Wconversion -Werror` mit
  ASan/UBSan, mit den Stand-ins aus `firmware/qmk/test`, in den Varianten Standard,
  `-DTEST_LEGACY_QMK` und `-DRGB_MATRIX_MAXIMUM_BRIGHTNESS=150`: alle Prüfungen bestanden.
- **Quellen** (abgerufen am 15.10.2026):
  - OpenCorsairLink (`audiohacked/OpenCorsairLink`);
  - liquidctl `coolit.py`, `docs/coolit-guide.md` und `docs/developer/protocol/coolit.md`;
  - CorsairLinkPlusPlus (`Doridian/CorsairLinkPlusPlus`);
  - OpenRGB `RoccatKoneAimoController.cpp`.
- **Eigene Tests** in `review-tests/phase-5-attempt-4.rs`, zum Lauf vorübergehend eingehängt:
  - **Teil A** als `crates/config/tests/review_p5a4.rs`:
    - `ok_smoothing_settles_on_every_surface`: 5 000 Fälle. Die Schranke ist das Doppelte der
      exakten Frame-Zahl, weil f32-Schritte von wenigen ulp gerundet werden; mit 10 % Spielraum
      lag ein Fall knapp darüber.
    - `ok_scene_messages_read_as_written`.
  - **Teil B** als `crates/rgb/src/tests/review_p5a4.rs`:
    - `ok_a_hub_next_to_the_cooler_is_left_alone`;
    - **rot:** `bug_a_colour_without_reply_is_sent_again` (P5v4-N1: die Pumpe zeigt nach 2 s
      weiter Rot statt Blau, Status `Connected`);
    - **rot:** `bug_two_devices_of_the_same_name_never_drive_one_mouse` (P5v4-N2: 2 Übernahmen).
- **Code-Lektüre:**
  - vollständig: `coolit.rs`, `tests/coolit.rs` und die Diffs der drei Commits in `corsair.rs`,
    `hid.rs`, `spec.rs`, `qmk.rs`, `roccat.rs`, `worker.rs`, `cli/src/usb.rs`, `parallax.rs`,
    `validate.rs`, `layers.rs`, `render.rs`, `service.rs` und der Firmware;
  - der Austausch von Workern in `manager.rs` (`update_config`) und `worker.rs` (`worker_main`);
  - die Doku-Diffs in `rgb.md`, `wallpapers.md` und `configuration.md`.
- **Nicht durchgeführt:** Ausführung unter Windows und auf echter Hardware (insbesondere an einem
  CoolIT-Kühler), Bau der Firmware gegen echtes QMK, rustdoc.
- **Aufräumen:** Eingehängte Testdateien und die proptest-Regressionsdatei entfernt,
  `crates/rgb/src/tests/mod.rs` wiederhergestellt, `target` gelöscht. Im Repository sind nur
  `review-tests/phase-5-attempt-4.rs`, dieser Bericht und die Zeile in `README.md` neu.

## Stärken

- **Sorgfältige Hardware-Sicherheit beim Kühler:**
  - Erst wird die Geräte-ID gelesen; ein Hub bekommt keinen einzigen Schreibzugriff.
  - Geschrieben werden nur die drei LED-Register, höchstens zehnmal pro Sekunde.
  - Modus und Farben von vorher werden gesichert und bleiben über Reconnects erhalten, damit der
    zweite Handshake nicht Tesseras eigene Farbe für das Original hält.
  - Eine Farbe, die nicht zurückgelesen werden kann, wird beim Beenden zu einem definierten Weiß.
- **Ehrliche Prüfliste:** `rgb.md` nennt genau die Punkte, die ohne Hardware offen sind:
  - Rahmen unter Windows-HID;
  - Echo der Antworten;
  - Zurücklesen der Farben;
  - statischer Modus ohne Keepalive;
  - verträgliche Rate;
  - ID-Abweichung zwischen den Quellen bei der H110i;
  - LED bei H80/H100.
- **Gemeinsame Geräteauswahl:** Alle drei USB-Backends nutzen dieselben Bausteine
  (`Selector`, `Claims`, `skipped_message`). Die Meldungen nennen das Gerät, das den Anspruch hat.
- **Saubere Korrekturen an den Szenen:** Ebenen ohne Bewegung lesen den Cursor nicht. Die
  Liste `BUILTIN_WALLPAPERS` gibt es nur einmal, und ein Test hält sie mit fx synchron.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

- **P5v4-N1 – Ein Farbwechsel ohne Antwort gilt als gezeigt; bei stehendem Bild bleibt die Pumpe auf der alten Farbe** — BESTÄTIGT (`bug_a_colour_without_reply_is_sent_again`)
  - **Fundstellen:**
    - `crates/rgb/src/coolit.rs:284-301`: `write_led` zählt eine ausbleibende Antwort nur
      (`missed`) und gibt `Ok` zurück.
    - `coolit.rs:316-328`: `write_colors` verbucht die Farbe danach in `sent`.
    - `show` (`coolit.rs:304-314`) sendet gleiche Farben nicht erneut, und es gibt keinen
      Keepalive.
    - Hydro Platinum: dasselbe Muster in `corsair.rs:376-405`.
  - **Szenario:**
    - Ein Request geht verloren, oder der Kühler ist beschäftigt; die Antwort bleibt aus.
    - fx schickt bei stehendem Bild weiter denselben Frame. Tessera hält ihn für gezeigt.
    - Im Test zeigt die Pumpe nach 2 s noch Rot statt Blau, und der Status ist `Connected`.
    - Erst die nächste Farbänderung heilt das. Bei `source = "wallpaper"` mit ruhigem Bild oder
      einem statischen Effekt kann das lange dauern.
  - **Fix:** Bleibt die Antwort aus, die Farbe dieser LED nicht als gesendet verbuchen (z. B.
    `sent = None`). Der nächste Frame oder Tick wiederholt sie dann; fx sendet mindestens zwei
    Frames pro Sekunde. Für Platinum gilt dasselbe.
- **P5v4-N2 – Das Geräte-Register erkennt Besitzer am Namen; doppelte Namen und ein geändertes `match` umgehen es** — BESTÄTIGT (doppelter Name, `bug_two_devices_of_the_same_name_never_drive_one_mouse`), VERMUTET (geändertes `match`)
  - **Fundstellen:**
    - `crates/rgb/src/hid.rs:316-327`: Ein Anspruch desselben `owner` wird übernommen („a
      successor may take over“).
    - `owner` ist der Name des ersten Geräts im Worker: `corsair.rs:520`, `qmk.rs:544`,
      `roccat.rs:277`.
    - `validate.rs:533` ff.: Namen von `[[rgb.devices]]` werden nicht auf Eindeutigkeit geprüft.
    - `spec.rs:131-136`: Ein USB-Nachfolger wartet nur bei gleichem `match`
      (`s1.matcher == s2.matcher`).
  - **Szenario 1, bestätigt:** Zwei Einträge heißen beide `Mouse`, mit `match = "1e7d:2e2c"`
    und `match = "kone aimo"`. Beide Worker übernehmen dieselbe Maus; der Test zählt zwei
    Übernahmen.
  - **Szenario 2, vermutet, aus dem Code:**
    - Der Auftraggeber ergänzt nach `tesserac fx usb-devices` bei laufendem Tessera ein `match`.
    - Der neue Worker wartet nicht auf den alten. Gleicher Name heißt gleicher Besitzer, also
      darf er übernehmen.
    - Läuft der alte Worker gerade in einen Timeout (CoolIT bis 300 ms, Platinum ähnlich) und
      schließt erst nach dem Handshake des neuen, gibt es zwei Folgen:
      - Der neue Worker hat Tesseras Farbe als Zustand „vorher“ gespeichert.
      - Das Wiederherstellen des alten Workers überschreibt die neue Farbe. Bei stehendem Bild
        bleibt das so, wie in N1.
    - Bei QMK mit SignalRGB-Modul schaltet das `26` des alten Workers den Modus aus. Der neue
      setzt ihn nicht erneut.
    - Im Normalfall schließt der alte Worker schneller, als der neue öffnet. Das Fenster ist also
      klein.
  - **Fix:**
    - Doppelte Gerätenamen in der Validierung als Fehler melden.
    - `same_peer` für alle Worker eines USB-Backends wahr machen, damit ein Nachfolger immer auf
      einen ausscheidenden Worker desselben Backends wartet.
    - Alternativ den Anspruch an eine Worker-Identität statt an den Namen binden.
- **P5v4-N3 – Unbekannte Geräte-IDs an `0c04` werden als Kühler angesteuert, ohne dass die Doku es sagt** — BESTÄTIGT (Code, vorhandener Test)
  - **Fundstellen:**
    - `crates/rgb/src/coolit.rs:384-386`: Abgelehnt werden nur bekannte Nicht-Kühler.
    - Ist `model_name` gleich `None`, geht es weiter mit LED-Zahl und Schreibzugriffen. Der Test
      `every_led_a_cooler_reports_is_driven` nutzt bewusst die ID `0x99`.
    - `rgb.md:542-543` und die Commit-Beschreibung nennen nur „hubs are not driven“.
  - **Folge:**
    - Ein unbekanntes Corsair-Link-Gerät mit dieser Produkt-ID bekommt LED-Schreibzugriffe. Es
      sind nur LED-Register, das Risiko ist also gering.
    - Für den Nutzer ist das Verhalten aber nicht vorhersehbar, und die Meldung nennt das Gerät
      „Corsair Link device“.
  - **Fix:** Das Verhalten dokumentieren und im Log warnen, oder unbekannte IDs nur mit `match`
    ansteuern.

**Hinweise ohne Abzug:**
- Ob eine Antwort das Kommando zurückgibt (ID und Operation), prüft Tessera nicht; ein Fehler
  kommt nur ins Debug-Log (`coolit.rs:203-208`). Das ist bewusst so und steht in der Prüfliste.
  Läuft trotz Hinweis Corsair Link oder iCUE mit, kann eine fremde Antwort als eigene gelesen
  werden. Ist das Echo an echter Hardware bestätigt, sollte Tessera auf die passende Antwort
  warten.
- liquidctl schreibt, der Kühler solle „every time it is powered on“ initialisiert werden. Seine
  Einstellungen sind also vermutlich flüchtig, und zehn Schreibzugriffe pro Sekunde sollten keinen
  EEPROM abnutzen. An Hardware belegt ist das nicht.

## Was für eine höhere Note nötig wäre

1. **P5v4-N1:** Farben ohne Antwort nicht als gesendet verbuchen, bei CoolIT und Platinum, und
   meinen Test übernehmen.
2. **P5v4-N2:** Doppelte RGB-Gerätenamen ablehnen. USB-Nachfolger immer auf ausscheidende Worker
   desselben Backends warten lassen.
3. **P5v4-N3:** Unbekannte Geräte-IDs dokumentieren oder nur mit `match` ansteuern.
4. **Hardware:** Mit `tesserac fx usb-devices` und `TESSERA_LOG=tessera_rgb=debug` beim
   Auftraggeber prüfen:
   - die Geräte-ID der H110i;
   - das Echo der Antworten;
   - das Zurücklesen der Farben;
   - die verträgliche Rate.
5. **Tests:** Die Firmware in CI gegen echtes QMK bauen (offen seit Phase 7, N7).

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Stärke der Umsetzung gegen die
  bestätigten Fehler abgewogen und dann gewichtet gemittelt (8.745).
- **Stark:**
  - Beide mittleren Befunde sind behoben. Für M1 hält der übernommene Test das fest. Für M2 ist
    das neue Protokoll an drei unabhängigen Quellen byte-genau geprüft.
  - Der CoolIT-Treiber schreibt nachweislich nur LED-Register.
  - Alle sieben niedrigen Befunde sind behoben, belegt durch Tests oder Lektüre.
- **Warum nicht höher:**
  - P5v4-N1 kann die Pumpe bei stehendem Bild unbemerkt auf einer falschen Farbe lassen.
  - Das neue Register hat mit P5v4-N2 eine Lücke über Namen.
  - Der wichtigste neue Treiber ist bisher nur in der Simulation gelaufen.
- **Warum nicht niedriger:**
  - Kein Befund kann ein Gerät beschädigen oder Kühlung, Lüfter oder Pumpe berühren.
  - Alle neuen Befunde sind niedrig und lassen sich mit wenigen Zeilen beheben.
  - Die Doku sagt ehrlich, was ungeprüft ist.
- **Ergebnis:** Der gewichtete Mittelwert ist 8.7 und liegt über der Schwelle von 8.5, also
  **BESTANDEN**.

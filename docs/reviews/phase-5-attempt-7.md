# Review Phase 5 – Animierte Wallpaper und RGB (Versuch 7, Nachtrags-Review)
**Note: 9.0 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Dieser Nachtrag prüft die Korrekturen der niedrigen Befunde aus Versuch 6 und die Umbauten der
RGB-Tests. Kriterien, Gewichte, Aufbau und Strenge sind dieselben wie in Versuch 3 bis 6. Geprüfter
Stand ist `dev` auf `ee82d69`, darin diese Commits:

- `1f68c21` P5v6-N1: Backoff-Reset nach `Ended::Reopen` (`worker.rs`), Übernahme meiner Tests aus
  Versuch 6 als `crates/rgb/src/tests/review_p5a6.rs`;
- `1e89ec2` P5v6-N2: Native-Erkennung neben OpenRGB über die HID-Strings, QMK ohne `vid:pid`,
  Text-`match`, „same PC“ über die eigenen Namen und Adressen (`this_pc.rs`);
- `90ab258` P5v6-N3 (Kommentar-Umbrüche) zusammen mit den Phase-12-Korrekturen (die prüft der
  Bericht `phase-12-attempt-3.md`);
- `8ce24ec`, `984f77d`, `bbcb396`: Robustheit der Netzwerk- und HID-Tests unter Last.

Zusätzlich habe ich den gemeldeten Fehlschlag der Fusion-2-Simulation untersucht („zone 0
applied without a colour“, Szenario 12, 5711 #1, TRX40).

Am Produktcode habe ich nichts geändert. Meine Tests liegen in `review-tests/phase-5-attempt-7.rs`.

**Was gut gelungen ist:**

- **P5v6-N1 ist behoben.** `worker.rs:839-842` setzt den Backoff nach einem Neuöffnen zurück, wenn
  die Sitzung mindestens `stable_after` lief, genau wie im Fehlerzweig (`:850-853`). Der
  übernommene Test `p5v6_n1_…` ist grün.
- **P5v6-N2 ist gründlich behoben, für genau die Geräte des Auftraggebers.**
  - `NativeDevice::drives` (`spec.rs:114-139`) unterscheidet drei Fälle: `vid:pid` exakt; ohne
    `match` jedes Modell des Backends (bei QMK jede Tastatur mit Raw-HID-Interface `ff60/61`); mit
    Text-`match` nur Geräte, deren Hersteller- und Produktname den Text enthält. Das ist dieselbe
    Prüfung, mit der die Backends ihr Gerät wählen (`HidDevice::matches`).
  - Die Interfaces holt der OpenRGB-Worker nur für einen Server auf diesem PC und nur, wenn native
    Geräte konfiguriert sind (`openrgb/mod.rs:719-753`): einmal je Aufzählung, nur für die USB-IDs
    aus den `location`s, ohne ein Gerät zum Schreiben zu öffnen. Schlägt das Auflisten fehl, bleibt
    die alte, sichere Seite.
  - Mein Ende-zu-Ende-Test mit dem PC des Auftraggebers (Mock-OpenRGB-Server, simulierter
    HID-Bus): zwei Trident-Z-Neo-Riegel und die RTX 2070 SUPER über I2C werden hinzugefügt, als
    „G.Skill Trident Z Neo“, „… #2“ und „Gigabyte RTX 2070 SUPER“. QuadCast S (`028c` und `0294`),
    X570 AORUS ELITE, H115i Platinum und Kone Aimo 16K sind `disabled`. Gefragt wurde der Bus genau
    einmal je Hersteller mit genau den Produkt-IDs aus den `location`s: `03f0:[028c,0294]`,
    `048d:[8297]`, `1b1c:[0c17]`, `1e7d:[2e2c]`. Kein I2C-Gerät, keine fremden IDs.
  - `this_pc.rs` erkennt `localhost`, `*.localhost`, jede Form von `::1`, `::ffff:127.0.0.1`, die
    eigenen Namen (auch mit Domain) und die eigenen Unicast-Adressen. Abgefragt wird nur lokal, und
    nur wenn native Geräte konfiguriert sind (`spec.rs:384-388`, `OnceCell`). Die `unsafe`-Blöcke
    haben `SAFETY`-Kommentare, die Tabelle wird per RAII mit `FreeMibTable` freigegeben.
  - Die Doku (`rgb.md:450-466`) beschreibt die drei Fälle und „the same PC“ genau so, wie der Code
    arbeitet.
- **P5v6-N3 ist behoben** (`lib.rs:59-65`, `manager.rs:148-151`).
- **Die Test-Umbauten sind sauber begründet und schwächen die Prüfgegenstände nicht** (Einzelheiten
  unter „Prüfung der Test-Umbauten“). Die großzügigen Zeitgrenzen gelten für Antworten, die die
  Mocks geben, nicht für das, was ein Test prüft. Die Fusion-2-Grenze ist im Normalfall sogar
  strenger als vorher (höchstens Laufzeit / 33 ms + 2, also etwa 11 statt 19 Updates).

**Was neu gefunden wurde:** zwei niedrige Befunde, kein mittlerer.

- **P5v7-N1:** Die vermutete Meldung „zone 0 applied without a colour“ ist echt, aber harmlos.
  `Session::restore` schickt das Apply für alle berührten festen Zonen, auch wenn deren schwarzer
  Farb-Report gerade fehlgeschlagen ist. Ich habe das mit einem eigenen Test deterministisch
  reproduziert. Folge: Fällt beim Beenden ein einziger Report aus, bleibt diese Zone in Tesseras
  letzter Farbe an. Die Doku sagt dagegen, dass sie dunkel wird.
- **P5v7-N2:** Hygiene der übernommenen Tests:
  - Zeichensalat in Kommentaren von `review_p5a6.rs`;
  - zwei Testdateien mit der alten 5-s-Grenze statt `WAIT`;
  - eine knappe Zeitschranke im N1-Test.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.0 | **Gut gelöst:** <ul><li>N1: Reset des Backoffs nach einem Neuöffnen einer stabilen Sitzung, wie im Fehlerzweig.</li><li>N2: Text-`match` und QMK werden über die HID-Strings erkannt. Am Set-up des Auftraggebers werden nur RAM und Grafikkarte hinzugefügt (eigener Ende-zu-Ende-Test). Der Bus wird nur nach den IDs gefragt, die OpenRGB nennt.</li><li>Ohne Liste gilt die sichere Seite: ein Controller wird lieber ausgelassen als doppelt getrieben.</li><li>„Same PC“ wird ohne Netzwerkverkehr bestimmt, mit sauberem `unsafe`.</li><li>Die Sicherheit der Hardware bleibt gewahrt: Auch der neue Befund betrifft nur Lichtbefehle (`20`–`27`, `28`), kein neues Kommando.</li></ul> **Abzüge:** <ul><li>P5v7-N1: Apply nach einem fehlgeschlagenen Schwarz bei der Rückgabe.</li><li>Ohne Abzug: Ist ein Gerät im Moment der Aufzählung kurz weg (`Some([])`), wird ein OpenRGB-Controller mit Text-`match` oder QMK bis zur nächsten Aufzählung hinzugefügt.</li></ul> |
| Feature-Vollständigkeit | 20 % | 9.0 | <ul><li>Alle drei Lücken aus P5v6-N2 sind geschlossen: QMK ohne `vid:pid`, Text-`match` nur für das gemeinte Gerät, OpenRGB über Rechnername oder LAN-Adresse des eigenen PCs.</li><li>Nach dem Aufwachen wird nach 1 s statt bis zu 30 s erneut versucht.</li><li>Begrenzt wie bisher: Lamp Array und Beat werden nicht abgeschaltet (Prüfliste).</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.8 | **Gut:** <ul><li>Meine Tests aus Versuch 6 sind übernommen. Der frühere `obs_native_detection_gaps` ist jetzt der Regressionstest für N2.</li><li>Dazu kommen ein Ende-zu-Ende-Test mit simuliertem HID-Bus und Unit-Tests für `ThisPc`, darunter die echte, nur lokale Abfrage.</li><li>Die Last-Umbauten sind begründet und weichen die Prüfgegenstände nicht auf (siehe unten).</li></ul> **Lücken:** <ul><li>Die Fehlerpfade von `restore` sind ungetestet (N1).</li><li>P5v7-N2: Zeichensalat, zwei Dateien noch mit 5 s, eine knappe Zeitschranke.</li></ul> |
| Performance / geringe Last | 10 % | 9.0 | <ul><li>Das Auflisten der Interfaces läuft einmal je Aufzählung des OpenRGB-Servers, nur bei lokalem Server mit nativen Geräten und nur für die genannten IDs.</li><li>`ThisPc::query` läuft höchstens einmal je Plan und nur bei Bedarf.</li><li>Im laufenden Betrieb ändert sich nichts.</li></ul> |
| Codequalität | 10 % | 8.9 | <ul><li>`drives` ist klar gegliedert und gut dokumentiert.</li><li>`ThisPc` ist eine kleine, plattformgetrennte Einheit mit Tests.</li><li>`look_up_interfaces` hängt sauber an `enumerate` und `tick`.</li></ul> **Kleinigkeiten:** <ul><li>`fixed_touched` wird vor dem Senden gesetzt, `restore` wertet Fehler nur fürs Log aus (N1).</li><li>Zeichensalat in einer Testdatei (N2).</li></ul> |
| Dokumentation | 10 % | 9.0 | <ul><li>`rgb.md` erklärt die drei Erkennungsfälle, die sichere Seite und „the same PC“ genau wie der Code; CHANGELOG ist vollständig.</li><li>Ungenau nur durch N1: Die Doku verspricht dunkle feste Zonen nach dem Beenden.</li></ul> |

**Rechnung:**
0.35 × 9.0 + 0.20 × 9.0 + 0.15 × 8.8 + 0.10 × 9.0 + 0.10 × 8.9 + 0.10 × 9.0
= 3.150 + 1.800 + 1.320 + 0.900 + 0.890 + 0.900 = **8.960 ≈ 9.0**

## Status der früheren Befunde

| Befund | Status | Beleg |
|---|---|---|
| **P5v6-N1** Backoff nach dem Neuöffnen | **BEHOBEN** | <ul><li>`worker.rs:836-843`: Reset nach einer Sitzung von mindestens `stable_after`, wie im Fehlerzweig.</li><li>Test `p5v6_n1_reopen_after_a_stable_session_starts_with_the_shortest_backoff` grün (vorher 172–175 ms, Schranke 100 ms).</li><li>Rest ohne Abzug: Ein Neuöffnen nach einer Sitzung unter 10 s behält den gewachsenen Backoff. Das ist dieselbe Regel wie im Fehlerzweig und praktisch nur bei zwei Standbys kurz hintereinander erreichbar.</li></ul> |
| **P5v6-N2** Lücken der Native-Erkennung | **BEHOBEN** | <ul><li>`spec.rs:102-139` (`drives`), `openrgb/mod.rs:111-130` (`native`), `:713-753` (`look_up_interfaces`), `:927-930` (später konfigurierte native Geräte).</li><li>`this_pc.rs`; `spec.rs:384-392`; `rgb.md:450-466`.</li><li>Tests: `p5v6_n2_native_detection_with_text_matches_and_qmk`, `p5v6_n2_the_openrgb_worker_lists_the_interfaces_of_native_devices`, `this_pc_by_loopback_name_and_address`, `the_query_finds_consistent_results`.</li><li>Mein `ok_owners_pc_keeps_ram_and_gpu_and_leaves_out_the_native_devices` ist grün.</li></ul> |
| **P5v6-N3** Umbruchreste | **BEHOBEN** | `lib.rs:59-65`, `manager.rs:148-151` (in `90ab258`). In den geänderten Dateien ist keine Zeile länger als 120 Zeichen. |
| **P5v4-N3** Unbekannte Geräte-IDs an `0c04` | **OFFEN**, nicht berührt | Für den Auftraggeber belanglos: Er hat keinen CoolIT-Kühler. |

## Prüfung der Test-Umbauten (`8ce24ec`, `984f77d`, `bbcb396`)

Geprüft wurde, ob Assertions aufgeweicht oder Wiederholungen über Prüfgegenstände eingebaut wurden.

- **`fast_timing`** (`support.rs:30-52`): `connect`/`io`/`reply` stehen auf 5 s, `version_reply`
  auf 1 s. Das sind Zeitgrenzen für Antworten, die die Mocks tatsächlich geben.
  - Tests, die eine Zeitüberschreitung prüfen, setzen ihre Grenze selbst, z. B.
    `render_and_update_config_never_wait_for_the_network` mit `reply` = 1 s und unveränderter
    Schranke für `render`.
  - Backoff (20–200 ms) und `stable_after` sind unverändert, die Backoff-Tests prüfen also so
    streng wie vorher.
- **`WAIT` = 20 s** gilt nur für abgefragte Erwartungen (`wait_for`, `wait_state`). Ein grüner Test
  wartet nicht länger; ein Fehler wird nur später gemeldet. Das ist keine Aufweichung.
- **Mocks nicht-blockierend mit 1 ms Pause**: Das ändert nur die Infrastruktur. Die Begründung
  (Windows erbt den Nicht-Blockier-Modus vom Listener) ist richtig.
- **`ClosedPort`**: Der Port bleibt als lokales Ende einer bestehenden Verbindung belegt.
  - So kann kein Listener eines parallelen Tests ihn bekommen, und eine Verbindung dorthin wird
    abgewiesen.
  - Seit `bbcb396` ist `accept` auf 5 s begrenzt, mit bis zu 10 neuen Versuchen. Das ist eine
    Wiederholung beim Aufbau des Prüfmittels, nicht beim Prüfgegenstand.
- **`join` ohne Doppel-Panic**: Ein Panic des Mock-Threads lässt den Test weiter fehlschlagen.
  Nur im bereits fehlschlagenden Test wird der zweite Panic unterdrückt.
- **Assertions:**
  - **Fusion 2, Update-Grenze:** vorher `< 20`, jetzt `≤ Laufzeit / 33 ms + 2`. Bei normaler
    Laufzeit (0,32 s) sind das 11, also strenger. Die Abstandsprüfung (≥ `MIN_INTERVAL` − 5 ms) ist
    unverändert.
  - **Razer, Warm-up:** vorher genau 1 PUT, jetzt 1 bis 1 + Alter/1 s. Das entspricht der
    dokumentierten Auffrischung je Sekunde. Neu wird außerdem geprüft, dass *alle* PUTs die
    richtige Farbe tragen.
  - **Govee, Endfarbe:** vorher „das nächste Paket ist blau“, jetzt „ein blaues Paket kommt“.
    Unter Last darf ein noch wartendes Paket der Schleife davor zuerst kommen; geprüft bleibt, dass
    die letzte Farbe ankommt. Leicht schwächer; die Reihenfolge war aber nie Prüfgegenstand.
  - **Nanoleaf und Razer, Fehlermeldungen:** Gewartet wird auf die erwartete Meldung statt auf den
    ersten `Failed`. Ein vorheriger Verbindungsfehler wird toleriert, der Inhalt der Meldung wird
    weiter vollständig geprüft. Vertretbar.
  - **`http::client_errors`:** Bis zu 5 Versuche, aber nur bei `HttpError::Connect` gegen einen
    lauschenden Socket. Prüfgegenstand ist die Zeitüberschreitung danach, und die wird nicht
    wiederholt.
- **Zufallssitzungen Fusion 2** (`review_p5a5.rs`):
  - Die Aktionen haben einen eigenen Generator je Szenario, die Konfigurationen hängen also nicht
    mehr von der Rechengeschwindigkeit ab.
  - Das neue feste Szenario 24 (X570 AORUS ELITE, D_LED1 mit 40 LEDs, LED1) garantiert, dass jeder
    gezählte Pfad erreicht wird.
  - Alle Sicherheitsprüfungen laufen unverändert für jedes Szenario: Layout, Effektregister,
    Klassen nie gesenkt, Rückgabe von Klassen und Modus, keine Verletzung.
  - Neu wird vor dem Beenden gewartet, bis kein Gerät mehr `Connecting` ist. Damit wird die
    Rückgabe auch auf langsamen Rechnern geprüft, statt einen halb aufgebauten Zustand zu prüfen.
  - Einziger Verlust: Dass auch die *zufälligen* Szenarien eine Klasse anheben, wird nicht mehr
    erzwungen. Der Commit nennt das offen.
- **Nicht nachgezogen** (P5v7-N2): `review_p5a6.rs:36` und `review_p12a2.rs:23` warten weiter
  höchstens 5 s.

## Die Fusion-2-Vermutung („zone 0 applied without a colour“)

**Ursache gefunden, deterministisch reproduziert:**

1. `write_fixed` (`fusion2.rs:894-914`) setzt `fixed_touched |= bit(i)` (`:903`), bevor der
   Farb-Report gesendet wird. Ein fehlgeschlagener Report verhindert das Apply in `write`
   richtig: `?` bricht vor `apply(mask)` ab.
2. Drei Fehlschläge in Folge (`MAX_FAILED`) beenden die Sitzung. Dann läuft `abort` → `restore`
   (`:932-950`): `static_color(i, schwarz)` für jede berührte Zone, Fehler werden nur gesammelt.
   Danach geht `apply(self.fixed_touched)` (`:940`) **für alle berührten Zonen** raus, auch für
   eine, deren Schwarz gerade fehlschlug.
3. Wurde das Effektregister dieser Zone vom Host nie beschrieben (ihre ersten Farb-Reports
   schlugen alle fehl), meldet die Simulation „zone N applied without a colour“. Der Zufallstest
   setzt `fail` mehrmals neu (1–3). Damit ist genau diese Folge möglich: drei Fehlschläge,
   noch ein Fehlschlag beim Schwarz, dann ein gültiges Apply.

**Belege:**

- `bug_fusion2_hand_back_applies_a_zone_whose_black_was_refused`: Nach dem Verbindungsaufbau
  schlagen die nächsten vier Reports fehl. Ergebnis jedes Mal `["zone 0 applied without a
  colour"]` (rot, Befund P5v7-N1).
- `obs_fusion2_shutdown_with_one_failed_black_report_leaves_the_zone_lit`: Fällt beim Beenden ein
  einziger Report aus (das Schwarz für LED1), bleibt LED1 **rot**; LED2, LED4 und LED5 werden
  schwarz. Die Doku sagt „the board's fixed zones Tessera drove go dark“ (`rgb.md:262-263`).
- Der Zufallstest selbst blieb in 24 Läufen grün (3 Runden mit je 8 parallelen Instanzen).
  Ebenso mein eigener Zufallslauf mit 120 Seeds am X570 AORUS ELITE
  (`obs_fusion2_only_the_hand_back_violates_in_random_sessions`, `#[ignore]`). Das Muster ist
  selten und braucht eine bestimmte Folge von Fehlschlägen.

**Einordnung: Niedrig.** Es geht nur das Kommando `28` raus, das auch sonst gesendet wird.

- Hat der Host das Register nie beschrieben, zeigt die Zone danach ihren eigenen Effekt; das ist
  eine Rückgabe.
- Sonst zeigt sie Tesseras letzte Farbe weiter.

Nach einem Abbruch verbindet der Worker ohnehin neu und schreibt die Farben wieder. Sichtbar
bleibt es nur beim Beenden, wenn dort ein Report ausfällt.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

- **P5v7-N1 – Die Rückgabe von Fusion 2 schickt das Apply auch für Zonen, deren Schwarz fehlschlug** — BESTÄTIGT (`bug_fusion2_hand_back_applies_a_zone_whose_black_was_refused`, rot; `obs_fusion2_shutdown_with_one_failed_black_report_leaves_the_zone_lit`)
  - **Fundstellen:**
    - `crates/rgb/src/fusion2.rs:903`: `fixed_touched` wird vor dem Senden gesetzt.
    - `crates/rgb/src/fusion2.rs:934-943`: `restore` sendet `apply(self.fixed_touched)`,
      unabhängig davon, welche `static_color`-Reports angenommen wurden.
  - **Folgen:**
    - Die Simulation meldet „zone N applied without a colour“. Das erklärt den einmaligen
      Fehlschlag des Zufallstests (Szenario 12).
    - Beim Beenden bleibt eine Zone in Tesseras letzter Farbe an, wenn ihr schwarzer Report
      ausfällt (Doku: „go dark“).
    - Kein Risiko für die Hardware.
  - **Fix:**
    - In `restore` nur die Zonen in die Apply-Maske nehmen, deren Schwarz angenommen wurde.
    - Ein fehlgeschlagenes Schwarz einmal wiederholen (wie `show_now`).
    - Danach meinen Test übernehmen. Der Zufallstest wird dadurch auch auf langsamen Rechnern
      zuverlässig.
- **P5v7-N2 – Hygiene der übernommenen Tests** — BESTÄTIGT (Lektüre)
  - `crates/rgb/src/tests/review_p5a6.rs:4, 72, 632`: Zeichensalat (`â€¦`, `â€“` statt `…`, `–`).
    Die Datei wurde beim Übernehmen falsch umkodiert.
  - `crates/rgb/src/tests/review_p5a6.rs:36` und `crates/rgb/src/tests/review_p12a2.rs:23`: `const
    T = 5 s` statt `WAIT`. Die Mock-Server-Tests dort sind damit nicht so lastfest wie der Rest
    (`8ce24ec`).
  - `review_p5a6.rs:888`: Die Schranke von 100 ms im N1-Test liegt nur Faktor 2 unter dem Fehlerbild
    (200 ms Obergrenze). Unter starker Last kann sie fälschlich anschlagen. Abhilfe:
    `backoff_max` im Test auf z. B. 2 s setzen und die Schranke auf 500 ms.

**Hinweise ohne Abzug:**
- **Momentan fehlendes Gerät bei der Aufzählung:** Liefert das Auflisten für eine ID eine leere
  Liste (`Some([])`), zählt ein OpenRGB-Controller mit Text-`match` oder ein QMK-Controller nicht als
  nativ. Er wird dann bis zur nächsten Aufzählung des Servers hinzugefügt. Ohne `match` (HyperX,
  Fusion 2, Corsair, Roccat) bleibt er ausgelassen, wie beim Auftraggeber. Ein Hinweis in der Doku
  oder ein erneutes Auflisten bei `Some([])` nach einigen Sekunden würde das schließen.
- **Lesen der HID-Strings:** Das Auflisten liest Hersteller- und Produktnamen, also Anfragen an die
  Geräte. Das ist nur lesend und auf die IDs aus OpenRGBs `location`s begrenzt. Am echten Rechner
  prüfen, ob das neben SignalRGB/OpenRGB unauffällig ist.

## Ausgeführte Prüfungen

- **Arbeitskopie:** eigener Worktree, `git reset --hard dev` auf `ee82d69`. Am Ende wurde
  `cargo clean` ausgeführt.
- **Formatierung:** `cargo +1.97.0 fmt --all -- --check` ist sauber.
- **Clippy:** `cargo +1.97.0 clippy -p tessera-rgb -p tessera-settings -p tessera-config
  --all-targets --locked -- -D warnings` ist sauber (MSVC). Das Ziel `x86_64-pc-windows-gnu` ist für
  1.97.0 nicht installiert und wurde nicht geprüft.
- **Tests** (1.97.0, Debug), alle grün:
  - `tessera-rgb`: 215 bestanden, 2 ignoriert;
  - `tessera-config`: 252 Unit-Tests plus Integrationstests;
  - `tessera-settings`: 195 Unit-Tests mit den drei vorgeschriebenen `--skip`, dazu alle
    Integrationstests.
  - Vorher geprüft: Jeder Test, der USB-Worker startet, setzt einen simulierten Bus. Auch der neue
    Ende-zu-Ende-Test zu N2 setzt ihn (`review_p5a6.rs:245`). `look_up_interfaces` fragt den Bus
    nur bei konfigurierten nativen Geräten, und diese Tests ersetzen ihn alle.
- **Eigene Tests** in `review-tests/phase-5-attempt-7.rs`, zum Lauf vorübergehend als
  `crates/rgb/src/tests/review_p5a7.rs` eingehängt:
  - **rot (Befund):** `bug_fusion2_hand_back_applies_a_zone_whose_black_was_refused` (P5v7-N1);
  - **grün:**
    - `obs_fusion2_shutdown_with_one_failed_black_report_leaves_the_zone_lit` (LED1 bleibt rot);
    - `ok_owners_pc_keeps_ram_and_gpu_and_leaves_out_the_native_devices` (Zahlen oben);
    - `obs_fusion2_only_the_hand_back_violates_in_random_sessions` (`--include-ignored`; 120 Seeds,
      keine Verletzung).
- **Belastung:** `review_p5a5::ok_fusion2_sends_only_lighting_commands_in_random_sessions` 24-mal,
  in 3 Runden mit je 8 parallelen Instanzen: alle grün, je etwa 26 s.
- **Code-Lektüre:**
  - vollständig: die Diffs von `1f68c21`, `1e89ec2`, `8ce24ec`, `984f77d`, `bbcb396` und die
    rgb-Teile von `90ab258`;
  - im Kontext: `worker::run`/`stream`, `fusion2::Session` (`write`, `write_fixed`, `restore`,
    `show_now`), `hid.rs` (`HidDevice::matches`, `HidFilter`), `support.rs`.
- **Am echten Rechner:** nichts. Keine Geräte geöffnet oder aufgelistet, keine Tessera-Prozesse
  oder Pipes berührt, keine Registry-Zugriffe, kein Browser.
- **Aufräumen:** Eingehängte Testdateien entfernt, `crates/rgb/src/tests/mod.rs` wiederhergestellt.

## Was nur an echter Hardware prüfbar bleibt

Vorher **SignalRGB beenden** (auch das Symbol im Infobereich). Dann mit
`TESSERA_LOG=tessera_rgb=debug,info`:

- **OpenRGB neben den nativen Geräten:**
  - Sieht OpenRGBs `location` unter Windows aus wie angenommen (`HID: \\?\hid#vid_…&pid_…`)?
  - Liefert das Auflisten für QuadCast S, ITE `8297`, H115i und Kone Aimo die erwarteten Namen?
  - Erscheinen genau RAM (zweimal) und RTX 2070 SUPER als hinzugefügt, die anderen als `disabled`?
- **„Same PC“:** OpenRGB über den Rechnernamen oder die LAN-Adresse eintragen; die nativen Geräte
  sollten weiter ausgelassen werden.
- **Fusion 2 (X570 AORUS ELITE):** Werden die festen Zonen beim Beenden dunkel? Bei einem Ausfall
  siehe P5v7-N1. Dazu alle offenen Punkte aus Versuch 6: Flackern alle 2 s, Verhalten nach dem
  Standby.
- **Nach dem Standby:** Kommt ein Gerät erst nach einer Neu-Enumeration wieder, sollte es jetzt
  nach etwa 1 s zurück sein (N1).

## Was für eine höhere Note nötig wäre

1. **P5v7-N1:** Apply in `restore` nur für angenommene Schwarz-Reports, ein Schwarz einmal
   wiederholen, meinen Test übernehmen.
2. **P5v7-N2:** Kodierung von `review_p5a6.rs` reparieren, `WAIT` in den zwei Dateien, Schranke des
   N1-Tests mit mehr Abstand.
3. Optional: bei `Some([])` nach einigen Sekunden erneut auflisten.
4. Die Prüfung an echter Hardware nach der Liste oben.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Umsetzung gegen den verbliebenen und den
  neuen Befund abgewogen und dann gewichtet gemittelt (8.960).
- **Stark:**
  - Alle drei Befunde aus Versuch 6 sind behoben.
  - N2 ist mehr als dokumentiert: Die Erkennung folgt jetzt derselben Regel, mit der die Backends
    ihr Gerät wählen. Am Set-up des Auftraggebers (RAM und Grafikkarte über OpenRGB, alles andere
    nativ) arbeitet sie ohne falschen Treffer und fragt nur die genannten IDs.
  - Die Test-Umbauten machen die Suite lastfest, ohne die Prüfgegenstände aufzuweichen. Wo eine
    Prüfung lockerer wurde, ist das begründet und betrifft Zeitannahmen, nicht das Verhalten.
- **Warum nicht höher:**
  - Die Rückgabe von Fusion 2 ist bei einem fehlgeschlagenen Report nicht ganz so sauber, wie die
    Doku verspricht (N1).
  - Die übernommenen Tests haben kleine Hygienemängel (N2).
- **Warum nicht niedriger:**
  - Beide Befunde sind klein, lokal und ohne Risiko für die Hardware.
  - Die vermutete Ursache des Testfehlschlags ist gefunden und erklärt.
- **Ergebnis:** 9.0 liegt über der Schwelle von 8.5, also **BESTANDEN**.

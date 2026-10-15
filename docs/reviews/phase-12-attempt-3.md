# Review Phase 12 – RGB-Canvas: räumliche Anordnung der Geräte (Versuch 3, Nachtrags-Review)
**Note: 9.1 / 10** — **BESTANDEN** (Schwelle 8.5)

## Zusammenfassung

Nachgeprüft wurden die Korrekturen der niedrigen Befunde aus Versuch 2 (`phase-12-attempt-2.md`).
Geprüfter Stand ist `dev` auf `ee82d69`, darin vor allem `90ab258` „RGB canvas: identical OpenRGB
controllers by number, monitor aliases by id (P12v2-N1..N3, P5v6-N3)“:

- **`tessera-rgb`:**
  - `match = "Name #k"` bindet den k-ten Controller namens „Name“ in Serverreihenfolge, wenn kein
    Controller-Name den ganzen Text enthält.
  - Solche Geräte werden zuerst gebunden.
  - Automatisch hinzugefügte gleiche Controller heißen nach ihrem Platz unter *allen* Controllern
    dieses Namens.
- **Einstellungen:**
  - „… #2“ wird zu einem Gerät mit `match = "… #2"`; „Found by OpenRGB“ bildet die neue Bindung
    nach.
  - Monitore tragen ihre ID, Aliasnamen folgen der ID.
  - Passt der Schnappschuss des Window-Managers nicht zu den Monitoren des FX-Dienstes, wird er
    höchstens alle 5 s neu geholt.
  - Eine Änderung der Anordnung während eines Zugs passt die Ansicht nach dem Zug an.
  - Der Kommentar von `IDLE_POLL` ist neu.
- **Tests:** Meine Tests aus Versuch 2 sind übernommen (settings Teil A, rgb Teil C); neu sind
  Unit-Tests für `follow_arrangement` und die Copy-Numbers.

Die Phase-5-Teile desselben Zeitraums (Native-Erkennung, Test-Umbauten) prüft
`phase-5-attempt-7.md`.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-12-attempt-3-rgb.rs` und `review-tests/phase-12-attempt-3-settings.rs`.

**Ergebnis der Prüfung:**

- **P12v2-N2 ist vollständig gelöst, auch über das gemeldete Szenario hinaus.**
  - Mein Test spielt den Editor-Ablauf durch: drei gleiche Riegel, dazwischen die Grafikkarte, alle
    sechs Reihenfolgen des Ziehens. Einmal ohne Gerät, einmal mit einem Gerät des alten Editors
    (`match` = Klarname).
  - Nach jedem Zug treibt jedes Gerät genau den Riegel, aus dem es entstand. Die früheren behalten
    ihren. Die noch angebotenen Einträge behalten ihre Namen.
  - Auf der Seite der Einstellungen bietet „Found by OpenRGB“ in allen sechs Reihenfolgen genau die
    noch nicht platzierten Riegel an, vor und nach dem Anwenden der Datei durch den FX-Dienst.
- **P12v2-N1 ist gelöst.** Aliasnamen folgen der ID. Fehlen die IDs in der Antwort (älterer
  FX-Dienst) oder im Schnappschuss (älterer Window-Manager), gilt wie früher Platz und Rechteck. Ein
  unbekannter Monitor behält seinen Namen, und der Schnappschuss gilt als veraltet.
- **P12v2-N3 ist gelöst:**
  - `fit_after_drag` passt die Ansicht nach dem Zug genau einmal an (Unit-Test).
  - Der Kommentar von `IDLE_POLL` ist richtig.
  - Der reguläre Test für `DeviceStatus.controller` und die Namen „Name #k“ ist in `tessera-rgb`
    (`review_p12a2.rs`, `identical_controllers_are_picked_by_their_copy_number`).
- **Die übernommenen Tests sind nicht aufgeweicht.**
  - Die zwei früheren `bug_*`-Tests prüfen jetzt das neue, richtige Verhalten.
  - Das Modell `bind` in `review_p12a2.rs` (settings) bildet die neue Regel genau nach (Lektüre
    gegen `openrgb/mod.rs:202-215, 340-348`).
  - Der rgb-Test prüft zusätzlich die alte Tabelle mit Klar-`match`.

**Neu gefunden habe ich zwei niedrige Befunde, keinen mittleren:**

- **P12v3-N1:** Geräte, die der vorige Editor für „… #2“ geschrieben hat (`name = "… #2"`, `match`
  = Klarname), behalten die vertauschte Bindung. Der freie zweite Riegel heißt jetzt ebenfalls „…
  #2“, also gibt es zwei Einträge mit demselben Namen. Es gibt keine Warnung.
- **P12v3-N2:** `copy_number` ist in zwei Crates getrennt geschrieben, mit kleinen Abweichungen
  der Regeln. Im Grenzfall bilden die Einstellungen die Bindung anders nach als `tessera-rgb`.

## Kriterien und Gewichte

Übernommen aus Versuch 1 und 2:

| Kriterium | Gewicht |
|---|---|
| Korrektheit der Geometrie und Laufzeit | 25 % |
| Korrektheit und Robustheit des Editors | 20 % |
| Feature-Vollständigkeit und Bedienbarkeit | 15 % |
| Performance und geringe Last | 10 % |
| Testqualität und Abdeckung | 10 % |
| Codequalität und Vorbereitung auf Phase 11 | 10 % |
| Dokumentation | 10 % |

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit der Geometrie und Laufzeit | 25 % | 9.2 | <ul><li>Geometrie, Drehung und Effekt-Seitenverhältnis sind unverändert; die übernommenen Tests sind grün.</li><li>Neu in der Laufzeit ist die Bindung „Name #k“ (`openrgb/mod.rs:177-215, 336-348`). Sie ist richtig: Der k-te Controller zählt ohne Rücksicht auf Groß- und Kleinschreibung. Fehlt der Riegel, gibt es eine klare Meldung statt eines anderen Riegels (eigene Tests).</li><li>Die Nummerierung nach dem Platz unter allen gleichnamigen Controllern (`listed_name`, `:189-193`) macht die angebotenen Namen stabil: Sie ändern sich nicht, wenn andere Riegel konfiguriert werden.</li><li>Dokumentierte Grenze: Verschwindet ein Riegel aus OpenRGBs Liste, verschieben sich die Nummern der folgenden (`rgb.md:346`).</li></ul> |
| Korrektheit und Robustheit des Editors | 20 % | 9.1 | **Behoben:** <ul><li>N2: `found_controllers` (`device_layout.rs:404-448`) nimmt zuerst die „Name #k“-Geräte, dann die mit Klar-`match`; dasselbe Muster wie `derive`. In allen Reihenfolgen geprüft.</li><li>N1: `snapshot_entry`/`snapshot_outdated` (`:106-123`) mit Rückfall ohne IDs.</li><li>N3: `fit_after_drag` (`ui/device_layout.rs:230-244`).</li></ul> **Abzüge:** <ul><li>P12v3-N1: Alte „… #2“-Geräte bleiben vertauscht, mit Namensdoppelung und ohne Hinweis.</li><li>P12v3-N2: Im Grenzfall eine abweichende Nachbildung der Bindung.</li></ul> |
| Feature-Vollständigkeit und Bedienbarkeit | 15 % | 9.0 | <ul><li>Gleiche Riegel lassen sich in beliebiger Reihenfolge platzieren, und jeder Platz zeigt die Farbe seines Riegels. Das ist der Fall des Auftraggebers.</li><li>Ein von Hand geschriebenes `match = "… #2"` funktioniert jetzt auch (vorher Fehler).</li><li>Aliasnamen bleiben beim Tausch gleich großer Monitore richtig.</li><li>Gleich begrenzt wie in Versuch 2: kein Monitor-Anker, Zonennamen von Hand, Pixel- statt physischer Größe.</li></ul> |
| Performance und geringe Last | 10 % | 8.9 | <ul><li>Neu ist nur `FetchState` höchstens alle 5 s, solange der Schnappschuss nicht passt, und nur bei laufendem Window-Manager (`ui/device_layout.rs:202-205`).</li><li>Läuft der Window-Manager ohne Monitore im Schnappschuss, wird dauerhaft alle 5 s gefragt; das ist billig.</li><li>Unverändert aus Versuch 2: Bei abgewählten Live-Farben wird die Antwort mit Bild geholt.</li></ul> |
| Testqualität und Abdeckung | 10 % | 8.9 | **Vorhanden:** <ul><li>Reguläre Tests in `tessera-rgb` für die Copy-Numbers: Reihenfolge, Fehlermeldung, gleich benannter Controller, „#0“.</li><li>Unit-Tests für `follow_arrangement`.</li><li>Meine Tests aus Versuch 2 sind übernommen und auf das neue Verhalten umgestellt, mit Begründung im Kopf der Dateien.</li></ul> **Lücken:** <ul><li>Die Gleichheit von `found_controllers` und `derive` ist nur über ein Modell im Test geprüft, nicht über eine gemeinsame Funktion (P12v3-N2).</li><li>`review_p12a2.rs` (rgb) wartet weiter höchstens 5 s statt `WAIT` (siehe P5v7-N2).</li></ul> |
| Codequalität und Vorbereitung auf Phase 11 | 10 % | 8.9 | <ul><li>`candidates`/`listed_name` sind klein und gut kommentiert.</li><li>Das Binden in zwei Durchgängen ist schlicht.</li><li>`Monitor.id` schließt die frühere Lücke von `LiveData::from_json`.</li></ul> **Kleinigkeiten:** <ul><li>`copy_number` ist zweimal geschrieben, mit abweichenden Regeln (P12v3-N2).</li><li>`listed_name` vergleicht `name_lower` ungetrimmt, `candidates` getrimmt.</li><li>`new_device` leitet die Copy-Number weiter aus dem Anzeigenamen ab statt aus `LiveDevice.controller` (Hinweis aus Versuch 2).</li></ul> |
| Dokumentation | 10 % | 9.1 | <ul><li>`rgb.md:340-347`: „Name #k“, die Reihenfolge, das Verschieben der Nummern.</li><li>`configuration.md`, `ipc.md` (`controller`, Nummerierung auch bei konfiguriertem ersten Riegel), Schema-Beschreibung von `match`.</li><li>`settings.md:254-263`: Aliasnamen per ID, Anpassen nach dem Zug, erneutes Fragen alle 5 s.</li><li>CHANGELOG ist vollständig.</li><li>Fehlt nur: ein Hinweis für Dateien aus dem vorigen Editor (P12v3-N1).</li></ul> |

**Rechnung:** 0.25·9.2 + 0.20·9.1 + 0.15·9.0 + 0.10·8.9 + 0.10·8.9 + 0.10·8.9 + 0.10·9.1
= 2.300 + 1.820 + 1.350 + 0.890 + 0.890 + 0.890 + 0.910 = **9.050 ≈ 9.1**

## Status früherer Befunde

| Befund | Status | Beleg |
|---|---|---|
| P12v2-N1: Aliasnamen nach Platz statt nach ID | **behoben** | <ul><li>`Monitor.id` (`settings/src/device_layout.rs:37-49`), `LiveData::from_json` liest `id`.</li><li>`snapshot_entry` (`:106-115`), `snapshot_outdated` (`:121-123`), erneutes Fragen in `follow_arrangement` (`ui/device_layout.rs:230-247`).</li><li>Tests: `p12v2_n1_aliases_follow_the_monitor_not_its_place`, `an_outdated_snapshot_is_fetched_again_now_and_then`; mein `ok_aliases_by_id_and_the_fall_backs` (grün).</li></ul> |
| P12v2-N2: „… #2“ zuerst gezogen bindet den ersten Riegel | **behoben** | <ul><li>`openrgb/mod.rs:177-215` (`copy_number`, `listed_name`, `candidates`), `:336-348` (gepinnte Geräte zuerst), `:388` (Namen).</li><li>`new_device` (`device_layout.rs:887-898`) schreibt `match = "… #2"`; `found_controllers` (`:404-448`).</li><li>Tests: `p12v2_n2_…` in beiden Crates, `identical_controllers_are_picked_by_their_copy_number`; meine `ok_dropping_identical_controllers_in_any_order_binds_each_its_own` und `ok_found_controllers_follow_every_drop_order` (grün).</li><li>Rest: P12v3-N1 (Altbestand).</li></ul> |
| P12v2-N3: Ansicht nach Zug, Kommentar, Testlücke | **behoben** | <ul><li>`fit_after_drag` (`ui/device_layout.rs:79-80, 237-240`), Test `a_new_arrangement_during_a_drag_fits_the_view_after_it`.</li><li>`IDLE_POLL`-Kommentar (`:43-46`).</li><li>Regulärer rgb-Test für `controller` und „Name #k“.</li></ul> |

## Ausgeführte Prüfungen

- **Arbeitskopie:** eigener Worktree, `git reset --hard dev` auf `ee82d69`. Am Ende wurde
  `cargo clean` ausgeführt.
- **Formatierung:** `cargo +1.97.0 fmt --all -- --check` ist sauber.
- **Clippy:** `cargo +1.97.0 clippy -p tessera-rgb -p tessera-settings -p tessera-config
  --all-targets --locked -- -D warnings` ist sauber.
- **Tests** (1.97.0, Debug), alle grün:
  - `tessera-rgb`: 215 bestanden, 2 ignoriert;
  - `tessera-settings`: 195 Unit-Tests (mit `--skip not_running_is_detected_quickly --skip
    jobs_produce_events_and_wake_the_ui --skip dropping_the_worker_completes_the_save_in_progress`),
    dazu alle Integrationstests: `review_p12a1_editing` 9, `review_p12a1_found` 2, `review_p12a2`
    9, `review_p6a5` 7, `review_regressions` 23/18/3/4;
  - `tessera-config`: 252 Unit-Tests plus Integrationstests (Schema unverändert gültig).
- **Sicherheit der Testläufe:** Die Tests von `tessera-rgb` sind rein oder laufen gegen den
  Mock-Server auf 127.0.0.1. Die settings-Tests öffnen keine Pipe. Keine Tessera-Programme
  gestartet, keine `tesserac`-Befehle, keine Geräte, keine Registry.
- **Eigene Tests**, zum Lauf vorübergehend eingehängt und danach wieder entfernt:
  - `review-tests/phase-12-attempt-3-rgb.rs` als `crates/rgb/src/tests/review_p12a3.rs`, 3 Tests,
    alle grün:
    - `ok_dropping_identical_controllers_in_any_order_binds_each_its_own`: Riegel 4/5/6 LEDs, GPU
      dazwischen, alle Reihenfolgen, mit und ohne Altgerät;
    - `ok_a_missing_stick_is_reported_and_not_replaced`;
    - `ok_copy_numbers_ignore_case`.
  - `review-tests/phase-12-attempt-3-settings.rs` als `crates/settings/tests/review_p12a3.rs`,
    2 Tests, beide grün:
    - `ok_found_controllers_follow_every_drop_order`;
    - `ok_aliases_by_id_and_the_fall_backs`.
- **Code-Lektüre:**
  - vollständig: der Diff von `90ab258` (Code, Tests, Doku, Schema);
  - im Kontext: `openrgb::derive`/`bind`, `settings/src/device_layout.rs` (`editor_monitors`,
    `found_controllers`, `new_device`, `unique_name`), `ui/device_layout.rs` (`poll`,
    `follow_arrangement`, `monitors`);
  - die Herkunft der Monitor-IDs: FX und Daemon nutzen beide `MonitorInfo.id` aus
    `tessera-common`; `fx/monitors.rs` ordnet schon danach zu.
- **Nicht durchgeführt:** GUI-Lauf (keine selbst gebauten Programme auf diesem Rechner), Clippy
  für `x86_64-pc-windows-gnu` (Ziel nicht installiert), echte Hardware.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

**P12v3-N1 – Geräte des vorigen Editors für „… #2“ bleiben vertauscht und teilen sich den Namen mit dem freien Riegel** — BESTÄTIGT (Test des Umsetzers `crates/rgb/src/tests/review_p12a2.rs:107-119`)
- **Ausgangslage:** Der vorige Editor schrieb für „… #2“ `name = "G.Skill Trident Z Neo #2"` und
  `match = "G.Skill Trident Z Neo"`. Dieser Klar-`match` bindet weiter den ersten freien Riegel.
  Wurde „… #2“ zuerst gezogen, bleibt die Vertauschung aus P12v2-N2 also bestehen.
- **Neu:** Der freie zweite Riegel wird jetzt nach seinem Platz ebenfalls „G.Skill Trident Z Neo
  #2“ genannt (`openrgb/mod.rs:189-193, 388`).
  - Der Test des Umsetzers hält genau das fest: `[("… #2", konfiguriert, 4 LEDs), ("… #2",
    automatisch, 5 LEDs)]`.
  - In `tesserac fx devices` und in der Liste des FX-Dienstes stehen dann zwei Einträge mit
    demselben Namen. `LiveData::device` nimmt den ersten (den konfigurierten), deshalb funktioniert
    der Editor weiter.
- **Wen es trifft:** Der Auftraggeber hat eine installierte Version. Hat er die Riegel schon mit dem
  vorigen Editor angelegt und dabei „… #2“ zuerst gezogen, zeigen sie weiter vertauschte Farben,
  ohne Hinweis.
- **Fix:** In der Validierung (oder beim Anwenden) warnen, wenn ein `openrgb`-Gerät „X #k“ heißt
  und `match` genau „X“ ist. Die Warnung soll vorschlagen, `match` auf „X #k“ zu setzen. Optional
  einen CHANGELOG-Hinweis dazu.

**P12v3-N2 – Zwei Fassungen von `copy_number` mit abweichenden Regeln** — BESTÄTIGT (Lektüre)
- `crates/rgb/src/openrgb/mod.rs:177-185` lehnt eine leere Basis und eine leere Nummer ab.
  `crates/settings/src/device_layout.rs:453-460` nimmt eine leere Basis an (`" #3"` → `("", 3)`, dort
  sogar so getestet).
- `found_controllers` (`device_layout.rs:434`) entscheidet „gepinnt“ nur über die *automatisch
  hinzugefügten* Einträge. `candidates` (`openrgb/mod.rs:203-206`) entscheidet über *alle*
  Controller.
  - Folge: Bei einem konfigurierten Controller, dessen Name den ganzen Text enthält (z. B. ein
    Streifen, der in OpenRGB „Strip #2“ heißt, und ein neues Gerät mit `match = "strip #2"`),
    bilden die Einstellungen die Bindung anders nach als `tessera-rgb`. Dann wird ein falscher
    Eintrag ausgeblendet.
- `listed_name` vergleicht `name_lower` ungetrimmt (`:191`), `candidates` getrimmt (`:209`).
- Praktisch nur in Grenzfällen erreichbar; beim Auftraggeber (gleich benannte RAM-Riegel) nicht.
- **Fix:** Eine gemeinsame Funktion, z. B. in `tessera-config` neben dem `match`-Feld. Dort sollte
  auch die Regel „gepinnt, wenn kein Name den Text enthält“ auf dieselbe Menge zielen; dazu ein
  gemeinsamer Test.

**Hinweise ohne Abzug:**
- Seit der globalen Nummerierung heißt der automatisch hinzugefügte zweite Riegel auch dann
  „… #2“, wenn der erste konfiguriert ist (vorher: Klarname). Für Dateien mit `match` = Klarname
  ändert das nichts an der Bindung; es ist im CHANGELOG genannt.
- `new_device` leitet weiter aus dem Anzeigenamen ab (Hinweis aus Versuch 2). Mit dem neuen
  `match = name` ist das nur noch für Controller relevant, deren echter Name auf „ #<Zahl>“ endet.
  Dort greift die Regel „ein Name enthält den Text“ und bindet richtig.

## Nur am echten System prüfbar

- **OpenRGB-Namen und Reihenfolge der echten Riegel:**
  - Heißen beide Trident Z Neo gleich?
  - Bleibt die Reihenfolge über Neustarts und Rescans gleich (SMBus-Adressen)?
  - Treibt „… #2“ nach dem Ziehen den rechten Riegel?
- **Monitore:** Tausch zweier gleich großer Monitore bei offenem Editor. Folgen die Aliasnamen nach
  höchstens 5 s?
- **Altbestand:** Gibt es in der installierten Konfiguration schon ein Gerät „… #2“ mit Klar-`match`
  (P12v3-N1)?

## Was für eine höhere Note nötig wäre

1. **P12v3-N1:** Warnung für „X #k“ mit `match = "X"`.
2. **P12v3-N2:** eine gemeinsame `copy_number`/Pin-Regel für `tessera-rgb` und die Einstellungen.
3. `review_p12a2.rs` (rgb) auf `WAIT` umstellen.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Umsetzung gegen die neuen Befunde abgewogen
  und dann gewichtet gemittelt (9.050).
- **Stark:**
  - Alle drei Befunde aus Versuch 2 sind behoben, mit regulären Tests.
  - Die Lösung von N2 ist allgemein: Die Bindung hängt nicht mehr von der Reihenfolge in der Datei
    ab. Die angebotenen Namen sind stabil, in jeder Zug-Reihenfolge nachgewiesen.
  - Die Monitor-Zuordnung per ID fällt sauber auf die alte Regel zurück, wo IDs fehlen.
  - Doku und CHANGELOG sind vollständig.
- **Warum nicht höher:**
  - Altbestand des vorigen Editors bleibt vertauscht, ohne Hinweis (N1).
  - Die Regel ist zweimal geschrieben und weicht im Grenzfall ab (N2).
- **Warum nicht niedriger:**
  - Beide Befunde sind eng begrenzt.
  - Keiner berührt Geometrie, Laufzeit der Effekte oder die Integrität der Datei.
- **Ergebnis:** 9.1 liegt über der Schwelle von 8.5, also **BESTANDEN**.

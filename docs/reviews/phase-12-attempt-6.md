# Review Phase 12 – RGB-Canvas: räumliche Anordnung der Geräte (Versuch 6, Nachtrag WLED-Zonen und Ring-Startecke)
**Note: 8.7 / 10** — **BESTANDEN** (Schwelle 8.5)

## Zusammenfassung

Geprüft wird der Nachtrag `93679ed` („feat(rgb): WLED zones from segments, start corner for
rings“) gegenüber seiner Basis `6241ff8` (Stand `origin/dev`). Er bringt zwei Dinge:

- **WLED-Zonen:** Mehrere Geräte mit demselben `host` und je einer `zone` teilen sich einen
  Streifen. Die Zone ist ein Segment des Controllers (Name, ohne Rücksicht auf Groß- und
  Kleinschreibung, oder Nummer). Tessera liest Anzahl und Segmente aus `GET /json/si`
  (`crates/rgb/src/wled.rs:197-215`). Jede Zone ist ein eigenes Render-Ziel mit eigener Platzierung,
  der Worker setzt die Farben zu einem Bild des ganzen Streifens zusammen, LEDs außerhalb aller
  Zonen bleiben schwarz (`wled.rs:766-790`). Der Plan lässt mehrere Geräte pro Controller nur zu,
  wenn jedes eine eigene Zone hat (`spec.rs:167-195`). Doppelte und überlappende Segmente fallen auf,
  sobald die Segmente bekannt sind (`wled.rs:299-346`). Die Erreichbarkeitsprüfung fragt dann
  `/json/si` und übernimmt geänderte Segmente (`wled.rs:578-596`).
- **`start_corner`** für `layout = "ring"` (`config/src/fx.rs:938-979`, `rgb_layout.rs:503-540`),
  dazu eine Auswahl im Inspector des Device layout (`settings/src/ui/device_layout.rs:1216-1243`).

Dazu kommen Validierung (`validate.rs:1248-1259`), unbenutzte Felder (`choices.rs:787-805`),
Schema, CHANGELOG, `docs/rgb.md` und `docs/settings.md`.

Kriterien und Gewichte sind die aus Versuch 1 bis 5. Am Produktcode habe ich nichts geändert.
Meine Tests liegen unter `review-tests/phase-12-attempt-6-rgb.rs`, `…-config.rs` und
`…-settings.rs` (zum Ausführen vorübergehend als `crates/rgb/src/tests/review_p12a6.rs`,
`crates/config/tests/review_p12a6.rs` und `crates/settings/tests/review_p12a6.rs` eingehängt,
danach wieder entfernt).

**Ergebnis:** Der Hauptfall des Auftraggebers ist richtig umgesetzt und gut belegt: 164 LEDs,
„Zone 1“ (0–81) unten, „Zone 2“ (82–163) oben, ein DRGB-Paket über den ganzen Streifen mit den Farben
jeder Zone an ihrer Stelle. Ohne `start_corner` liegen Ring-LEDs **bitgleich** wie vorher.
Wechsel zwischen ganzem Streifen und Zonen zur Laufzeit, schrumpfende Segmente und ein
Controller ohne HTTP verhalten sich richtig. Eine Lücke gibt es (Mittel): Gehen zur Laufzeit
**alle** Zonen eines Controllers verloren, etwa weil die Segmente in WLED umbenannt werden oder
ein Preset andere Segmente lädt, sendet der Worker sein letztes Bild weiter als Keepalive. Dann
bleibt der Streifen auf diesem Bild stehen, auch nach „alles aus“ (Sperre, Bildschirme aus). Dazu
kommen vier niedrige Befunde, vor allem WLED-Einstellungen, unter denen die Annahme „rohe
LED-Indizes“ nicht gilt, und ein Hinweistext in OpenRGB-Wortlaut am Zonenfeld eines WLED-Geräts.

## Kriterien und Gewichte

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
| Korrektheit der Geometrie und Laufzeit | 25 % | 8.3 | <ul><li>Zusammensetzen des Streifens richtig: Zonen in Zielreihenfolge an `start`, Rest schwarz, Länge = `strip`; DRGB bis 490, darüber DNRGB über den ganzen Streifen. Rahmen alter Topologie werden wie bisher verworfen.</li><li>Ring: `offset` je Ecke nach physischen Kantenlängen, ein Abzug genügt (`d < 2·perimeter`); Standard `TopLeft` addiert `0.0`, mein Vergleich mit der alten Formel ist bitgleich (5 Größen/Seitenverhältnisse).</li><li>Segmente: Name vor Nummer, Kürzen auf `count`, 2D-Segmente abgelehnt, Überlappung je Konfigurationsreihenfolge; Laufzeitänderungen (neues, kleineres Segment, Wechsel ganz ↔ Zonen) von meinen Mock-Tests bestätigt.</li><li>**P12v6-M1:** Verlieren alle Zonen ihr Segment, wird das letzte Bild endlos wiederholt, „alles aus“ kommt nicht an.</li><li>**P12v6-N1:** Unter „Use main segment only“, mit LED-Map („Respect LED maps“) oder im 2D-Betrieb stimmen die Zonen nicht.</li></ul> |
| Korrektheit und Robustheit des Editors | 20 % | 8.8 | <ul><li>Startecke als Auswahl nur bei `ring`; die Standardecke wird nicht geschrieben (`ctx.reset`), „nicht gesetzt“ wird kenntlich gezeigt. Die Vorschau nutzt dieselbe `Placement` und zeigt damit die neue Ecke.</li><li>`led_count` verschwindet bei WLED mit Zone aus Inspector und Gerätseite (gemeinsame Regel `rgb_device_fields`), „Duplicate for another zone“ gibt es jetzt auch für WLED.</li><li>**P12v6-N2:** Das Zonenfeld eines WLED-Geräts erklärt sich mit dem OpenRGB-Text.</li><li>**P12v6-N4:** Das Duplikat eines ganzen Streifens scheitert mit einer Meldung, die nicht sagt, was zu tun ist.</li></ul> |
| Feature-Vollständigkeit und Bedienbarkeit | 15 % | 8.8 | <ul><li>Der Fall des Auftraggebers ist vollständig abgedeckt, ohne LED-Nummern in der Konfiguration; die Startecke ersetzt die frühere Empfehlung einer LED-Map.</li><li>Fehlermeldungen nennen die vorhandenen Segmente (`0 "Zone 1", 1 "Zone 2"`).</li><li>**P12v6-N3:** Unbenannte Segmente heißen in WLEDs Oberfläche „Segment 1“, so werden sie nicht gefunden; keine Auswahl der bekannten Segmente.</li><li>Keine statische Prüfung in `tesserac check` für gemischte oder doppelte Zonen eines Controllers (erst zur Laufzeit in `fx devices`); bei ganzen Streifen war das schon so.</li></ul> |
| Performance und geringe Last | 10 % | 9.0 | <ul><li>Pro Bild ein `resize` und Kopieren in den wiederverwendeten Puffer; keine Allokation, kein Neuberechnen der Geometrie.</li><li>Zonen fragen `/json/si` statt `/json/info` alle 30 s (einige KB mehr pro Abfrage); Segmentvergleich nach Inhalt, kein unnötiges `set_discovered`.</li><li>Abfrage bei geänderten Geräten blockiert den Worker bis 3 s (wie schon beim LED-Count).</li></ul> |
| Testqualität und Abdeckung | 10 % | 8.6 | <ul><li>Gute Unit-Tests (Parser mit unbenannten, leeren, 2D-Segmenten und fehlender `id`; Name/Nummer; Kürzen; Überlappung; Plan) und zwei Mock-Tests mit UDP und HTTP (Paketinhalt bytegenau, Segment kommt zur Laufzeit hinzu). Ring-Test für alle Ecken, `reverse` und 16:9.</li><li>Lücken: Verlust aller Zonen und „alles aus“ (dort liegt M1), Wechsel ganz ↔ Zonen, schrumpfende Segmente, Hinweistext des Zonenfelds. Meine Tests decken das ab; zwei davon und der Einstellungstest scheitern wegen M1 bzw. N2.</li></ul> |
| Codequalität und Vorbereitung auf Phase 11 | 10 % | 8.9 | <ul><li>Klare Trennung: Plan (Zulassung), `derive_zones` (Abbildung), `send` (Zusammensetzen); `Sink::Wled { start, strip }` passt auch für den ganzen Streifen. Fehler pro Zone, nicht pro Controller.</li><li>Veraltet: Doc-Kommentar von `zoned` nennt nur OpenRGB und Fusion 2 (`ui/device_layout.rs:999-1000`); Modulkopf und `Probe` sprechen nur von `/json/info` (`wled.rs:38`, `:440`).</li></ul> |
| Dokumentation | 10 % | 8.6 | <ul><li>Eigener Abschnitt „A WLED strip in zones“ mit dem Lochwand-Beispiel (mein Test bestätigt Startecken und Laufrichtung des Beispiels), Tabellen der Schlüssel, Regeln je Backend, drei neue Fehlermeldungen in der Fehlersuche, CHANGELOG mit Rückweg nach 0.5.0, Schema neu erzeugt.</li><li>Die Aussage „the realtime packets address the strip's LEDs directly“ (`rgb.md:621`, `wled.rs:33-34`) gilt nur ohne „Use main segment only“, ohne beachtete LED-Map und ohne 2D (N1). Dass Name vor Nummer geht, steht nur im Code.</li><li>Kleinigkeiten: ungleichmäßiger Umbruch in `settings.md:481-493` und `rgb.md:146-147`; im CHANGELOG eine Leerzeile mitten in der Liste „Added“ (vor `CHANGELOG.md:62`).</li></ul> |

**Rechnung:** 0.25·8.3 + 0.20·8.8 + 0.15·8.8 + 0.10·9.0 + 0.10·8.6 + 0.10·8.9 + 0.10·8.6
= 2.075 + 1.760 + 1.320 + 0.900 + 0.860 + 0.890 + 0.860 = **8.665 ≈ 8.7**

## Status früherer Befunde

Nach `docs/reviews/README.md` („Offene Punkte“ und Abschnitt „Phase 12“) und Versuch 5 ist in
Phase 12 nichts offen:

| Befund | Status | Beleg |
|---|---|---|
| P12-M1, P12-M2, P12-N1 bis N5 (Versuch 1) | behoben, nachgeprüft in Versuch 2 | `phase-12-attempt-2.md` |
| P12v2-N1 bis N3 | behoben, nachgeprüft in Versuch 3 | `phase-12-attempt-3.md` |
| P12v3-N1, P12v3-N2 | behoben, nachgeprüft in Versuch 4 | `phase-12-attempt-4.md` |
| P12v4-N1 | behoben, nachgeprüft in Versuch 5 | `phase-12-attempt-5.md` |
| Hinweise aus Versuch 5 (mehrdeutiges „X #2“ mit `zone`, lastempfindliche Mock-Tests) | unverändert, ohne Abzug | Der Nachtrag berührt OpenRGB nicht; die neuen WLED-Mock-Tests nutzen dieselben `fast_timing`-Grenzen (siehe P5v9-N1). |
| Feature-Grenzen (Monitor-Anker, physische Größen) | unverändert | ohne Abzug |

Der Nachtrag hat keine früheren Befunde wieder geöffnet: Die Plan-Tests für OpenRGB, Fusion 2 und
die Altbestand-Warnung sind grün, die Regel für `copy_number` ist unberührt.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel

**P12v6-M1 – Verliert ein Controller zur Laufzeit alle Zonen, bleibt der Streifen auf dem
letzten Bild stehen, auch nach „alles aus“** (`crates/rgb/src/wled.rs:768`)

`send` beendet sich ohne Ziele sofort (`let Some(&Sink::Wled { strip, .. }) = targets.first() …
else { return Ok(()) }`), auch für `frame = None` („alles aus“). `session.last` und
`session.off` bleiben dann unverändert, und `tick` wiederholt das letzte Bild jede Sekunde mit dem
aktiven Timeout. Vor diesem Commit konnte ein WLED-Worker im laufenden Betrieb nicht ohne Ziel
sein, weil eine einmal gelernte LED-Anzahl blieb. Jetzt reicht dafür eine Änderung in WLED, die die
Prüfung alle 30 s übernimmt: Segmente umbenannt oder gelöscht, ein Preset mit anderen Segmenten
geladen. Folgen:

- Der Streifen zeigt das letzte Tessera-Bild, solange Tessera läuft; Effekte und Wallpaper
  erreichen ihn nicht mehr, WLED bekommt ihn auch nicht zurück. Der Status zeigt zwar Fehler je
  Zone, die LEDs aber leuchten unverändert.
- „Alles aus“ (Sperre, Bildschirme aus, Ruhezustand mit `off_when_idle`) kommt nicht an: Der
  Streifen leuchtet bei gesperrtem Rechner weiter (P5-M3 hatte genau das für WLED behoben).

Belegt mit `review_all_zones_lost_at_runtime_do_not_freeze_the_last_frame` (6 Keepalives mit dem
letzten Bild in 600 ms, nachdem beide Zonen `Failed` sind) und
`review_all_off_reaches_a_controller_whose_zones_are_all_lost` (kein schwarzes Paket mit
Timeout 255 binnen 2 s). Abhilfe: Ohne Ziele Schwarz senden (bzw. bei `frame = None` wie bisher
„aus“ mit Timeout 255), oder den Streifen mit dem Hand-back-Timeout an WLED zurückgeben, wenn die
letzte Zone wegfällt.

### Niedrig

**P12v6-N1 – Zonen setzen rohe LED-Indizes voraus; drei WLED-Einstellungen brechen das, ohne
Warnung** (`crates/rgb/src/wled.rs:187`, `:33-34`; `docs/rgb.md:620-624`)

Im Normalfall stimmt die Annahme: WLED schreibt DRGB/DNRGB über `setRealtimePixel` (plus
„LED offset“ `arlsOffset`) in den Pixelpuffer des Streifens, `show()` überspringt die Segmente;
Segment-Optionen wirken nicht. Das gilt nicht:

- mit **Sync → Realtime → „Use main segment only“** (`useMainSegmentOnly`): Dann landen die Daten
  segmentrelativ im Hauptsegment (`setRealtimePixelColor` → `setPixelColorRaw` des Hauptsegments),
  die anderen Segmente laufen mit ihren Effekten weiter. Beim Beispiel gingen die ersten 82
  Farben (Zone 1) in das Hauptsegment, Zone 2 zeigte WLEDs Effekt; ist Segment 1 das
  Hauptsegment, landete Zone 1 auf den oberen LEDs.
- mit einer **LED-Map** und „Respect LED maps“: `start`/`stop` sind logische Indizes, die
  Realtime-Daten werden je nach Einstellung gemappt oder nicht.
- im **2D-Betrieb**: `startY`/`stopY` schreibt WLED nur bei einer Matrix, `start`/`stop` sind dort
  Spalten. Ein einzeiliges Segment (`stopY − startY = 1`) gilt im Code als Strecke des Streifens,
  passt aber nur bei bestimmten Panel-Anordnungen. Verlässlicher wäre `info.leds.matrix`: Liegt
  es vor, keine Zonen.

Die Doku sagt ohne Einschränkung „The realtime packets address the strip's LEDs directly“. Es
reicht, die drei Fälle zu nennen und den 2D-Fall über `info.leds.matrix` abzulehnen. „Use main
segment only“ ließe sich auch aus `/json/cfg` (`if.live`) lesen und als Problem melden.

**P12v6-N2 – Das Zonenfeld eines WLED-Geräts erklärt sich mit dem OpenRGB-Text**
(`crates/settings/src/choices.rs:691`)

`rgb_zone` kennt nur Fusion 2 und sonst OpenRGB. Für WLED zeigt das Feld auf der Gerätseite
(Hinweis-Symbol, `ui/generic.rs:475-476`) „The zone's name as OpenRGB shows it (e.g. "Logo");
empty: the whole controller.“ Belegt mit `review_wled_zone_hint_does_not_talk_about_openrgb`. Der
Inspector des Device layout hat mit `field_text` den richtigen Text, die beiden Stellen
widersprechen sich. Dazu der veraltete Doc-Kommentar von `zoned` (`ui/device_layout.rs:999-1000`).

**P12v6-N3 – Unbenannte Segmente heißen in WLED „Segment 1“, Tessera kennt nur „1“**
(`crates/rgb/src/wled.rs:218-233`)

WLEDs Oberfläche zeigt ein Segment ohne Namen als `"Segment " + id`. Wer das abtippt, bekommt
„WLED has no segment 'Segment 1'“. Die Meldung nennt zwar die Nummern, ein `Segment <n>` ohne Namen
als Nummer zu lesen kostet aber eine Zeile. Die Namen vergleicht der Code nur im ASCII-Bereich
ohne Rücksicht auf Groß- und Kleinschreibung („Zone Ü“ ≠ „zone ü“, `:223`, auch `spec.rs:191`).
Dass ein Name vor einer Nummer geht, steht nicht in `rgb.md`.

**P12v6-N4 – „Duplicate for another zone“ auf einem ganzen WLED-Streifen führt zu einer Meldung
ohne Ausweg** (`crates/rgb/src/spec.rs:175-176`)

Das Duplikat eines Geräts ohne `zone` hat ebenfalls keine Zone. Es scheitert mit „WLED … is already
driven by device 'X'“; dass beide Geräte eine Zone brauchen, sagt erst die nächste Meldung, nachdem
man dem Duplikat eine gegeben hat. Besser gleich: „… is driven by device 'X' as a whole: give both
a zone (a segment) to split the strip“. Alternativ setzt das Duplikat bei WLED eine leere Zone und
führt zum Feld.

**Hinweise ohne Abzug:**
- Ein Controller unter zwei Schreibweisen (Hostname und IP) ergibt zwei Worker, die beide den
  ganzen Streifen senden und sich gegenseitig schwarz überschreiben. Bei ganzen Streifen ist das
  ebenso; mit Zonen liegt der Fehler näher. Ein Satz in den Regeln je Backend würde reichen.
- `flip_x`/`flip_y` spiegeln die Startecke mit („top-right“ mit `flip_x` beginnt oben links und
  läuft gegen den Uhrzeigersinn). Folgerichtig, weil vor der Drehung gespiegelt wird, aber nicht
  erwähnt.
- Zonen brauchen WLEDs HTTP-API bei jedem Start von Tessera, bis die Segmente einmal gelesen sind;
  danach bleiben sie über Neuverbindungen erhalten. Mein Test bestätigt, dass ein Controller ohne
  API mit einer Meldung samt HTTP-Status scheitert. In der Doku steht das.

## Ausgeführte Prüfungen

- **Stand:** Arbeitskopie auf `93679ed`, Diff gegen `6241ff8` vollständig gelesen, dazu `send`,
  `tick`, `open`, die Erreichbarkeitsprüfung und `plan` im Kontext.
- **WLED-Quellen (Web):** `wled00/udp.cpp` (`setRealtimePixel`: `i + arlsOffset`,
  `strip.setRealtimePixelColor`), `FX_fcn.cpp` (`setRealtimePixelColor` mit `useMainSegmentOnly`;
  `show()` mischt Segmente nur bei inaktivem Realtime, `useMainSegmentOnly` oder Override),
  `FX.h` (`realtimeRespectLedMaps` in `getMappedPixelIndex`), `json.cpp` (`seg` nur aktive Segmente
  mit `id`; `n` nur mit Namen; `startY`/`stopY` nur bei Matrix; `info.leds.matrix`),
  `data/index.js` (unbenannt: `"Segment " + id`, ab 0), Doku zu DRGB/DNRGB. Die Annahmen des Commits
  zu `/json/si`, `id`, `n`, `start`, `stop` (exklusiv) stimmen; Einschränkungen siehe N1.
- **Formatierung / Clippy** (Rust 1.97): `cargo fmt --all -- --check` sauber;
  `cargo clippy -j 2 -p tessera-config -p tessera-rgb -p tessera-settings -p tessera-fx
  -p tessera-cli --all-targets -- -D warnings` sauber, unter Linux und mit
  `--target x86_64-pc-windows-gnu` (nur die bekannte windres-Warnung), jeweils mit eingehängten
  Review-Tests.
- **Tests** (Debug, `-j 2`), ohne meine Tests alle grün:
  - `tessera-rgb`: 281 bestanden, 8 ignoriert (mit meinen: 284 bestanden, 2 gescheitert);
  - `tessera-config`: 329 Unit-Tests und alle Integrationstests bestanden, darin die Schemaprüfung;
  - `tessera-settings`: 497 Unit-Tests und alle Integrationstests bestanden (`--no-fail-fast`);
  - `tessera-fx --lib`: 274 bestanden.
- **Eigene Tests:**
  - `review-tests/phase-12-attempt-6-rgb.rs` (5 Tests mit UDP- und HTTP-Mock): Wechsel ganz →
    Zonen → ganz (ohne `led_count`) grün; schrumpfendes Segment grün; Controller ohne JSON-API
    grün; **Verlust aller Zonen** und **„alles aus“ danach scheitern** (M1).
  - `review-tests/phase-12-attempt-6-config.rs` (4 Tests): Ring ohne `start_corner` bitgleich zur
    alten Formel; jede Ecke mit `reverse`, `flip_x`, `flip_y` und vier Seitenverhältnissen hält alle
    LEDs auf dem Rand; Lochwand-Beispiel aus `rgb.md` läuft wie beschrieben; Warnungen
    (leere Zone mit `led_count` still, `start_corner = "top-left"` überall still, nicht `ring`
    gewarnt) und Serialisierung ohne Standardecke. Alle grün.
  - `review-tests/phase-12-attempt-6-settings.rs` (1 Test): Hinweis des WLED-Zonenfelds
    **scheitert** (N2).
  - Alle Kopien und die `mod`-Zeile danach wieder entfernt.
- **Nicht durchgeführt:** GUI-Lauf, echter WLED-Controller (laut Auftrag keine Geräte im Netz).

## Nur am echten System prüfbar

- Läuft der Streifen an der Lochwand mit „Zone 1“ unten ab der Ecke oben rechts und „Zone 2“ oben
  ab der Ecke unten rechts so, wie die Effekte es erwarten (Richtung, erste LED)?
- Ist am Controller „Use main segment only“ aus und keine LED-Map aktiv (N1)?
- Wie verhält sich der Streifen, wenn in WLED ein Preset mit anderen Segmenten geladen wird,
  während Tessera sendet (M1)?

## Was für 8.5 fehlt

Nichts, die Schwelle ist erreicht. Offen bleiben:

- **P12v6-M1** beheben (ohne Ziele schwarz bzw. „aus“ senden oder den Streifen zurückgeben) und
  meine zwei Tests übernehmen.
- P12v6-N1 bis N4: Einschränkungen dokumentieren und 2D über `info.leds.matrix` ablehnen;
  WLED-Text für das Zonenfeld; „Segment <n>“ als Nummer annehmen oder dokumentieren; bessere
  Meldung beim Duplikat eines ganzen Streifens.
- Kleinigkeiten: veraltete Kommentare (`zoned`, Modulkopf und `Probe` in `wled.rs`), Umbrüche in
  `settings.md`/`rgb.md`, Leerzeile im CHANGELOG.

## Begründung der Note

- **Stark:** Fachlich sauber gelöst: keine LED-Nummern in der Konfiguration, Segmente vom
  Controller, Fehler je Zone mit hilfreichen Meldungen, rückwärtskompatibel (Ring bitgleich,
  ganze Streifen unverändert, CHANGELOG nennt den Rückweg). Die Annahmen über WLEDs JSON-API
  stimmen, die Doku ist ausführlich und das Beispiel richtig.
- **Warum nicht höher:** Ein Laufzeitfall, den genau dieses Feature neu möglich macht (alle Zonen
  weg), lässt den Streifen eingefroren und ignoriert „alles aus“. Die Grenzen der Annahme „rohe
  Indizes“ sind nicht genannt. Zwei kleine Bedienlücken im Editor.
- **Ergebnis:** 8.7, **BESTANDEN**.

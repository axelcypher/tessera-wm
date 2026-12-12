# Review Phase 12 – RGB-Canvas: räumliche Anordnung der Geräte (Versuch 7, Nachprüfung P12v6-M1, N1–N4)
**Note: 9.0 / 10** — **BESTANDEN** (Schwelle 8.5)

## Zusammenfassung

Geprüft werden die zwei Commits nach dem bestandenen Versuch 6: `git diff 93679ed fab74db`
(`7ad9e3a` „fix(rgb): hand a WLED strip back when every zone is lost; review phase 12 attempt 6“
und `fab74db` „fix(rgb): release a strip without zones also after "all off"; review follow-ups“).
Sie beheben P12v6-M1 und P12v6-N1 bis N4 und bringen Nachbesserungen aus einem Code-Review:

- **WLED, Verlust aller Zonen:** Ein neuer Zustand `Mode::Released` neben `Active` und `Off`
  (`crates/rgb/src/wled.rs:522-544`). Verliert ein Controller zur Laufzeit alle Zonen, gibt `tick`
  den Streifen mit Schwarz und Timeout 1 s an WLED zurück, ohne Keepalives (`wled.rs:913-926`,
  `:942-948`); „alles aus“ dunkelt ihn mit Timeout 255 ab, das Ende von „aus“ gibt ihn wieder
  zurück, eine zurückkehrende Zone holt ihn per Bild zurück. Das Senden ist in `show`
  zusammengefasst (`wled.rs:672-704`).
- **Gemeinsamer Worker:** `Shared::clear_off` weckt den Worker einmal (`worker.rs:614-620`),
  `Ctx::wait` hat die Weckbedingung `!inner.off && self.seen_off.is_some()` (`worker.rs:1011-1014`),
  neu ist `Ctx::off_requested` (`worker.rs:971-974`).
- **Zonen:** 2D-Betrieb über `info.leds.matrix` erkannt und für Zonen abgelehnt (`wled.rs:214-227`,
  `:252-257`); `Segment 1` gilt als Nummer (`wled.rs:236-244`); `same_zone` vergleicht Namen auch
  außerhalb von ASCII ohne Rücksicht auf Groß- und Kleinschreibung (`wled.rs:230-234`, auch im Plan
  `spec.rs:195`); `learned` übernimmt Segmente auch aus Antworten ohne brauchbare Anzahl
  (`wled.rs:646-670`); der Plan prüft `led_count` bei einer Zone nicht mehr (`spec.rs:479-481`);
  neue Meldung beim Kopieren eines ganzen Streifens (`spec.rs:176-180`).
- **Einstellungen:** WLED-Text am Zonenfeld (`settings/src/choices.rs:691-694`), Hilfe der Suche
  für `zone` und neu `start_corner` (`settings/src/strings.rs:636-654`).
- **Doku:** `docs/rgb.md` (Abschnitt „A WLED strip in zones“, Regeln je Backend, Fehlersuche),
  `docs/settings.md` (Umbruch), `CHANGELOG.md`, `docs/reviews/README.md`.
- **Tests:** meine Tests aus Versuch 6 unverändert übernommen (nur der Dateikopf ist neu), dazu
  `a_strip_without_zones_goes_back_to_wled_until_a_zone_returns` (`crates/rgb/src/tests/wled.rs`).

Kriterien und Gewichte sind die aus Versuch 1 bis 6. Am Produktcode habe ich nichts geändert.
Meine Tests liegen unter `review-tests/phase-12-attempt-7-rgb.rs`, `…-config.rs` und
`…-settings.rs` (zum Ausführen vorübergehend eingehängt, danach wieder entfernt).

**Ergebnis:** Alle Befunde aus Versuch 6 sind behoben und belegt. Die Zustandsmaschine
`Active`/`Off`/`Released` ist klar und vollständig: Ich habe jeden Übergang gegen den UDP- und
HTTP-Mock geprüft (auch zwei Zonen, von denen erst eine, dann beide wegfallen und eine
zurückkommt). Die Änderung im gemeinsamen Worker ist sauber: Die neue Weckbedingung hängt am
Zustand, nicht an der Benachrichtigung, und wird vom nächsten `take` sofort aufgehoben. Gemessen
(500 ms, Housekeeping 20 ms in den Tests): ein OpenRGB-Worker ohne Ziel wacht vor „aus“ 25-mal
auf, während „aus“ 0-mal, danach 25-mal; kein Busy-Loop, kein zusätzliches Aufwachen im Ruhezustand.
`an_idle_worker_does_not_wake_up_while_off` und der Lasttest aus Phase 5 bleiben grün. Neu sind
zwei niedrige Befunde: `tesserac check` meldet einen `led_count` außerhalb 1–10000 bei einer
Zone weiter als Fehler, obwohl der Plan ihn jetzt übergeht, und ein bereits zurückgegebener
Streifen wird beim Beenden noch einmal für etwa eine Sekunde schwarz.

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
| Korrektheit der Geometrie und Laufzeit | 25 % | 9.1 | <ul><li>**M1 behoben:** Ohne Ziele erzeugt `send` kein Bild mehr, sondern `Released` (Frame) bzw. `Off` (`None`), die Streifenlänge kommt aus dem zuletzt gesendeten Bild (`wled.rs:876-881`). `tick` gibt zurück, wenn im Betrieb oder nach dem Ende von „aus“ keine Zone mehr da ist (`:916-926`); `Off` bleibt, solange „aus“ verlangt ist. Ein Streifen, an den nie gesendet wurde, wird nicht angefasst (`:673-675`).</li><li>Übergänge geprüft: Active → Released (1 + 2 Pakete mit Timeout 1, danach nichts), Released → Off (Schwarz mit 255, `wait_off` bestätigt), Off → Released (genau 3 Pakete), Released → Active (Bild mit Timeout 2, `active_since` neu, also keine falsche „Ignored“-Meldung nach der Rückkehr), teilweiser Verlust bleibt Active mit schwarzen LEDs der verlorenen Zone.</li><li>Worker: Die neue Bedingung greift nur mit `accept_frames`, `take` setzt `seen_off` beim ersten Aufruf ohne „aus“ zurück; eine Benachrichtigung, die während `tick` verloren geht, schadet nicht, weil der Zustand geprüft wird.</li><li>Prüfung im Released-Zustand läuft weiter (`mode != Off`), Meldungen sagen dann nicht mehr „Tessera sends its frames“ (`:811-812`).</li><li>**P12v7-N2:** Beim Beenden bekommt ein bereits zurückgegebener Streifen noch einmal dreimal Schwarz mit Timeout 1.</li></ul> |
| Korrektheit und Robustheit des Editors | 20 % | 8.9 | <ul><li>**N2 behoben:** eigener WLED-Text am Zonenfeld (Segment, Name oder Nummer, leer = ganzer Streifen), OpenRGB und Fusion 2 unverändert; Doc-Kommentar von `zoned` aktuell.</li><li>**N4 behoben:** Die Kopie eines ganzen Streifens meldet „… driven as a whole by device 'X': to split the strip, give both devices a zone …“; in der Fehlersuche von `rgb.md` eingetragen.</li><li>Suche: `zone` nennt WLED, `start_corner` hat einen Eintrag (mein Test grün).</li><li>**P12v7-N1:** `led_count = 0` bei einer Zone: Plan und Laufzeit übergehen ihn, `tesserac check` und die Einstellungen melden einen Fehler.</li></ul> |
| Feature-Vollständigkeit und Bedienbarkeit | 15 % | 9.0 | <ul><li>**N3 behoben:** `Segment 1` (WLEDs Anzeige eines unbenannten Segments, `data/index.js`: `"Segment "+i`) gilt als Nummer, ein echter Name „Segment 1“ geht vor; Groß-/Kleinschreibung auch für „Ä“/„ü“. Seltsame Schreibweisen („Segmentü1“, „€€€…“, „Segment -1“) führen zu einer Meldung, nie zu einem Absturz (`zone.get(..8)` statt Slicing).</li><li>**N1 behoben:** 2D wird aus `info.leds.matrix` erkannt (in WLED `json.cpp`: `if (strip.isMatrix) leds.createNestedObject("matrix")`) und mit einer klaren Meldung abgelehnt, auch wenn WLED erst zur Laufzeit auf 2D umgestellt wird; „Use main segment only“ und LED-Maps sind dokumentiert.</li><li>Grenze ohne Abzug: Eine Zone, die schon beim Start fehlt, lässt den Streifen bei WLED; „alles aus“ dunkelt ihn dann nicht ab (er war nie Tesseras). Folgerichtig, steht aber nicht in der Doku.</li></ul> |
| Performance und geringe Last | 10 % | 9.1 | <ul><li>Released: keine Keepalives, nach den zwei Kopien kein Paket mehr; der Worker tickt wie jeder Worker ohne Bild (Housekeeping plus Prüfung alle 30 s).</li><li>Off: unverändert ruhig (0 Schleifendurchläufe in 500 ms, auch aus Released heraus).</li><li>Das Ende von „aus“ kostet jedem Worker höchstens einen Durchlauf; bei Workern mit Zielen fällt er mit dem gleich folgenden Bild zusammen. Im Betrieb nur ein zusätzlicher Lock je `tick` (`ctx.targets()`), `off_requested` nur im Zustand `Off`.</li></ul> |
| Testqualität und Abdeckung | 10 % | 9.0 | <ul><li>Meine Tests aus Versuch 6 inhaltlich unverändert übernommen und grün (auch die zwei, die M1 belegten); der neue Mock-Test durchläuft den ganzen Kreis Zurückgeben → „aus“ → Zurückgeben ohne Bild → Zone zurück.</li><li>Unit-Tests für `matrix` in `parse_si`/`parse_state`, `Segment 1`, `segment  1`, Umlaute, Plan mit Kopie eines ganzen Streifens und Umlaut-Zonen.</li><li>Lücken, von meinen Tests geschlossen: Ruhe des Workers während „aus“ nach dem Zurückgeben, genaue Zahl der Pakete, Worker eines anderen Backends ohne Ziel, teilweiser Verlust, Zone, die nie gefunden wurde.</li></ul> |
| Codequalität und Vorbereitung auf Phase 11 | 10 % | 8.9 | <ul><li>`Mode` mit `timeout()` ersetzt das Paar `off`/`off_repeats`; `show` bündelt Statuswechsel, `active_since` und Senden für alle drei Zustände, `send` und `tick` bleiben kurz.</li><li>Die Änderung im Worker ist klein, kommentiert und betrifft andere Backends nur mit einem einzigen Durchlauf.</li><li>Kleinigkeiten: zwei neue Kommentarzeilen über 120 Zeichen (`wled.rs:43`, `:484`); nach Off → Released stellt `show` das alte Urteil wieder her, das noch „Tessera sends its frames, but …“ sagen kann (`:685-687`), bis die nächste Prüfung es ersetzt.</li></ul> |
| Dokumentation | 10 % | 9.0 | <ul><li>`rgb.md`: Name vor Nummer und `Segment 1`, Verhalten beim Verlust aller Zonen samt „alles aus“, die drei WLED-Einstellungen, die nicht passen, zwei Hinweise aus Versuch 6 (zwei Schreibweisen eines Hosts, Startecke mit `flip_x`), zwei neue Zeilen in der Fehlersuche; Modulkopf und `Probe` in `wled.rs` nennen `/json/si`.</li><li>Umbrüche in `settings.md`/`rgb.md` und die Leerzeile im CHANGELOG behoben; CHANGELOG nennt Zurückgeben und 2D.</li><li>Fehlt: dass eine von Anfang an fehlende Zone den Streifen auch bei „alles aus“ WLED überlässt.</li></ul> |

**Rechnung:** 0.25·9.1 + 0.20·8.9 + 0.15·9.0 + 0.10·9.1 + 0.10·9.0 + 0.10·8.9 + 0.10·9.0
= 2.275 + 1.780 + 1.350 + 0.910 + 0.900 + 0.890 + 0.900 = **9.005 ≈ 9.0**

## Status früherer Befunde

| Befund | Status | Beleg |
|---|---|---|
| **P12v6-M1** (Mittel) – alle Zonen verloren: letztes Bild eingefroren, „alles aus“ kommt nicht an | **behoben** | `wled.rs:876-890` (`Released`/`Off` ohne Ziele), `:913-926` (Zurückgeben in `tick`, auch nach „aus“), `worker.rs:614-620`, `:1011-1014`. Meine Tests `review_all_zones_lost_at_runtime_do_not_freeze_the_last_frame` und `review_all_off_reaches_a_controller_whose_zones_are_all_lost` sind übernommen und grün; dazu `a_strip_without_zones_goes_back_to_wled_until_a_zone_returns` und meine neuen Tests. |
| **P12v6-N1** (Niedrig) – rohe LED-Indizes vorausgesetzt | **behoben** | 2D über `info.leds.matrix` abgelehnt (`wled.rs:214-227`, `:252-257`, auch aus der laufenden Prüfung `:654-663`); „Use main segment only“ und LED-Maps in `rgb.md` („Zones do not fit with“) und im Modulkopf genannt. |
| **P12v6-N2** (Niedrig) – OpenRGB-Text am WLED-Zonenfeld | **behoben** | `choices.rs:691-694`; Doc-Kommentar von `zoned` (`ui/device_layout.rs:999-1001`); übernommener Test und mein `review_zone_hints_per_backend` grün. |
| **P12v6-N3** (Niedrig) – „Segment 1“, Groß-/Kleinschreibung nur ASCII, Vorrang undokumentiert | **behoben** | `segment_number` (`wled.rs:236-244`), `same_zone` (`:230-234`, auch `spec.rs:195`); Vorrang des Namens in `rgb.md` und in der Tabelle der Schlüssel. |
| **P12v6-N4** (Niedrig) – Meldung ohne Ausweg beim Duplikat eines ganzen Streifens | **behoben** | `spec.rs:176-180`, Test `wled_zones_share_one_controller` (Fall „copy of strip“), Zeile in der Fehlersuche von `rgb.md`. |
| Hinweis: ein Controller unter Hostname und IP | erledigt | Satz in den Regeln je Backend (`rgb.md`, WLED). |
| Hinweis: `flip_x`/`flip_y` spiegeln die Startecke | erledigt | `rgb.md`, Absatz zu `reverse`/`flip_x`. |
| Hinweis: Zonen brauchen bei jedem Start die HTTP-API | unverändert, dokumentiert | ohne Abzug |
| Kleinigkeiten (veraltete Kommentare, Umbrüche, Leerzeile im CHANGELOG) | behoben | `wled.rs` Modulkopf und `Probe`, `settings.md`, `rgb.md`, `CHANGELOG.md` |
| Frühere Phasen-12-Befunde, Hinweise aus Versuch 5, Feature-Grenzen | unverändert | ohne Abzug; Plan-Tests für OpenRGB, Fusion 2 und `copy_number` grün |

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

**P12v7-N1 – `led_count` außerhalb 1–10000 bei einer WLED-Zone: Laufzeit nimmt das Gerät, die
Prüfung meldet einen Fehler** (`crates/rgb/src/spec.rs:479-481`; `crates/config/src/validate.rs:1274-1276`)

Der Plan übergeht `led_count` bei einer Zone jetzt ganz, und `validate.rs:1248-1256` warnt
richtig „led_count has no effect with zone“. Die Bereichsprüfung am Ende von `rgb_device` läuft
aber weiter für jedes Gerät: `led_count = 0` bei `zone = "Zone 1"` ergibt in `tesserac check` und
in der Fehlerliste der Einstellungen „must be between 1 and 10000 (is 0)“ als **Fehler**, während
das Gerät läuft. Im Inspector des Device layout ist das Feld bei einer WLED-Zone ausgeblendet; die
Gerätseite bietet zwar **Remove** an, die Fehlermeldung zeigt aber auf ein Feld, das „keine
Wirkung“ hat. Belegt mit `review_led_count_with_a_zone_is_only_a_warning`
(`review-tests/phase-12-attempt-7-config.rs`, scheitert). Abhilfe: die Bereichsprüfung bei einer
WLED-Zone auslassen (die Warnung genügt), oder den Plan wieder prüfen lassen; beide Seiten sollten
dasselbe sagen.

**P12v7-N2 – Ein bereits an WLED zurückgegebener Streifen wird beim Beenden noch einmal etwa eine
Sekunde schwarz** (`crates/rgb/src/wled.rs:966-982`)

`close` sendet die Freigabe (Schwarz, Timeout 1 s, mit Kopien), sobald je ein Paket gesendet
wurde, unabhängig vom Zustand. Im Zustand `Released` zeigt WLED schon seine eigenen Effekte; beim
Beenden von Tessera, beim Neustart eines Workers (anderer `host`) oder nach einem Sendefehler
unterbricht das sie für etwa eine Sekunde. Belegt mit `review_shutdown_of_a_released_strip` (3
Pakete). Abhilfe: in `close` bei `Mode::Released` ohne offene Kopien nichts senden.

**Hinweise ohne Abzug:**
- Eine Zone, die schon beim Start fehlt, lässt den Streifen bei WLED; „alles aus“ (Sperre,
  Bildschirme aus) dunkelt ihn dann nicht ab, ein später zurückgegebener Streifen dagegen schon
  (`wled.rs:673-675`; mein Test `review_a_zone_never_found_sends_nothing_also_not_for_all_off`).
  Folgerichtig, ein Satz in `rgb.md` würde es klarstellen.
- Enges Zeitfenster beim Wechsel ganzer Streifen → Zonen zur Laufzeit: Ändern sich die Specs
  zwischen `ctx.specs_changed()` und der Prüfung auf leere Ziele in `tick` (`wled.rs:916-926`),
  sieht `tick` vor der Abfrage der Segmente keine Ziele und gibt den Streifen kurz zurück; der
  nächste Durchlauf holt ihn. Höchstens ein schwarzes Bild, nicht reproduziert.
- Nach Off → Released stellt `show` das Urteil von vor „aus“ wieder her (`wled.rs:685-687`); hieß
  es „Tessera sends its frames, but WLED … does not answer“, stimmt das bis zur nächsten Prüfung
  nicht ganz.
- Zwei neue Kommentarzeilen über der Zeilenbreite von 120 (`wled.rs:43`, `:484`).

## Ausgeführte Prüfungen

- **Stand:** Arbeitskopie auf `fab74db`, `git diff 93679ed fab74db` vollständig gelesen, dazu im
  Kontext: `stream`, `Ctx::wait`/`take`/`quiet`/`off_sent`, `Shared::publish`/`set_off`/`clear_off`,
  `DeviceManager::render`/`all_off` (wer `clear_off` wann ruft), `derive`/`derive_zones`,
  `query_strip`, `check`/`evaluate`, `close`, `validate.rs` für WLED-Geräte.
- **Übernahme der Tests:** `review_p12a6.rs` in rgb, config und settings mit den Dateien in
  `review-tests/phase-12-attempt-6-*.rs` verglichen: nur der Dateikopf ist anders, keine Annahme
  abgeschwächt.
- **WLED-Quellen (Web, nur gelesen):** `wled00/json.cpp` (Zeile 734 f.: `info.leds.matrix` nur bei
  `strip.isMatrix`), `wled00/data/index.js` (Zeile 839: `inst.n ? inst.n : "Segment "+i`). Die
  Annahmen von N1 und N3 stimmen.
- **Formatierung / Clippy** (Rust 1.97): `cargo fmt --all -- --check` sauber;
  `cargo clippy -j 2 -p tessera-config -p tessera-rgb -p tessera-settings -p tessera-fx
  -p tessera-cli --all-targets -- -D warnings` sauber; mit `--target x86_64-pc-windows-gnu` für
  rgb, settings und config sauber (nur die bekannte windres-Warnung); jeweils mit eingehängten
  Review-Tests.
- **Tests** (Debug, `-j 2`):
  - `tessera-rgb`: 292 bestanden, 8 ignoriert (darin meine 5 ersten Tests; ohne sie 287); der
    sechste (`review_shutdown_of_a_released_strip`) einzeln grün. WLED- und Review-Tests dreimal
    hintereinander grün (je 37 bestanden).
  - `tessera-config`: 329 Unit-Tests und alle Integrationstests bestanden (darin die
    Schemaprüfung und `review_p12a6`), mein `review_p12a7` **scheitert** wie erwartet (N1).
  - `tessera-settings`: 497 Unit-Tests und alle Integrationstests bestanden, mit meinen 2 Tests.
  - `tessera-fx --lib`: 274 bestanden.
- **Eigene Tests:**
  - `review-tests/phase-12-attempt-7-rgb.rs` (6 Tests, UDP- und HTTP-Mock): Released schläft
    während „aus“ (0 Durchläufe in 500 ms), Ende von „aus“ gibt genau einmal zurück (3 Pakete),
    danach unter 150 Durchläufe in 500 ms; OpenRGB-Worker ohne Ziel: 25 / 0 / 25 Durchläufe vor,
    während und nach „aus“; zwei Zonen mit teilweisem und vollständigem Verlust und Rückkehr; Zone
    von Anfang an unbekannt; Namen und Nummern (`Segment 1` gegen echten Namen, Umlaute, seltsame
    Schreibweisen ohne Absturz); Beenden eines zurückgegebenen Streifens (N2, protokolliert
    3 Pakete). Alle grün.
  - `review-tests/phase-12-attempt-7-config.rs` (1 Test): `led_count = 0` bei Zone **scheitert**
    (N1).
  - `review-tests/phase-12-attempt-7-settings.rs` (2 Tests): Suchhilfe für `zone` und
    `start_corner`, Hinweise des Zonenfelds je Backend. Grün.
  - Alle Kopien und die `mod`-Zeile danach wieder entfernt; `git status` zeigt nur die drei
    Dateien unter `review-tests/` und diesen Bericht.
- **Nicht durchgeführt:** GUI-Lauf, echter WLED-Controller (laut Auftrag keine Geräte im Netz).

## Nur am echten System prüfbar

- Läuft der Streifen an der Lochwand mit „Zone 1“ unten ab der Ecke oben rechts und „Zone 2“ oben
  ab der Ecke unten rechts so, wie die Effekte es erwarten (aus Versuch 6, unverändert offen)?
- Lädt man in WLED ein Preset mit anderen Segmenten, während Tessera sendet: Übernimmt WLED nach
  etwa einer Sekunde wieder seine Effekte, und holt Tessera den Streifen zurück, sobald das alte
  Preset wieder geladen ist (binnen etwa 30 s, dem Takt der Prüfung)?
- Meldet ein echter Controller im 2D-Betrieb `info.leds.matrix` so, wie die WLED-Quellen es zeigen?

## Was für 8.5 fehlt

Nichts, die Schwelle ist erreicht. Offen bleiben:

- P12v7-N1: Bereichsprüfung von `led_count` bei WLED-Zonen an den Plan angleichen und meinen Test
  übernehmen.
- P12v7-N2: Beim Schließen eines zurückgegebenen Streifens nichts mehr senden.
- Hinweise: Verhalten einer von Anfang an fehlenden Zone bei „alles aus“ in `rgb.md` nennen; zwei
  überlange Kommentarzeilen.

## Begründung der Note

- **Stark:** Der mittlere Befund ist gründlich gelöst, nicht nur der getestete Fall: Ein klarer
  Zustand `Released`, das Ende von „aus“ ohne Bild über eine kleine, zustandsbasierte Änderung im
  gemeinsamen Worker, die andere Backends nachweislich nicht belastet. Alle niedrigen Befunde sind
  behoben, die WLED-Annahmen an den Quellen geprüft, Doku und Fehlersuche aktuell, meine Tests
  übernommen.
- **Warum nicht höher:** Prüfung und Laufzeit sind sich bei `led_count` mit Zone nicht einig, und
  ein zurückgegebener Streifen flackert beim Beenden kurz schwarz. Zwei kleine Doku- und
  Formlücken.
- **Ergebnis:** 9.0, **BESTANDEN**.

# Review Phase 12 – RGB-Canvas: räumliche Anordnung der Geräte (Versuch 5, Nachprüfung)
**Note: 9.1 / 10** — **BESTANDEN** (Schwelle 8.5)

## Zusammenfassung

Nachgeprüft werden die Korrektur des niedrigen Befunds P12v4-N1 und der Hinweis zum Modulkopf aus
Versuch 4 (`phase-12-attempt-4.md`). Geprüfter Stand ist `dev` auf `28e2418`, darin:

- `eca2219`: `plain_match_of_a_copy` lässt Geräte mit nicht leerer `zone` aus
  (`crates/config/src/openrgb.rs:71-80`). Der Modulkopf (`:1-6`) sagt jetzt, dass die
  Einstellungen die Regel nur auf die automatisch hinzugefügten Controller anwenden. Dazu ein
  Gegenbeispiel im Validierungstest (`validate.rs:1625-1632`), `rgb.md:352-354`, CHANGELOG und
  die übernommenen Tests (`crates/rgb/src/tests/review_p12a4.rs`,
  `crates/settings/tests/review_p12a4.rs`);
- `75c8699` (Härtung der RGB-Mock-Tests) berührt auch die Phase-12-Tests mit Mock-Server
  (`review_p12a2.rs`). Bewertet ist das in `phase-5-attempt-9.md`.

Kriterien und Gewichte sind die aus Versuch 1 bis 4. Am Produktcode habe ich nichts geändert.
Mein Test liegt in `review-tests/phase-12-attempt-5-config.rs` (vorübergehend als
`crates/config/tests/review_p12a5.rs`).

**Ergebnis:** Der Befund ist behoben, ohne die Warnung für den Fall zu verlieren, für den sie
gemacht ist. Eine Zonen-Aufteilung („Desk Strip #1/#2/#3“ mit je einer `zone`) bleibt still.
Neben einer solchen Aufteilung wird ein Gerät des früheren Editors weiter gewarnt, mit der
richtigen Korrektur. Eine leere oder nur aus Leerzeichen bestehende `zone` zählt nicht als Zone.
Neue Befunde: keine.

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
| Korrektheit der Geometrie und Laufzeit | 25 % | 9.2 | Unverändert; die Bindung selbst ist nicht berührt (die Änderung betrifft nur die Warnung). Alle übernommenen Tests grün. |
| Korrektheit und Robustheit des Editors | 20 % | 9.2 | Unverändert. Die Einstellungen zeigen dieselben Warnungen wie `tesserac check`, weil sie dieselbe Validierung nutzen. |
| Feature-Vollständigkeit und Bedienbarkeit | 15 % | 9.1 | **Behoben:** P12v4-N1. Die Warnung gibt keinen schädlichen Rat mehr. Grenzen wie bisher: kein Monitor-Anker, Zonennamen von Hand, Pixel- statt physischer Größe. |
| Performance und geringe Last | 10 % | 8.9 | Unverändert. |
| Testqualität und Abdeckung | 10 % | 9.2 | <ul><li>Die Lücke aus Versuch 4 ist geschlossen: Unit-Test mit Zonen-Gerät und leerer Zone (`openrgb.rs:158-167`), Gegenbeispiel in der Validierung, mein früherer `obs_`-Test prüft jetzt das richtige Verhalten.</li><li>Mein Test ergänzt drei Zonen, eine gemischte Datei und die Fälle `zone = ""` und `zone = "   "`; alle grün.</li></ul> |
| Codequalität und Vorbereitung auf Phase 11 | 10 % | 9.2 | <ul><li>Drei Zeilen an der richtigen Stelle, mit Begründung im Doc-Kommentar.</li><li>Der Modulkopf ist jetzt ehrlich: gleiche Regel, verschiedene Eingabemengen.</li></ul> |
| Dokumentation | 10 % | 9.1 | <ul><li>`rgb.md:352-354` und CHANGELOG nennen die Ausnahme.</li><li>Kleinigkeit: Beide Stellen sind ungleichmäßig umgebrochen (`CHANGELOG.md:358-359`, `rgb.md:354`, kurze Zeilen mitten im Absatz).</li></ul> |

**Rechnung:** 0.25·9.2 + 0.20·9.2 + 0.15·9.1 + 0.10·8.9 + 0.10·9.2 + 0.10·9.2 + 0.10·9.1
= 2.300 + 1.840 + 1.365 + 0.890 + 0.920 + 0.920 + 0.910 = **9.145 ≈ 9.1**

## Status früherer Befunde

| Befund | Status | Beleg |
|---|---|---|
| P12v4-N1: Warnung für Altbestand trifft Zonen-Aufteilungen, ihr Rat macht das Gerät kaputt | **BEHOBEN** | <ul><li>`config/src/openrgb.rs:71-80` (`zone` nicht leer → keine Warnung).</li><li>Tests `openrgb.rs:158-167` und `validate.rs:1625-1632`; übernommen `review_p12a4.rs` (rgb und settings).</li><li>Mein `ok_p12a5_zone_splits_are_left_alone_and_old_devices_still_warned`: drei Zonen ohne Warnung; gemischte Datei mit genau einer Warnung an `rgb.devices[1]` mit `set match = "G.Skill Trident Z Neo #2"`; leere und Leerzeichen-Zone gewarnt; Fall des Auftraggebers gewarnt.</li></ul> |
| Hinweis: Modulkopf „they cannot disagree“ | **BEHOBEN** | `openrgb.rs:1-6`. |
| Hinweis: leeres `match` im FX-Dienst früher „jeder Controller“ | unverändert, im CHANGELOG genannt | ohne Abzug |

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig
Keine neuen.

**Hinweise ohne Abzug:**
- **Mehrdeutiger Fall:** `name = "X #2"`, `match = "X"`, `zone = "Z"` kann eine Zone des einzigen
  Controllers „X“ meinen oder die Zone eines zweiten Controllers gleichen Namens. Die Warnung
  schweigt jetzt in beiden Fällen. Das ist die vorsichtige Wahl: Der frühere Editor schrieb nie
  eine Zone für „#k“.
- **Lastempfindliche Mock-Tests:** `review_p12a2.rs` nutzt `fast_timing` (Antwortgrenzen 5 s).
  Siehe P5v9-N1 in `phase-5-attempt-9.md`; in meinen Belastungsläufen fiel er nicht aus.

## Ausgeführte Prüfungen

- **Arbeitskopie:** eigener Worktree, `git reset --hard dev` auf `28e2418`. Am Ende `cargo clean`.
- **Formatierung / Clippy:** `cargo +1.97.0 fmt --all -- --check` sauber;
  `cargo +1.97.0 clippy -p tessera-fx -p tessera-rgb -p tessera-config -p tessera-settings
  --all-targets --locked -- -D warnings` sauber, auch mit eingehängten Review-Tests.
- **Tests** (1.97.0, Debug), alle grün:
  - `tessera-config`: 377 bestanden;
  - `tessera-rgb`: 225 bestanden, 3 ignoriert;
  - `tessera-settings`: 289 bestanden, mit den drei üblichen `--skip`, darin `review_p12a4`.
- **Eigener Test:** `review-tests/phase-12-attempt-5-config.rs`: 1 von 1 grün, danach entfernt.
- **Code-Lektüre:** Diff von `eca2219`; `plain_match_of_a_copy` im Kontext der Validierung.
- **Nicht durchgeführt:** GUI-Lauf, echte Hardware, Ziel `x86_64-pc-windows-gnu`.

## Nur am echten System prüfbar

- Meldet `tesserac check` für die installierte Konfiguration des Auftraggebers ein „… #2“-Gerät,
  und treibt es nach der Korrektur den rechten Riegel?
- Weiter offen: Namen und Reihenfolge der echten Riegel in OpenRGB über Neustarts und Rescans.

## Was für eine höhere Note nötig wäre

- Absätze in `rgb.md` und CHANGELOG gleichmäßig umbrechen (Kleinigkeit).
- Unverändert: Monitor-Anker und physische Größen (Feature-Grenzen).

## Begründung der Note

- **Stark:** Minimale, gut begründete Korrektur. Die Warnung trifft jetzt genau den Altbestand,
  für den sie gedacht ist. Der Modulkopf beschreibt die Lage ehrlich.
- **Warum nicht höher:** Die bekannten Feature-Grenzen bleiben; die Änderung ist zu klein, um an
  den übrigen Teilnoten etwas zu ändern.
- **Ergebnis:** 9.1, **BESTANDEN**.

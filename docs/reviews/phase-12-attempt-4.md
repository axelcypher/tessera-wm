# Review Phase 12 – RGB-Canvas: räumliche Anordnung der Geräte (Versuch 4, Nachprüfung)
**Note: 9.1 / 10** — **BESTANDEN** (Schwelle 8.5)

## Zusammenfassung

Nachgeprüft werden die Korrekturen der zwei niedrigen Befunde aus Versuch 3
(`phase-12-attempt-3.md`). Geprüfter Stand ist `dev` auf `9ae6702`, darin `7fade73`:

- **P12v3-N2:** neues Modul `crates/config/src/openrgb.rs` mit `name_key`, `device_matcher`,
  `copy_number`, `listed_name`, `listed_copy`, `picked_copy` und `plain_match_of_a_copy`.
  `tessera-rgb` (`openrgb/mod.rs`, `spec.rs`) und die Einstellungen (`device_layout.rs`) nutzen
  es; die beiden eigenen Fassungen von `copy_number` sind entfernt.
- **Verhaltensänderung:** Ein leeres `match` bedeutet jetzt auch im FX-Dienst den Namen (vorher:
  jeder Controller).
- **P12v3-N1:** Die Validierung warnt bei `name = "X #k"` mit `match = "X"` und nennt die
  Korrektur (`validate.rs:787-798`); `rgb.md` und CHANGELOG erklären es.
- Meine Tests aus Versuch 3 sind übernommen (`crates/rgb/src/tests/review_p12a3.rs`,
  `crates/settings/tests/review_p12a3.rs`).

Kriterien und Gewichte sind die aus Versuch 1 bis 3. Am Produktcode habe ich nichts geändert.
Meine Tests liegen in `review-tests/phase-12-attempt-4-rgb.rs` und
`review-tests/phase-12-attempt-4-settings.rs`.

**Ergebnis:** Beide Befunde sind behoben. Am Rechner des Auftraggebers (zwei gleiche
Trident-Z-Neo-Riegel, RTX 2070 SUPER über OpenRGB) arbeitet alles wie beschrieben: Ein Gerät des
früheren Editors wird gewarnt, die vorgeschlagene Korrektur bindet den zweiten Riegel, die Warnung
verschwindet, und „Found by OpenRGB“ bildet in allen Fällen dieselbe Bindung nach wie
`tessera-rgb`. Neu ist ein niedriger Befund: Die Warnung trifft auch handgeschriebene
Zonen-Aufteilungen („X #1“/„X #2“ mit `zone`), und dort macht ihr Vorschlag das Gerät kaputt.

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
| Korrektheit der Geometrie und Laufzeit | 25 % | 9.2 | <ul><li>Geometrie unverändert, alle übernommenen Tests grün.</li><li>Die Bindung nutzt jetzt `picked_copy`/`name_key`: getrimmt und ohne Groß-/Kleinschreibung auf beiden Seiten; `listed_name` vergleicht jetzt ebenfalls getrimmt (vorher ungetrimmt).</li><li>Leeres `match` = Name: geprüft, „G.Skill Trident Z Neo #2“ mit `match = "  "` bindet den zweiten Riegel. Ein Gerät „Desk“ mit `match = ""` bindet jetzt keinen Controller mehr (vorher den ersten freien); im CHANGELOG genannt.</li></ul> |
| Korrektheit und Robustheit des Editors | 20 % | 9.2 | **Behoben:** P12v3-N2. `found_controllers` nutzt dieselben Funktionen (`device_matcher`, `listed_copy`, `picked_copy`). Mein Test bildet für ein ausstehendes Gerät mit leerem, nummeriertem, altem und fehlendem `match` jeweils genau die Bindung von `tessera-rgb` nach. **Rest ohne Abzug:** Die Einstellungen entscheiden „gepinnt“ weiter nur über die automatisch hinzugefügten Controller, `tessera-rgb` über alle (`device_layout.rs:429-431` sagt das offen). Abweichen kann das nur, wenn ein konfigurierter Controller selbst „X #k“ heißt. |
| Feature-Vollständigkeit und Bedienbarkeit | 15 % | 9.0 | <ul><li>Altbestand wird gefunden und mit der passenden Korrektur gemeldet (`tesserac check`, Einstellungen, Log des FX-Dienstes).</li><li>Gleich begrenzt wie bisher: kein Monitor-Anker, Zonennamen von Hand, Pixel- statt physischer Größe.</li></ul> |
| Performance und geringe Last | 10 % | 8.9 | Unverändert. `name_key` legt beim Binden kleine Strings an; das geschieht nur bei einer neuen Controller-Liste, nicht pro Frame. |
| Testqualität und Abdeckung | 10 % | 9.1 | <ul><li>Unit-Tests des gemeinsamen Moduls (Grenzfälle von `copy_number`, `listed_copy` mit „Strip #2 #2“, `picked_copy`, leeres `match`, Altbestand).</li><li>Validierungstest mit Gegenbeispielen.</li><li>Übernommene Review-Tests nutzen jetzt die gemeinsame Funktion statt eines Modells.</li></ul> **Lücke:** kein Test, dass die Warnung bei `zone` schweigt (P12v4-N1). |
| Codequalität und Vorbereitung auf Phase 11 | 10 % | 9.1 | <ul><li>Eine Regel an einer Stelle, klein und gut dokumentiert.</li><li>`candidates` ist einfacher geworden.</li><li>Kleinigkeit: Der Modulkopf sagt „so they cannot disagree“ (`openrgb.rs:3`); die Eingaben sind aber weiter verschieden (siehe oben).</li></ul> |
| Dokumentation | 10 % | 9.0 | <ul><li>`rgb.md:347-352` erklärt den Altbestand und die Korrektur; CHANGELOG nennt Warnung und leeres `match`.</li><li>Abzug: Der Rat der Warnung gilt nicht für Zonen-Aufteilungen (P12v4-N1).</li></ul> |

**Rechnung:** 0.25·9.2 + 0.20·9.2 + 0.15·9.0 + 0.10·8.9 + 0.10·9.1 + 0.10·9.1 + 0.10·9.0
= 2.300 + 1.840 + 1.350 + 0.890 + 0.910 + 0.910 + 0.900 = **9.100 ≈ 9.1**

## Status früherer Befunde

| Befund | Status | Beleg |
|---|---|---|
| P12v3-N1: alte „… #2“-Geräte bleiben vertauscht, ohne Warnung | **behoben** (Warnung mit Korrektur; Nebenwirkung P12v4-N1) | <ul><li>`config/src/openrgb.rs:69-74`, `validate.rs:787-798`, `rgb.md:347-352`, `CHANGELOG.md:333-337`.</li><li>Test `openrgb_copies_with_a_plain_match`.</li><li>Mein `ok_owner_old_layout_is_warned_and_the_proposed_fix_binds_the_second_stick`: Riegel, GPU, Riegel in Serverreihenfolge. Das alte Gerät treibt Riegel 1 (und der freie Riegel heißt ebenfalls „… #2“), eine Warnung mit `set match = "G.Skill Trident Z Neo #2"`; danach treibt es Riegel 2, keine Warnung, Riegel 1 und GPU werden automatisch hinzugefügt.</li></ul> |
| P12v3-N2: zwei Fassungen von `copy_number` | **behoben** (Rest ohne Abzug: verschiedene Eingabemengen) | <ul><li>`config/src/openrgb.rs` (gemeinsam), `rgb/src/openrgb/mod.rs:177-205`, `spec.rs:67`, `settings/src/device_layout.rs:405-447`, `:869`.</li><li>Leere Basis (`" #3"`) wird überall abgelehnt; `listed_name` getrimmt.</li><li>Mein `ok_found_by_openrgb_follows_the_shared_rule` (settings) und `ok_a_blank_match_means_the_name` (rgb): grün.</li></ul> |
| `review_p12a2.rs` (rgb) wartet 5 s | **behoben** | `review_p12a2.rs:23` nutzt `WAIT`. |

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

**P12v4-N1 – Die Warnung für Altbestand trifft auch Zonen-Aufteilungen, und ihr Rat macht das Gerät dort kaputt** — BESTÄTIGT (`obs_the_warning_for_a_zone_split_misleads`)
- **Fundstellen:** `crates/config/src/openrgb.rs:69-74` (`plain_match_of_a_copy` prüft nur Name
  und `match`), `crates/config/src/validate.rs:787-798`.
- **Fall:** Ein Controller „Desk Strip“ mit den Zonen „Left“ und „Right“, von Hand als zwei Geräte
  konfiguriert: `name = "Desk Strip #1"`, `match = "Desk Strip"`, `zone = "Left"` und
  `name = "Desk Strip #2"`, `match = "Desk Strip"`, `zone = "Right"`. Das funktioniert.
- **Folge:** `tesserac check` warnt beim zweiten Gerät „binds the first free controller called
  'Desk Strip' … set match = "Desk Strip #2"“. Wer dem Rat folgt, bekommt den Fehler „"desk strip
  #2" asks for controller #2 called "desk strip", but h:1 has 1“; die rechte Zone bleibt dunkel.
- **Wen es trifft:** Nur handgeschriebene Dateien; der Editor schreibt für Zonen-Kopien „Name 2“
  ohne `#`. Den Auftraggeber betrifft es nicht.
- **Fix:** Geräte mit `zone` überspringen (der frühere Editor schrieb für „… #2“ nie eine Zone),
  oder die Warnung als Bedingung formulieren („if OpenRGB lists several controllers called …“).
  Dazu ein Gegenbeispiel im Validierungstest.

**Hinweise ohne Abzug:**
- Der Modulkopf `openrgb.rs:3` verspricht „they cannot disagree“; `found_controllers` wendet die
  Regel aber nur auf die automatisch hinzugefügten Controller an. Der Kommentar dort ist ehrlich,
  der Modulkopf nicht ganz.
- Ein leeres `match` war bisher im FX-Dienst „jeder Controller“. Wer das so genutzt hat, sieht
  jetzt den Fehler „no controller … matches "<name>"“. Der CHANGELOG nennt die Änderung; die
  Fehlermeldung zeigt die verfügbaren Controller.

## Ausgeführte Prüfungen

- **Arbeitskopie:** eigener Worktree, `git reset --hard dev` auf `9ae6702`. Am Ende `cargo clean`.
- **Formatierung / Clippy:** `cargo +1.97.0 fmt --all -- --check` sauber;
  `cargo +1.97.0 clippy -p tessera-fx -p tessera-rgb -p tessera-config -p tessera-settings
  --all-targets --locked -- -D warnings` sauber, auch mit eingehängten Review-Tests.
- **Tests** (1.97.0, Debug), alle grün: `tessera-config` 258 Unit-Tests plus Integrationstests
  (Schema unverändert gültig); `tessera-rgb` 222 (3 ignoriert); `tessera-settings` 201 mit den
  drei üblichen `--skip`, dazu alle Integrationstests (`review_p12a3` 2, `review_p12a2` 9,
  `review_p12a1_*`, `review_regressions`).
- **Eigene Tests**, vorübergehend eingehängt und danach entfernt:
  - `review-tests/phase-12-attempt-4-rgb.rs` als `crates/rgb/src/tests/review_p12a4.rs`: 3 von 3
    grün (`ok_owner_old_layout_…`, `ok_a_blank_match_means_the_name`,
    `obs_the_warning_for_a_zone_split_misleads`);
  - `review-tests/phase-12-attempt-4-settings.rs` als `crates/settings/tests/review_p12a4.rs`:
    1 von 1 grün.
- **Code-Lektüre:** Diff von `7fade73` (config, rgb, settings, Doku, Tests).
- **Nicht durchgeführt:** GUI-Lauf, echte Hardware, Ziel `x86_64-pc-windows-gnu` (nicht
  installiert).

## Nur am echten System prüfbar

- **Altbestand beim Auftraggeber:** Meldet `tesserac check` für die installierte Konfiguration
  ein „… #2“-Gerät? Treibt es nach der Korrektur den rechten Riegel?
- Weiter offen: Namen und Reihenfolge der echten Riegel in OpenRGB über Neustarts und Rescans,
  Tausch gleich großer Monitore bei offenem Editor.

## Was für eine höhere Note nötig wäre

1. **P12v4-N1:** Warnung bei `zone` unterdrücken oder bedingt formulieren.
2. Modulkopf von `openrgb.rs` an die tatsächliche Gleichheit anpassen.

## Begründung der Note

- **Stark:** Eine Regel für beide Crates, mit Tests an einer Stelle. Der Altbestand wird gefunden
  und richtig korrigiert; der Fall des Auftraggebers ist Ende zu Ende geprüft.
- **Warum nicht höher:** Die neue Warnung gibt in einem handgeschriebenen Fall einen schädlichen
  Rat (N1).
- **Ergebnis:** 9.1, **BESTANDEN**.

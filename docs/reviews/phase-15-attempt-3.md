# Review Phase 15 – App-Regeln (Nachtrag: ODER-Bedingungen, Pfad in Varianten, App-Icons) (Versuch 3)
**Note: 8.98 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft werden drei Commits:

- `cdce359`: `{ any = [...] }`, `match = "any"` an Regel und Variante, `path` in Varianten,
  Auflösung in flache UND-Regeln (höchstens 64 je Regel), `check`, Doku und Schema.
- `4db4d1a`: App-Icons auf der Seite *App rules*, mit Pfadquellen, Wiederholung und Win32-Code.
- Aus `ab53301` nur die Bedingungs-Editoren in `ui/rules_page.rs`.

Die Auflösung ist korrekt. Sie ergibt genau die disjunktive Normalform. Ein Zufallsvergleich mit
einer Referenzauswertung findet keinen Unterschied (2 000 Regeln mit bis zu zwei Varianten,
16 000 Fenster). Die Zahl der flachen Regeln stimmt jeweils exakt, und eine Regel wird genau dann
abgelehnt, wenn es mehr als 64 sind. Die Grenze greift schon während der Rechnung. Auch eine sehr
tiefe Schachtelung mit exponentiell vielen Alternativen beendet die Prüfung sofort.
`windows_match = "first"`, der Vorrang der Aktionen innerhalb einer Regel und `forced` verhalten
sich auch mit doppelten flachen Regeln richtig. Der Icon-Code ist sauber. Jeder `unsafe`-Block hat
einen SAFETY-Kommentar, Handles und COM werden freigegeben, gelesen wird nur auf einem
Hintergrund-Thread, und Verknüpfungen werden nicht aufgelöst.

Ein neuer Befund betrifft Combine. Er ist Mittel, weil er das Verhalten stillschweigend ändert:
Bei `match = "any"` mit `path` verschiebt Combine den Pfad aus der ODER-Gruppe in das App
(P15v3-M1). Dazu kommen zwei niedrige Befunde.

## Bewertung

| Kriterium | Gewicht | Note | Begründung |
|---|---:|---:|---|
| Korrektheit & Robustheit | 35 % | 8.5 | Die Auflösung ist exakt (16 000 Zufallsfälle gegen die Referenz). Die 64er-Grenze ist exakt und frühzeitig. „first“, `applied_actions` und `forced` sind richtig, und die Abdeckung durch Community-Regeln läuft über die flachen Regeln. Abzug für P15v3-M1 (Combine ändert das Verhalten) und P15v3-N1 (der Editor kann eine leere Liste erzeugen). |
| Feature-Vollständigkeit | 20 % | 9.5 | Alle drei Wünsche des Auftraggebers sind umgesetzt: ODER in der Variante und im App, Pfad im „when“-Block, Icons für alle Apps. Dazu kommen `check`, die Texte und die Live-Prüfung in den Einstellungen. |
| Testqualität & Abdeckung | 15 % | 9.0 | Gute gezielte Tests: Grenze, tiefe Schachtelung, „first“ mit zwei Alternativen, Pfadquellen, Back-off, Logo-Auswahl. Combine mit `match` und die Editor-Operationen (Umschalten, Entfernen) deckt kein Test ab. |
| Performance / geringe Last | 10 % | 9.0 | Die Auflösung ist durch die Größe der Eingabe begrenzt. Die Icons werden im Hintergrund gesucht, und teure Quellen laufen nur für fehlende Apps. Für dauerhaft fehlende Icons wiederholt sich die volle Suche aber endlos (P15v3-N2). |
| Codequalität | 10 % | 9.0 | Klar gegliedert (`alternatives`/`combine`/`expand`, `PathSource` als Kette). `Rule::covers` liefert für Regeln mit `any` still `false` (nur in Tests genutzt). |
| Dokumentation | 10 % | 9.5 | Der Abschnitt „Alternatives (`any`)“, die Tabelle, CHANGELOG (mit dem Hinweis zum Downgrade) und das Schema sind korrekt. Das Schema bleibt mit `TESSERA_BLESS=1` unverändert. |

**Rechnung:** 0.35·8.5 + 0.20·9.5 + 0.15·9.0 + 0.10·9.0 + 0.10·9.0 + 0.10·9.5
= 2.975 + 1.9 + 1.35 + 0.9 + 0.9 + 0.95 = **8.975 ≈ 8.98**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P15v2-N1 (Niedrig) Warnung zum App erscheint je Variante | **behoben** | `p15v2_bug_app_warning_repeated_for_each_variant` läuft jetzt grün. |
| P15v2-N2 (Niedrig) `scratchpad = false`/`sticky = false` gilt als „schwebt“ | **behoben** | `crates/config/src/validate.rs:376` prüft `== Some(true)`. `p15v2_bug_variant_false_flag_drops_app_action` läuft grün. |
| P15-N3 (teilweise) `geometry`/`sticky` des Apps zählt für die Variante nicht | **unverändert offen** (Niedrig) | Nicht Gegenstand dieser Commits. |
| Neue Varianten als Inline-Liste statt `[[rules.windows]]` | **unverändert offen** (Niedrig) | Nicht Gegenstand dieser Commits. |

## Geprüft
- `git show cdce359 4db4d1a`, aus `ab53301` `matcher_editor`, `condition_list`, `ListMode`,
  `list_value`, `conditions_match_choice`, `variant_editor`. Außerdem `evaluate_from`,
  `applied_actions`, `decision`, `community::overrides`/`rule_executables` und
  `app_rules::combine`. Die Dateien im Umfang sind seit `ab53301` unverändert; `ac5dc1c` berührt
  sie nicht.
- `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings`: sauber.
- `cargo +1.97.0 test -p tessera-core -p tessera-config -p tessera-settings`: alles grün.
- `TESSERA_BLESS=1 cargo +1.97.0 test -p tessera-config`: Schema unverändert.
- Die drei Läufe fanden am 11.11. auf dem committeten Stand `ab53301` statt. Der Arbeitsbaum war
  bis auf unversionierte Dateien sauber. Die heutigen fremden, nicht committeten Änderungen
  (bar, fx, config, Doku) waren damals nicht vorhanden.
- **Eigene Tests:** `review-tests/phase-15-attempt-3.rs`, Hilfs-Crate außerhalb des Workspace mit
  dessen `Cargo.lock` und `target`. Kein Produktcode wurde berührt. 5 Tests: 4 bestätigen
  (Normalform mit 2 000 Regeln × 8 Fenstern und exakter Anzahl, keine Explosion vor der Grenze,
  Aktionen und `forced` mit Duplikaten, `check`). 1 schlägt absichtlich fehl (`p15v3_bug_*`,
  P15v3-M1). `review-tests/phase-15-attempt-2.rs` lief erneut: 5/5 grün. Diese Läufe kompilierten
  gegen den heutigen Arbeitsbaum. Die fremden Änderungen in `crates/config` betreffen die Regeln
  nicht.

## Neue Befunde

### P15v3-M1 (Mittel) – Combine verschiebt den Pfad aus einer `match = "any"`-Gruppe
`crates/settings/src/app_rules.rs:575`, `:602`, `:656-658`: Combine verlangt, dass alle
Mitglieder denselben `path` haben. Diesen Pfad legt es auf das App und entfernt ihn aus den
Varianten. Ein Mitglied mit `match = "any"`, `class`, `title` und `path` passte vorher auf
`exe UND (class ODER title ODER path)`. Danach passt es auf `exe UND path UND (class ODER title)`.
Der Vergleich der Ergebnisse je Variantenkombination (`flat_outcome`/`combined_outcome`) sieht
nur, welche Einträge passen, nicht, was die Bedingungen bedeuten. Deshalb fällt die Änderung nicht
auf. Beispiel: Ein Fenster einer anderen Kopie von `x.exe` mit der Klasse schwebte vorher und hat
danach keine Aktion mehr. Abhilfe: Combine ablehnen, wenn ein Mitglied `match = "any"` mit `path`
setzt (oder mit `class`/`title`, wenn es zum Standard-Eintrag wird). Test:
`p15v3_bug_combine_moves_the_path_out_of_an_any_group`.

### P15v3-N1 (Niedrig) – Entfernen der einzigen Bedingung einer Liste hinterlässt eine leere Liste
`crates/settings/src/ui/rules_page.rs:1410-1414`: Nur bei `len == 2` wird die Liste wieder zu
einer einzelnen Bedingung. Eine einelementige Liste aus der Datei, etwa `title = ["x"]` oder
`title = { any = ["x"] }`, wird über `matcher_editor` als Liste gezeigt. „Remove this
condition“ macht daraus `[]` bzw. `{ any = [] }`. Das ist ein Konfigurationsfehler
(`EmptyList`, auch von `check` gemeldet). Abhilfe: Bei `len == 1` den Schlüssel zurücksetzen
(`ctx.reset(path)`) oder „Remove“ deaktivieren.

### P15v3-N2 (Niedrig) – Für dauerhaft fehlende Icons wiederholt sich die volle Suche endlos
`crates/settings/src/ui/app_icons.rs` (`backoff`, `retry_due`) mit
`crates/settings/src/platform/mod.rs` (`app_icons`): Ein App ohne auffindbares Icon (beim
Auftraggeber 2 von 17) wird alle bis zu 16 Minuten erneut gesucht, solange die Seite offen ist. Jede
Suche liest wieder alle Start-Menü-Verknüpfungen per COM, alle Uninstall-Schlüssel und alle
Paketordner. Das läuft im Hintergrund und blockiert die Oberfläche nicht, ist aber unnötige Last.
Abhilfe: Nach einigen Versuchen nur noch bei Start des Apps oder neuem Pfad suchen, oder die
Ergebnisse der teuren Quellen für die Sitzung zwischenspeichern.

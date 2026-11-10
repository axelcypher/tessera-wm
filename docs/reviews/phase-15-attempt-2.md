# Review Phase 15 – App-Regeln (Nachprüfung: P15-M1, P15-N1 bis N5) (Versuch 2)
**Note: 9.1 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird Commit `2236d9f` („fix(rules): review findings of phase 15, attempt 1“). Er behebt die
Befunde aus `phase-15-attempt-1.md`. Alle sechs Befunde sind bearbeitet. Der Mittel-Befund P15-M1
und P15-N1 sind behoben. Die Tests `p15_bug_*` des ersten Versuchs laufen jetzt durch, und der
Zufallsvergleich von Combine mit der echten Engine findet in 20 000 Fällen keinen Unterschied.

Neu ist nur ein Nebeneffekt der Korrektur von P15-N3. `own_keys` übernimmt jetzt Aktion und
`scratchpad` des Apps. Dadurch wiederholt `tesserac check` Warnungen, die die App-Regel selbst
betreffen, einmal pro Variante (P15v2-N1). Außerdem gilt ein `scratchpad = false` oder
`sticky = false` einer Variante dort fälschlich als „schwebt“ (P15v2-N2). Beides betrifft nur
Hinweise von `check`, nicht das Verhalten. Deshalb sind beide Befunde Niedrig.

## Bewertung

| Kriterium | Gewicht | Note | Begründung |
|---|---:|---:|---|
| Korrektheit & Robustheit | 35 % | 9.0 | M1/N1 behoben: 20 000 Zufallsfälle gegen `RuleSet` ohne Unterschied. Mitglieder mit Varianten lehnt Combine weiterhin ab, also verwirft es `windows_match` gefahrlos. Die neue Prüflogik meldet manche Warnungen doppelt und übersieht andere (P15v2-N1, N2). |
| Feature-Vollständigkeit | 20 % | 9.0 | Alle sechs Befunde sind bearbeitet. Für N2 wurde statt der Blockform eine mehrzeilige Inline-Liste gewählt, begründet und annehmbar. |
| Testqualität & Abdeckung | 15 % | 9.0 | Ein Regressionstest für M1/N1 prüft gegen die echte Engine, der Patch-Test ist angepasst, für N3 gibt es vier neue Fälle. Die Wiederholung bei mehreren Varianten deckt kein Test ab. |
| Performance / geringe Last | 10 % | 9.5 | `combine_cached` vergleicht pro Frame nur noch die Regeln, statt bis zu 1 024 Masken zu rechnen. |
| Codequalität | 10 % | 9.0 | Kleine, gut kommentierte Änderungen. `own_keys` bestimmt „schwebt“ anders als `Rule::effective_action` (`is_some` statt `== Some(true)`). |
| Dokumentation | 10 % | 9.5 | N5 ist ergänzt, knapp und korrekt. |

**Rechnung:** 0.35·9.0 + 0.20·9.0 + 0.15·9.0 + 0.10·9.5 + 0.10·9.0 + 0.10·9.5
= 3.15 + 1.8 + 1.35 + 0.95 + 0.9 + 0.95 = **9.10**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P15-M1 (Mittel) Combine übernimmt `windows_match` eines Standard-Eintrags | **behoben** | `app_rules.rs:630` verwirft den Schlüssel. Eingereichter Test `combining_drops_windows_match_of_flat_rules` und `p15_bug_combine_copies_windows_match_of_a_default` laufen grün. Mitglieder mit Varianten weist Combine weiter ab (`app_rules.rs:572`), also kann ein wirksames `windows_match` nicht verloren gehen. |
| P15-N1 `windows_match` bleibt in einer Variante | **behoben** | `app_rules.rs:660`; `p15_bug_combine_keeps_windows_match_in_a_variant` grün. |
| P15-N2 neue Varianten als eine lange Zeile | **behoben** | `patch.rs:645-650`: eine Variante pro Zeile, weiterhin inline. Sie loaden mit dem vollständigen Loader, auch wenn die Regeln selbst als Inline-Array stehen (eigene Tests). |
| P15-N3 `check` prüft Varianten ohne die Schlüssel ihres Apps | **teilweise** | Abgedeckt sind `stack` bei schwebendem App sowie `slot` und `workspace` bei App im Scratchpad. Neue Nebenwirkungen siehe P15v2-N1 und N2. Ein `geometry`/`sticky` des Apps zählt für eine Variante weiter nicht (App mit `geometry` und Variante mit `stack`: keine Warnung). |
| P15-N4 `combine` läuft bei jedem Frame | **behoben** | `rules_page.rs:402` (`combine_cached`, thread-lokal, Schlüssel: Regeln und Mitglieder). |
| P15-N5 Doku: Ende von `manage` durch eine Variante | **behoben** | `docs/configuration.md:721-722`. |

## Geprüft
- `git show 2236d9f`, gelesen: `combine`, `new_item`/`new_inline_array`, `own_keys`, `scratchpad`,
  `stack_group`, `Rule::effective_action`, `applied_actions`, `combine_cached`, Doku-Absatz.
- `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings`: sauber. Der Lauf schließt
  fremde, nicht committete Änderungen in `daemon`/`fx` ein.
- `cargo +1.97.0 test -p tessera-core -p tessera-config -p tessera-settings`: alles grün.
- `review-tests/phase-15-attempt-1.rs` erneut ausgeführt: 6/6 grün, darunter beide `p15_bug_*`.
  Zufallsvergleich Combine gegen `RuleSet` im Release-Build mit 20 000 Fällen ohne Unterschied.
  Die Datei legt `cases: 2000` fest, und `PROPTEST_CASES` überschreibt das nicht. Deshalb lief der
  Vergleich mit einer Kopie, in der nur die Fallzahl auf 20 000 erhöht ist.
- **Eigene Tests:** `review-tests/phase-15-attempt-2.rs`, gleiche Hilfs-Crate, zusätzlich mit
  `tessera-config`. Kein Produktcode berührt. 5 Tests: 3 bestätigen (Combine schreibt und lädt
  mehrzeilige Varianten und verhält sich gleich, auch bei Inline-Regeln; Variantenschlüssel werden
  mit dem App beurteilt). 2 schlagen absichtlich fehl (`p15v2_bug_*`, P15v2-N1 und N2).

## Neue Befunde

### P15v2-N1 (Niedrig) – Warnungen zur App-Regel erscheinen einmal pro Variante
`crates/config/src/validate.rs:298` und `:306` mit `scratchpad()` ab `:318`: `own_keys` übernimmt
jetzt `action` und `scratchpad` des Apps. Ein App mit `scratchpad = true` und `action = "tile"`
(oder `"ignore"`) bekommt die Warnung deshalb für `rules[0]` und noch einmal für jede Variante,
z. B. `rules[0].windows[1].action`. Dabei setzt die Variante keine Aktion. Bei zwei Varianten sind
es drei gleiche Warnungen, zwei davon zeigen auf einen Schlüssel, den es nicht gibt. Abhilfe: In
`scratchpad()` die Warnungen zu `action`/`scratchpad` nur ausgeben, wenn die Variante den Schlüssel
selbst setzt. Test: `p15v2_bug_app_warning_repeated_for_each_variant`.

### P15v2-N2 (Niedrig) – `scratchpad = false`/`sticky = false` einer Variante gilt als „schwebt“
`crates/config/src/validate.rs:296`: `floats` prüft `is_some()`. Die Engine
(`Rule::effective_action`, `crates/core/src/rules.rs:537`) schwebt das Fenster aber nur bei
`Some(true)`. Mit `scratchpad = false` verwirft `own_keys` deshalb die Aktion des Apps, und Hinweise
fehlen: App `action = "ignore"` mit einer Variante `scratchpad = false`, `stack = "s"` bekommt
keine Warnung zum Stack. Hier fehlen also nur Hinweise, falsch gemeldet wird nichts. Abhilfe:
`== Some(true)` wie in der Engine. Test: `p15v2_bug_variant_false_flag_drops_app_action`.

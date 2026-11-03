# Review Phase 8 – Community-Regeln (Versuch 7, Nachprüfung)
**Note: 9.0 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird der Phase-8-Teil von `73102ad` (P8v6-N1: negierte Bedingungen auf Klasse oder Titel
zählen nur noch in eine Richtung; das Orakel des Property-Tests ist nach der Doku neu geschrieben),
auf `dev` (Stand `28e2418`). Kriterien, Gewichte und Format sind die von Versuch 6. Am Produktcode
habe ich nichts geändert.

Ergebnis:
- **P8v6-N1 ist behoben.** `compile_rule` gibt negierte Bedingungen nur noch frei, wenn die Regel
  die Anwendung nennt (`exe`, `path`). Ein negierter Titel zählt zusätzlich neben einer positiv
  eingegrenzten Klasse (`rules.rs:970-981`). Ein eingegrenzter Titel macht eine negierte Klasse
  nicht mehr zählbar. Die Kopie von Ableton Lives `ignore` hebt es weiter auf.
- **Das Orakel ist jetzt unabhängig.** Statt `narrow & 0b1101` (der Implementierung nachgebaut)
  formuliert `layered_oracle` die Regel der Doku (`rules.rs:2509-2549`). Der Generator erzeugt
  negierte Klassen *und* Titel (je etwa jede vierte Regel). Die alte Implementierung (`narrowed != 0`)
  verletzt das neue Orakel bei einer Regel „Titel eingegrenzt, Klasse negiert“ gegen ein `ignore`
  nur nach Klasse. Das ist genau der Fall des Befunds.
- **Property-Test** `layered_rules_with_coverage_follow_the_oracle` mit 20 000 Fällen grün,
  ebenso die übernommenen Reviewer-Tests `review_p8a6.rs` und alle früheren `review_p8a*`.
- **Nicht nachgemessen:** die Zählung auf der echten Community-Datei („11 von 143“). Eine Kopie
  von `applications.json` steht mir offline nicht zur Verfügung, die Probe-Tests brauchen
  `REVIEW_ASC`. Die Unit-Tests decken die Gegenrichtung mit konstruierten Regeln ab.

Keine neuen Befunde. Rechnerisch **9.01 ≈ 9.0**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.0 | Die Bedingung entspricht jetzt dem Kommentar und der Doku. Geprüft mit den Fällen: Titel eingegrenzt + Klasse negiert gegen `ignore` nach Klasse (nicht aufgehoben) und nach Titel (aufgehoben); Ableton-Kopie (aufgehoben); `exe` + negierte Klasse (aufgehoben); nur Negationen und Catch-alls (nicht aufgehoben). Property-Test grün. Kleiner Abzug: Die Zählung auf der echten Datei habe ich nicht wiederholt. |
| Feature-Vollständigkeit | 20 % | 9.1 | Unverändert vollständig; die Ausnahme für Kopien von Community-Regeln mit negiertem Titel bleibt erhalten. |
| Testqualität & Abdeckung | 15 % | 9.0 | Die Lücke aus Versuch 6 ist geschlossen: Das Orakel folgt der Doku, der Generator erzeugt beide Negationen, und der Unit-Test `a_negated_title_counts_next_to_a_narrowed_class` (`rules.rs:2166`) prüft beide Richtungen bis zur Auswertung (`compile_layered` + `evaluate`). Der Probe-Test auf der echten Datei läuft nur auf Abruf. |
| Performance / geringe Last | 10 % | 9.0 | Zwei Bit-Operationen statt einer; keine Änderung messbar. |
| Codequalität | 10 % | 8.9 | Die Zweiteilung ist kurz und mit Begründung kommentiert („Not the other way round: a title is narrowed down easily …“). Unverändert: Die Kompilierung hängt von Umgebungsvariablen ab (Profilpfade). |
| Dokumentation | 10 % | 9.0 | `configuration.md:766-777`, Doc-Kommentar von `Rule::covers` und `Narrowing::IfNamed` sowie CHANGELOG nennen beide Richtungen mit Beispiel (`title contains " - "` + `class != "Chrome_WidgetWin_1"`). |

Rechnung: 0.35·9.0 + 0.20·9.1 + 0.15·9.0 + 0.10·9.0 + 0.10·8.9 + 0.10·9.0
= 3.150 + 1.820 + 1.350 + 0.900 + 0.890 + 0.900 = **9.01 ≈ 9.0**

## Status der Befunde aus Versuch 6
| ID | Status | Beleg |
|---|---|---|
| P8v6-N1 (Niedrig) | **behoben** | `crates/core/src/rules.rs:970-981`; Doku `rules.rs:382-389`, `:781-785`, `docs/configuration.md:766-777`, CHANGELOG. Tests `a_negated_title_counts_next_to_a_narrowed_class` (`rules.rs:2166`), `crates/daemon/tests/review_p8a6.rs:116` (`a_narrowed_title_does_not_let_a_negated_class_lift_ignores_by_class`, früher `bug_…`, Zusicherungen unverändert); Orakel `rules.rs:2509-2549`. |

## Prüfung des Orakels
- `masked_rule` erzeugt für eine nicht breite, betrachtete Eigenschaft je nach Bit eine negierte
  (`!= "x"`) oder eine positive Bedingung; breite Bedingungen bleiben breit, auch wenn das
  Negationsbit gesetzt ist. `layered_oracle` rechnet `narrow = looks & !broad`,
  `positive = narrow & !negated` und gibt eine negierte Klasse nur mit `names_app` frei, einen
  negierten Titel mit `names_app || class_positive`. Das ist wörtlich die Doku.
- Gegenprobe im Kopf: Die Bedingung von vor `73102ad` (`narrowed != 0 → narrowed |= if_named`)
  liefert für `looks = Klasse|Titel`, `negated = Klasse` und ein Basis-`ignore` nur nach Klasse
  „aufgehoben“, das Orakel „nicht aufgehoben“. Der Test hätte P8v6-N1 also gefunden.

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `28e2418`; `cargo +1.97.0`.
- **Diffs gelesen:** `git show 73102ad -- crates/core/src/rules.rs docs/configuration.md CHANGELOG.md crates/daemon/tests/review_p8a6.rs`.
- `cargo +1.97.0 clippy -p tessera-core -p tessera-config -p tessera-daemon --all-targets --locked -- -D warnings` sauber; `cargo fmt --all -- --check` sauber.
- `cargo +1.97.0 test -p tessera-core --release` → 322 bestanden, 1 ignoriert.
- `PROPTEST_CASES=20000 … layered_rules_with_coverage_follow_the_oracle` → grün (2 s).
- `cargo +1.97.0 test -p tessera-daemon` (Debug) → `review_p8a1` bis `review_p8a6` grün
  (11, 6, 10, 9, 7 + 1 ignoriert, 5; ohne `REVIEW_ASC`).

## Gefundene Probleme
Keine neuen Befunde (Kritisch, Hoch, Mittel, Niedrig: keine).

## Nur unter echtem Windows bzw. mit der echten Datei prüfbar
- Die Zählung „11 von 143“ für `title contains " - "` + `class != "Chrome_WidgetWin_1"` auf der
  aktuellen `applications.json` (`REVIEW_ASC=… cargo test -p tessera-daemon --release --test review_p8a6 -- --nocapture`).

## Begründung der Note
Der Befund ist an der Ursache behoben, und der Test, der ihn hätte finden sollen, ist jetzt von der
Implementierung unabhängig und hätte ihn gefunden. Doku und Kommentar beschreiben dieselbe Regel.
Einziger Abzug: Die Zahl auf der echten Datei ist nicht nachgemessen.

Rechnerisch **9.01 ≈ 9.0**. **BESTANDEN.**

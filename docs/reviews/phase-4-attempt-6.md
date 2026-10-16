# Review Phase 4 – Statusleiste tessera-bar (Versuch 6, Nachprüfung: P4v5-N1)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Kurze Nachprüfung des Phase-4-Teils von `6120011` („overrides checked in file order“), Stand
`28e2418`. Kriterien und Gewichte sind die von Versuch 5. Am Produktcode habe ich nichts geändert.

- **P4v5-N1 ist behoben.** `floating_bar` merkt sich die sicher angewandten Overrides (`applied`,
  `crates/config/src/validate.rs:558`, `:566`). Ein Override mit unsicherer Auswahl („primary“,
  Modellname) wird jetzt geprüft, indem `[bar]` neu aufgebaut und darauf **in Dateireihenfolge**
  dieser Override und alle sicheren angewandt werden (`:577-591`). Ein späterer Override, der zur
  Laufzeit gewinnt, überschreibt also den früheren. Die übrigen unsicheren Overrides bleiben außen
  vor; sie werden je für sich geprüft, wie im Doc-Kommentar beschrieben.
- **Die Reviewer-Tests sind übernommen** (`crates/config/tests/review_p4v5.rs`). Der frühere
  `obs_`-Test für P4v5-N1 ist zum Positivtest
  `ok_an_earlier_override_is_checked_before_a_later_one` umgebaut und prüft beide Richtungen:
  - Der spätere Override setzt die Höhe: keine Warnung.
  - Der spätere Override lässt die Höhe unberührt: weiter eine Warnung.

Keine neuen Befunde. Rechnerisch **8.93 ≈ 8.9**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.1 | Die Prüfung folgt jetzt der Laufzeitregel („later entries win“). Die Fälle mit früherem unsicheren und späterem sicheren Override sind in beide Richtungen getestet, die übrigen Fälle pro Monitor bleiben grün. Unverändert: die Annahme „Eintrag i = Monitor i“ und der Rest von V2-N2. |
| Feature-Vollständigkeit (vs. yasb) | 20 % | 8.5 | Unverändert. |
| Testqualität & Abdeckung | 15 % | 9.1 | Die Lücke aus Versuch 5 (kein Test mit unsicherer Auswahl vor einem sicheren Override) ist geschlossen. |
| Performance / geringe Last | 10 % | 8.9 | Je unsicherem Override ein weiterer Durchlauf über die Overrides; nur in `tesserac check`. |
| Codequalität | 10 % | 8.9 | Kleiner, kommentierter Eingriff (`// In file order, as at run time … (P4v5-N1)`). `floating_bar` bleibt lang und verschachtelt. |
| Dokumentation | 10 % | 9.0 | Unverändert; der Doc-Kommentar von `floating_bar` („applied in order“) stimmt jetzt auch für unsichere Auswahlen. |

Rechnung: 0.35·9.1 + 0.20·8.5 + 0.15·9.1 + 0.10·8.9 + 0.10·8.9 + 0.10·9.0
= 3.185 + 1.700 + 1.365 + 0.890 + 0.890 + 0.900 = **8.93 ≈ 8.9**

## Status der Befunde aus Versuch 5
| ID | Status | Beleg |
|---|---|---|
| P4v5-N1 (Niedrig) | **behoben** | `crates/config/src/validate.rs:558`, `:566`, `:577-591`; `crates/config/tests/review_p4v5.rs` (4 Tests, grün). |
| V3-N6 (Migration), `--stats` unter Windows | **unverändert offen** (bewusst) | nicht Gegenstand. |

## Ausgeführte Prüfungen
- `git show 6120011 -- crates/config/src/validate.rs crates/config/tests/review_p4v5.rs` gelesen.
- `cargo +1.97.0 clippy -p tessera-config --all-targets --locked -- -D warnings` sauber; `cargo fmt --all -- --check` sauber.
- `cargo +1.97.0 test -p tessera-config`: Bibliothek 260, `review_p4v5` 4, `review_p4v4` 5, `review_p4v2` 19, `review_p4_migrate` 4 und alle übrigen Test-Binärdateien grün.

## Gefundene Probleme
Keine neuen Befunde (Kritisch, Hoch, Mittel, Niedrig: keine).

## Begründung der Note
Die falsche Warnung ist an der Ursache behoben: Die Prüfung wendet Overrides jetzt in derselben
Reihenfolge an wie die Leiste zur Laufzeit. Beide Richtungen sind getestet.

Rechnerisch **8.93 ≈ 8.9**. **BESTANDEN.**

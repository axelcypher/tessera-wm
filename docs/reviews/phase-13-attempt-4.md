# Review Phase 13 – Stapel-Gruppen in Fensterregeln (Versuch 4, Nachprüfung)
**Note: 9.1 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird die Korrektur von P13v3-N1 in `dbc1382`, auf `dev` zusammengeführt (Stand
`03af3c6`). Kriterien und Gewichte sind die der Versuche 1 bis 3. Am Produktcode habe ich nichts
geändert.

Ergebnis:
- **P13v3-N1 ist behoben.** `enforce_rules` merkt sich vor dem Herauslösen, ob das Fenster
  fokussiert war (`crates/core/src/wm/events.rs:796-797`). Geht es außer Sicht, fordert der Kern
  `request_focus(None, false)` an (`:827-829`), wie `send-to-workspace`. Mit einem zweiten Fenster
  auf dem verlassenen Arbeitsbereich bekommt dieses Fokus und Vordergrund, mit und ohne Gruppe
  (eigene Tests). Doku (`docs/configuration.md:690-695`) und CHANGELOG nennen den Fall.
- **Neu, Niedrig (P13v4-N1):** Die übernommenen Tests `p13v3_*_moves_the_focus` prüfen nur, dass
  Fokus und Vordergrund *nicht* Telegram sind. Das war schon vor dem Fix so („focused None,
  foreground None“, `phase-13-attempt-3.md`). Die Tests unterscheiden den Fix also nicht von
  seinem Fehlen.
- Die Stapel-Property-Tests sind mit je 300 000 Fällen grün (`phase-1-attempt-10.md`).

Rechnerisch **9.135 ≈ 9.1**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.2 | Fix an der richtigen Stelle, gleich wie `transfer_focused`; der Fokus geht an das nächste Fenster des verlassenen Arbeitsbereichs (eigene Tests, mit und ohne Gruppe). Stapel-Property-Tests 2 × 300 000 grün. |
| Erfüllung des Auftrags | 20 % | 9.3 | Unverändert erfüllt. |
| Testqualität & Abdeckung | 15 % | 8.9 | Reviewer-Tests übernommen und in Zusicherungen verwandelt. Abzug: P13v4-N1 (die beiden Fokus-Tests sind auch ohne Fix grün). |
| Konfiguration & Doku | 10 % | 9.1 | Der Satz zur erzwungenen Regel nennt jetzt den Fall außer Sicht, auch ohne Gruppe. |
| Einstellungsanwendung/Bedienung | 10 % | 9.0 | Unverändert (nicht Gegenstand). |
| Codequalität | 10 % | 9.1 | Zwei Zeilen und ein Kommentar; `was_focused` und `in_view` sind sauber getrennt. |

Rechnung: 0.35·9.2 + 0.20·9.3 + 0.15·8.9 + 0.10·9.1 + 0.10·9.0 + 0.10·9.1
= 3.220 + 1.860 + 1.335 + 0.910 + 0.900 + 0.910 = **9.135 ≈ 9.1**

## Status der Befunde aus Versuch 3
| ID | Status | Beleg |
|---|---|---|
| P13v3-N1 (Niedrig) | **behoben** | `events.rs:796-797`, `:827-829`; Doku `configuration.md:690-695`, CHANGELOG. Tests `p13v3_enforced_join_into_a_stack_out_of_view_moves_the_focus`, `p13v3_enforced_move_out_of_view_without_a_group_moves_the_focus` (schwach, P13v4-N1); meine `p13v4_ok_*` belegen die Wirkung. |

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `03af3c6`; `cargo +1.97.0`.
- **Diffs gelesen:** `git show dbc1382 -- crates/core/src/wm/events.rs crates/core/src/wm/tests_p13v3.rs docs/configuration.md CHANGELOG.md`.
- Lints sauber (siehe `phase-1-attempt-10.md`); `tessera-core` (Release) 363 bestanden, 1 ignoriert.
- `stack_group_random_sessions_hide` und `_minimize` mit je 300 000 Fällen grün (232 s, 242 s).
- **Eigene Tests:** `review-tests/phase-13-attempt-4.rs`, per `include!` am Ende von
  `crates/core/src/wm/tests.rs` eingebunden und danach wieder entfernt. Grün:
  `p13v4_ok_enforced_move_out_of_view_focuses_the_neighbour` und
  `p13v4_ok_enforced_join_out_of_view_focuses_the_neighbour`. Ausgabe in beiden Fällen:
  „focused Some(WindowId(3)); foreground Some(WindowId(3))“ (Notepad, das Fenster neben Telegram).
  Einen Gegenlauf ohne Fix habe ich nicht gemacht, weil ich den Produktcode nicht ändere. Nach dem
  Code von `03af3c6` ohne die neue Zeile gäbe es keinen `Focus`-Effekt, und der Vordergrund bliebe
  `None`.

## Gefundene Probleme

### Kritisch, Hoch, Mittel
Keine.

### Niedrig

**P13v4-N1 – Die übernommenen Fokus-Tests erkennen das Fehlen des Fixes nicht**
- Fundstelle: `crates/core/src/wm/tests_p13v3.rs:100-102`.
- Zugesichert wird `focused() != Telegram` und `foreground != Telegram`. Vor dem Fix ergab
  derselbe Ablauf „focused None, foreground None“. Das erfüllt beide Zusicherungen. Ohne weiteres
  Fenster auf dem verlassenen Arbeitsbereich führt auch der Fix zu `FocusDesktop`, und das
  Testgerüst setzt den Vordergrund dann ebenfalls auf `None` (`tests.rs:336-339`).
- Fix: `review-tests/phase-13-attempt-4.rs` übernehmen (ein zweites Fenster auf „main“,
  Zusicherung `focused() == Some(notepad)`), oder im bestehenden Test einen
  `FocusDesktop`-Effekt verlangen.

## Begründung der Note
P13v3-N1 ist klein, richtig und wie `send-to-workspace` behoben. Doku und CHANGELOG ziehen mit.
Abzug gibt es nur dafür, dass die übernommenen Tests den Fix nicht absichern.

Rechnerisch **9.135 ≈ 9.1**. **BESTANDEN.**

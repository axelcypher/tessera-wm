# Review Phase 15 – App-Regeln (Nachprüfung: P15v3-M1, P15v3-N1/N2) (Versuch 4)
**Note: 8.83 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird der Teil von Commit `83b0b7a`, der die Befunde aus `phase-15-attempt-3.md` behebt.
Betroffen sind `crates/settings/src/app_rules.rs` (`combine`), `crates/settings/src/ui/rules_page.rs`
(`condition_list`) und `crates/settings/src/ui/app_icons.rs` (`retry_due`).

Alle drei Befunde sind behoben. Combine lehnt jetzt ab, wenn die Mitglieder einen `path` teilen und
eines `match = "any"` setzt. Ein Zufallsvergleich zwischen Combine und Regel-Engine findet keinen
Unterschied mehr. Dabei wurden 2 500 Regelsätze erzeugt, davon 872 zusammengefasst und 575 wegen
`match = "any"` abgelehnt; verglichen wurden 6 976 Fenster. Der absichtlich fehlschlagende Test
`p15v3_bug_*` kehrt jetzt früh zurück, weil Combine ablehnt.

Die Behebung von P15v3-N2 bringt allerdings eine neue Last. Nach den sechs zeitgesteuerten
Versuchen fordert die Seite *App rules* bei jedem Frame sofort den nächsten Frame an (P15v4-M1).
Dazu kommt ein niedriger Befund: Die Ablehnung ist etwas zu breit (P15v4-N1).

## Bewertung

| Kriterium | Gewicht | Note | Begründung |
|---|---:|---:|---|
| Korrektheit & Robustheit | 35 % | 9.0 | Die Ablehnung schließt die Bedeutungsänderung aus. Der Zufallsvergleich (6 976 Fenster) zeigt keinen Unterschied. Ohne `path` bleibt `match = "any"` an der Variante, und die Bedeutung bleibt gleich. Das Entfernen der letzten Bedingung entspricht jetzt „any value“. Abzug für P15v4-M1. |
| Feature-Vollständigkeit | 20 % | 9.5 | Unverändert; das Zusammenfassen ohne Pfad bleibt möglich. |
| Testqualität & Abdeckung | 15 % | 8.5 | Es gibt gezielte Unit-Tests für die Ablehnung (mit Gegenprobe ohne Pfad) und für `retry_due` nach dem Aufgeben. Die Planung des nächsten Frames prüft kein Test; genau dort liegt P15v4-M1. Für N1 gibt es keinen Test (UI-Code). |
| Performance / geringe Last | 10 % | 6.5 | Die volle Suche wiederholt sich nicht mehr endlos. Dafür zeichnet die Seite nach dem Aufgeben ununterbrochen neu (P15v4-M1). Das ist mehr Last als der ursprüngliche Befund. |
| Codequalität | 10 % | 9.0 | Die Änderungen sind klein, an der richtigen Stelle und kommentiert. |
| Dokumentation | 10 % | 9.5 | Die Meldung der Ablehnung ist verständlich, und die Kommentare nennen die Befunde. Eine Doku-Änderung ist nicht nötig. |

**Rechnung:** 0.35·9.0 + 0.20·9.5 + 0.15·8.5 + 0.10·6.5 + 0.10·9.0 + 0.10·9.5
= 3.15 + 1.9 + 1.275 + 0.65 + 0.9 + 0.95 = **8.825 ≈ 8.83**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P15v3-M1 (Mittel) Combine verschiebt den Pfad aus einer `match = "any"`-Gruppe | **behoben** | `app_rules.rs:579-589` lehnt ab. `p15v3_bug_combine_moves_the_path_out_of_an_any_group` kehrt früh zurück (grün). `p15v4_ok_combine_keeps_the_outcome` findet keinen Unterschied. Die Prüfung umfasst auch `{ any = [...] }` in class und title sowie `match = "any"` an Standard-Einträgen ohne Pfad: Dort wird `match` an das App übernommen und wirkt ohne class, title und path nicht. |
| P15v3-N1 (Niedrig) Entfernen der einzigen Bedingung hinterlässt eine leere Liste | **behoben** | `rules_page.rs:1413-1416` ruft bei `len == 1` `ctx.reset(path)` auf, wie „any value“ in `condition_row`. Bei `{ any = ["x"] }` ist `path` der Schlüssel selbst, nicht `…any`, also bleibt keine leere Tabelle zurück. Eine Variante ohne Bedingung meldet die Prüfung weiterhin (`NoCondition`). |
| P15v3-N2 (Niedrig) Endlose volle Suche nach fehlenden Icons | **behoben**, aber mit neuem Befund P15v4-M1 | `app_icons.rs:194`: nach `TIMED_ATTEMPTS = 6` nur noch beim Start des Apps oder bei neuem Pfad. |
| P15-N3 (teilweise), Inline-Liste statt `[[rules.windows]]` | **unverändert offen** (Niedrig) | Nicht Gegenstand dieses Commits. |

## Geprüft
- `git show 83b0b7a` (Teile in `app_rules.rs`, `ui/rules_page.rs` und `ui/app_icons.rs`). Seit
  `83b0b7a` gibt es keine weiteren Commits.
- `cargo +1.97.0 clippy -p tessera-settings --all-targets -- -D warnings`: sauber.
- `cargo +1.97.0 test -p tessera-settings`: alles grün (353 Unit-Tests und die Integrationstests).
- Beide Läufe kompilierten gegen den Arbeitsbaum. In `crates/settings` weicht nur die fremde,
  nicht committete Datei `ui/widget_editor.rs` ab; die Läufe zeigten keinen Fehler.
- **Eigene Tests:** `review-tests/phase-15-attempt-4.rs` in derselben Hilfs-Crate wie Versuch 3,
  mit dem `Cargo.lock` und `target` des Workspace. Kein Produktcode wurde berührt.
  - `p15v4_ok_combine_keeps_the_outcome` vergleicht Combine mit der Engine an zufälligen Fenstern.
    Bei `action = "ignore"` wird nur die Aktion verglichen, weil das Fenster dann nicht verwaltet
    wird.
  - `p15v4_ok_refusal_also_without_other_alternatives` belegt P15v4-N1.
  - Beide sind grün. `review-tests/phase-15-attempt-3.rs` lief erneut: 5/5 grün.

## Neue Befunde

### P15v4-M1 (Mittel) – Nach dem Aufgeben zeichnet die Seite *App rules* ununterbrochen neu
`crates/settings/src/ui/app_icons.rs:134-146` und `:194`: `update` läuft bei jedem Frame der Seite
(`rules_page.rs:52`). Für ein fehlendes Icon mit `failed >= TIMED_ATTEMPTS` ist `retry_due` nach
Ablauf des Back-offs dauerhaft `false`. Dann berechnet der `else`-Zweig weiter
`left = backoff(last.failed).saturating_sub(waited)`, und das ergibt `0`. Am Ende folgt
`ctx.request_repaint_after(Duration::ZERO)`. Etwa 32 Minuten nach der ersten Suche, also 16 Minuten
nach dem sechsten Fehlschlag, rendert die Seite deshalb mit voller Bildrate, solange sie offen ist.
Beim Auftraggeber trifft das 2 von 17 Apps. Die Last ist dauerhaft und größer als die seltene
Hintergrundsuche aus P15v3-N2. Abhilfe: Im `else`-Zweig keine Wartezeit vormerken, wenn
`last.failed >= TIMED_ATTEMPTS`. Ein Start des Apps oder ein neuer Pfad löst ohnehin einen Frame
aus. Dazu ein Test, der nach dem Aufgeben keinen sofortigen Frame mehr erwartet.

### P15v4-N1 (Niedrig) – Die Ablehnung trifft auch Einträge, deren einzige Alternative der Pfad ist
`crates/settings/src/app_rules.rs:581-589`: Ein Eintrag mit `match = "any"` und `path`, aber ohne
`class`/`title`, bedeutet `exe UND path`. Das bleibt beim Zusammenfassen gleich, trotzdem lehnt
Combine ab, und die Meldung spricht von „the path among them“. Das ist selten und sicher, aber
unnötig. Abhilfe: nur ablehnen, wenn der Eintrag zusätzlich `class` oder `title` hat (Test:
`p15v4_ok_refusal_also_without_other_alternatives`).

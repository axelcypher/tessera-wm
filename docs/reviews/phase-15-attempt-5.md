# Review Phase 15 – App-Regeln (Nachprüfung: P15v4-M1, P15v4-N1) (Versuch 5)
**Note: 9.35 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird Commit `4b770ff`. Er behebt die Befunde aus `phase-15-attempt-4.md` in
`crates/settings/src/ui/app_icons.rs` (Planung des nächsten Frames) und
`crates/settings/src/app_rules.rs` (`combine`).

Beide Befunde sind behoben. Nach den zeitgesteuerten Versuchen merkt `update_at` für ein fehlendes
Icon keine Wartezeit mehr vor. Die Seite *App rules* fordert also keinen sofortigen Frame mehr an.
Combine lehnt nur noch ab, wenn ein Eintrag mit `match = "any"` neben dem Pfad auch `class` oder
`title` hat. Ein Regressionsfehler fand sich nicht. Offen bleibt eine kleine Testlücke (P15v5-N1).

## Bewertung

| Kriterium | Gewicht | Note | Begründung |
|---|---:|---:|---|
| Korrektheit & Robustheit | 35 % | 9.5 | `timed_retry_in` liefert nach `TIMED_ATTEMPTS` `None`. Sind alle fehlenden Icons aufgegeben, bleibt `next` leer und es folgt kein `request_repaint_after`. Die engere Ablehnung erhält die Bedeutung: Der Zufallsvergleich findet bei 7 088 Fenstern keinen Unterschied, der gezielte Vergleich ebenfalls nicht. |
| Feature-Vollständigkeit | 20 % | 9.5 | Einträge, deren einzige Alternative der Pfad ist, lassen sich jetzt zusammenfassen. |
| Testqualität & Abdeckung | 15 % | 8.5 | Es gibt Unit-Tests für `timed_retry_in` und für die zugelassene Zusammenfassung. Die Frame-Planung in `update_at` selbst prüft aber kein Test (P15v5-N1). |
| Performance / geringe Last | 10 % | 9.5 | Nach dem Aufgeben fallen kein Dauer-Neuzeichnen und keine volle Suche mehr an. |
| Codequalität | 10 % | 9.5 | Die Änderungen sind klein. Die Hilfsfunktion trennt die Regel sauber, und die Kommentare nennen die Befunde. |
| Dokumentation | 10 % | 9.5 | Die Doc-Kommentare zu `timed_retry_in` und zur Ablehnung sind treffend. Eine Doku-Änderung ist nicht nötig. |

**Rechnung:** 0.35·9.5 + 0.20·9.5 + 0.15·8.5 + 0.10·9.5 + 0.10·9.5 + 0.10·9.5
= 3.325 + 1.9 + 1.275 + 0.95 + 0.95 + 0.95 = **9.35**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P15v4-M1 (Mittel) Dauer-Neuzeichnen nach dem Aufgeben | **behoben** | `app_icons.rs:136` merkt nur noch über `timed_retry_in` (`:190`) vor. Ab `failed >= TIMED_ATTEMPTS` ist das `None`, und `:145` wird nicht erreicht. Den Unit-Test liefert `a_started_app_or_a_new_path_is_retried_at_once` (`:361-362`). Ein Start des Apps oder ein neuer Pfad greift weiter über `retry_due` (`:197`). |
| P15v4-N1 (Niedrig) Ablehnung auch ohne weitere Alternative | **behoben** | `app_rules.rs:582-586` verlangt zusätzlich `class` oder `title`; dazu der Unit-Test bei `:953`. `p15v5_ok_path_as_only_alternative_is_combined` vergleicht auf einem Fenster-Raster ohne Unterschied, und `p15v5_ok_refusal_stays_with_class_or_title` ist grün. |
| P15-N3 (teilweise), Inline-Liste statt `[[rules.windows]]` | **unverändert offen** (Niedrig) | Nicht Gegenstand dieses Commits. |

## Geprüft
- `git show 4b770ff` (Teile in `app_icons.rs` und `app_rules.rs`).
- `cargo +1.97.0 clippy -p tessera-settings --all-targets -- -D warnings`: sauber.
- `cargo +1.97.0 test -p tessera-settings`: grün (353 Unit-Tests und alle Integrationstests).
- Beide Läufe kompilierten gegen den Arbeitsbaum. In `crates/settings` weicht nur die fremde, nicht
  committete Datei `ui/widget_editor.rs` ab; einen Fehler gab es nicht.
- `review-tests/phase-15-attempt-4.rs` lief erneut wie im Kopf beschrieben:
  - `p15v4_ok_combine_keeps_the_outcome` ist grün: 886 zusammengefasst, 510 abgelehnt,
    7 088 Fenster verglichen.
  - `p15v4_ok_refusal_also_without_other_alternatives` schlägt jetzt **erwartungsgemäß** fehl. Der
    Test belegte das alte Verhalten (P15v4-N1), und Combine fasst diesen Fall jetzt zusammen. Wer ihn
    übernimmt, dreht die Erwartung um.
  - `review-tests/phase-15-attempt-3.rs` ist 5/5 grün.
- **Eigene Tests:** `review-tests/phase-15-attempt-5.rs` in derselben Hilfs-Crate, beide Tests grün.
  `AppIcons::update_at` ist crate-intern und lässt sich von dort nicht aufrufen. P15v4-M1 wurde
  deshalb am Code und am Unit-Test geprüft. Produktcode wurde nicht berührt.

## Neue Befunde

### P15v5-N1 (Niedrig) – Die Frame-Planung von `update_at` ist nicht direkt getestet
`crates/settings/src/ui/app_icons.rs:136-146`: Der neue Test prüft nur die Hilfsfunktion
`timed_retry_in`. Ob `update_at` nach dem Aufgeben wirklich keinen Frame anfordert, prüft er nicht.
Ein späterer Umbau des `else`-Zweigs könnte P15v4-M1 unbemerkt zurückbringen. Abhilfe: Im
Testmodul ein `Slot::Missing` mit `failed = TIMED_ATTEMPTS` und langer Wartezeit anlegen, `update_at`
aufrufen und danach am `egui::Context` prüfen, dass kein Neuzeichnen angefordert ist (zum Beispiel
mit `ctx.has_requested_repaint()`). Als Gegenprobe dient `failed < TIMED_ATTEMPTS`.

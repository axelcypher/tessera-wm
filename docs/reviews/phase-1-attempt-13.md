# Review Phase 1 – tessera-core (Versuch 13, Nachtrag: Regel `scratchpad = true`)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

Kurzes Review von `2f7bee9` auf `dev`: Regelschlüssel `scratchpad` (`rules.rs`), Platzierung in
`place_new` (`wm/mod.rs`), Geometrie in `cmd_toggle_scratchpad` (`wm/commands.rs`), Warnungen in
`validate.rs`, Einstellungs-Oberfläche, Doku, Schema und CHANGELOG. Kriterien und Gewichte wie in
Versuch 12. Am Produktcode habe ich nichts geändert; meine Tests liegen in
`review-tests/phase-1-attempt-13.rs` (zum Ausführen temporär an `wm/tests.rs` angehängt).

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.0 | Platzierung, Verstecken und Fokus stimmen auch mit verzögerten Echos und in beiden Versteck-Modi. Minimieren/Wiederherstellen, virtueller Desktop, Sitzung und Neuladen sind unauffällig. Abzug für N1 und N2. |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.9 | Geht über komorebi hinaus (dort kein Scratchpad per Regel). Abzug: Ein erst später passender Titel wirkt nicht (N3). |
| Testqualität & Abdeckung | 15 % | 8.6 | Vier WM-Tests und ein Validierungstest decken die Kernfälle ab. Es fehlen verzögerte Echos, der Modus `minimize`, Sitzung, `focus-app` und ein Property-Test mit der Regel; meine Nachträge dazu sind grün. |
| Performance / geringe Last | 10 % | 9.0 | Ein früher Zweig in `place_new`, ein `get` beim Einblenden; vernachlässigbar. |
| Codequalität | 10 % | 9.0 | Klein, klar kommentiert, folgt dem Muster von `sticky`. |
| Dokumentation | 10 % | 8.7 | `configuration.md`, Schema, CHANGELOG und Hilfetext stimmen für Regel-Fenster. Abzug: N1 ist nicht dokumentiert, das Beispiel mit `title` hat die Grenze aus N3. |

Rechnung: 0.35·9.0 + 0.20·8.9 + 0.15·8.6 + 0.10·9.0 + 0.10·9.0 + 0.10·8.7
= 3.150 + 1.780 + 1.290 + 0.900 + 0.900 + 0.870 = **8.89 ≈ 8.9**

## Status früherer Befunde
P1v12-N1 bis N3 wurden in `654cf81` behoben; sie sind nicht Gegenstand dieses Reviews und vom
Commit nicht berührt.

## Geprüft
1. **Platzierung und Verstecken:** Mit verzögerten Echos (Anzeigen und Aktivieren vor dem
   Abgleich) bleibt das Fenster in den Modi `hide` und `minimize` versteckt, der Fokus kehrt zum
   Editor zurück (`placed_hidden` fängt die veraltete Aktivierung ab). Zeigt die Anwendung das
   Fenster nach dem Verstecken erneut, wird es wieder versteckt, ohne den Fokus zu nehmen.
2. **`enforce = "always"`:** `enforce_rules` bricht ohne Workspace ab (`events.rs:787-789`); das
   Fenster bleibt im Scratchpad. `toggle-float` ist für Scratchpad-Fenster ohne Wirkung wie zuvor.
3. **Minimieren, virtueller Desktop, Sitzung:** Nach Minimieren und Wiederherstellen ist das
   Fenster wieder das sichtbare Scratchpad-Fenster; ebenso nach dem Weg über einen anderen Desktop.
   Eine Sitzung mit einem nie gezeigten Regel-Fenster wird verlustfrei wiederhergestellt.
4. **Neuladen:** `update_settings` wertet nur `m.rule` neu aus und verschiebt nichts; eine neue
   Scratchpad-Regel lässt bereits verwaltete Fenster, wo sie sind (wie `workspace`-Regeln).
5. **Property-Test:** `property_settings` plus Scratchpad-Regeln für `app3.exe` (Ziel von
   `focus-app`) und `app5.exe` (mit Geometrie), je 10 000 Fälle in `hide` und `minimize`: keine
   Invariantenverletzung, kein verlorenes Fenster, jedes neue Regel-Fenster landet versteckt im
   Scratchpad.
6. **Validierung:** Die Meldungen sind treffend; `stack` wird über `stack_group` gemeldet, nicht
   doppelt. `cargo fmt --check` und die Tests des Commits sind grün.

## Befunde
### Kritisch / Hoch / Mittel
Keine.

### Niedrig
- **P1v13-N1 – Die Regel-Geometrie gilt auch für Fenster, die `send-to-scratchpad` dorthin
  gebracht hat** (`crates/core/src/wm/commands.rs:1396-1397`). Es wird `m.rule.geometry` jeder
  passenden Regel genommen, nicht nur bei `scratchpad = true`. Ein per Befehl geparktes Fenster
  mit einer reinen `float`-Geometrie-Regel erscheint nun in deren Größe statt in der von
  `[scratchpad]`. Diese Verhaltensänderung nennen weder CHANGELOG noch `configuration.md:550-552`
  (Test `p1v13_finding_geometry_of_float_rule_used_for_send_to_scratchpad`). Entweder auf
  `m.rule.scratchpad` beschränken oder dokumentieren.
- **P1v13-N2 – Ein nie gezeigtes Regel-Fenster erscheint über `focus-app` (und im Modus
  `minimize` über die Taskleiste) dort, wo die Anwendung es geöffnet hat**
  (`crates/core/src/wm/commands.rs:1428-1430`, `crates/core/src/wm/events.rs:526-527`). Da
  `place_new` (`mod.rs:1429-1437`) keine Position vormerkt, erscheint das Fenster weder mit
  der Regel-Geometrie noch auf dem fokussierten Monitor, im Test auf dem anderen Monitor
  (`p1v13_finding_focus_app_shows_never_positioned_window_at_its_own_rect`). Vorschlag: beim
  ersten Einblenden auf demselben Weg positionieren wie `toggle-scratchpad`.
- **P1v13-N3 – Ein Titel, der erst nach dem Verwalten passt, schickt das Fenster nicht ins
  Scratchpad, auch nicht mit `enforce = "always"`** (`crates/core/src/wm/events.rs:770-777`,
  `:784`; Doku `docs/configuration.md:555-560`). Das Doku-Beispiel nutzt `title = "Dropdown"`.
  Setzt die Anwendung ihren Titel erst nach dem ersten Anzeigen, bleibt das Fenster gekachelt
  (`p1v13_finding_late_title_match_does_not_send_to_scratchpad`). Ob Windows Terminal davon
  betroffen ist, habe ich nicht am echten Programm geprüft. Mindestens in der Doku erwähnen;
  `tesserac check` könnte zudem `enforce` bei `scratchpad = true` als wirkungslos melden.

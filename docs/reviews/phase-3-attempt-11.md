# Review Phase 3 – Windows-Daemon (Versuch 11, Nachtrag: geänderte Regeln gelten für offene Fenster)
**Note: 8.6 / 10** — BESTANDEN (Schwelle 8.5)

Kurzes Review der uncommitteten Änderung auf `dev` (Stand `b90fe96` plus Arbeitskopie):
`Manager::apply_config` setzt `rescan = rules_changed` (beim Abschalten der Community-Regeln
`|=`), sodass `manage_unmanaged_windows` nach geänderten `[[rules]]` die sichtbaren, nicht
verwalteten Fenster erneut anbietet (`crates/daemon/src/manager.rs:1498-1515`, Doku-Kommentar
`:1612-1614`). Dazu ein Test (`manager/tests.rs:1479-1503`) und ein CHANGELOG-Eintrag
(`CHANGELOG.md:435-438`). Kriterien und Gewichte wie in Versuch 10. Am Produktcode habe ich nichts
geändert; meine Tests liegen in `review-tests/phase-3-attempt-11.rs` (zum Ausführen temporär per
`include!` an `manager/tests.rs` angehängt, danach zurückgesetzt).

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.2 | Der Kern der Änderung stimmt: Das offene Fenster wird sofort verwaltet, vom Nutzer herausgenommene Fenster bleiben auf allen Wegen draußen, minimierte, gecloakte, versteckte und Tesseras eigene Fenster werden nicht angefasst, es gibt keine Fokusanforderung. Abzug: Der Fokus im Baum wandert auf das neu verwaltete Fenster, der nächste `close` trifft es statt des Fensters, in dem der Nutzer arbeitet (N1, Mittel). |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.9 | Geht über komorebi hinaus (dort wirkt eine neue Regel erst beim nächsten Ereignis des Fensters). Abzug: Laufzeitregeln verhalten sich anders als dieselbe Regel in der Datei (N2). |
| Testqualität & Abdeckung | 15 % | 8.4 | Der Test deckt den gemeldeten Fall und `unmanage` ab. Es fehlen Fokus, minimierte/gecloakte Fenster, Workspace-Regel und „kein Scan ohne geänderte Regeln“; meine Nachträge dazu sind grün bis auf den Fokus-Test (N1). |
| Performance / geringe Last | 10 % | 9.0 | Ein `EnumWindows` plus `window_info` je Fenster nur bei geänderten Regeln, wie beim Start. Mit aktiven Community-Regeln folgt ggf. ein zweiter Scan nach dem Neukompilieren; bereits verwaltete Fenster kosten dabei nur einen Map-Zugriff. |
| Codequalität | 10 % | 9.0 | Drei Zeilen, klar kommentiert, nutzt den vorhandenen Weg. |
| Dokumentation | 10 % | 8.6 | CHANGELOG korrekt und verständlich. Abzug: `configuration.md` (Abschnitt `[[rules]]`) sagt nicht, dass geänderte Regeln beim Neuladen für offene Fenster gelten (N3). |

Rechnung: 0.35·8.2 + 0.20·8.9 + 0.15·8.4 + 0.10·9.0 + 0.10·9.0 + 0.10·8.6
= 2.870 + 1.780 + 1.260 + 0.900 + 0.900 + 0.860 = **8.57 ≈ 8.6**

## Status früherer Befunde
P3v10-N1 bis N3 sind laut `docs/reviews/README.md` in `d60de64` behoben; die Änderung berührt sie
nicht. R3-4 und R3-7 unverändert offen.

## Geprüft
1. **Vom Nutzer herausgenommene Fenster:** `unmanage` trägt das Fenster in `unmanaged` ein
   (`core/src/wm/commands.rs:274-281`). `try_manage` lehnt es ohne `forced` ab
   (`core/src/wm/mod.rs:1307`). Alle automatischen Wege laufen über `try_manage(…, false)`:
   Zeigen, Wiederherstellen, Aktivieren, Titeländerung, `Recheck` (`events.rs:31`, `:238`, `:505`,
   `:724`, `:768`), dazu die Sitzung (`session.rs:302`, `:350`). Nur der Befehl `manage` hebt es
   auf. Beim Zerstören wird der Eintrag gelöscht (`events.rs:356`), ein wiederverwendetes Handle
   bleibt also nicht gesperrt. Auch mit `manage-rule` und anschließender Aktivierung bleibt das
   Fenster draußen (eigener Test).
2. **Nebenwirkungen:** Verwaltete Fenster (auch versteckte, geparkte, im Scratchpad) werden
   übersprungen. Minimierte und gecloakte Fenster bleiben bis zum Wiederherstellen bzw. zur Rückkehr
   unverwaltet und werden dann verwaltet (eigener Test). Unsichtbare Fenster, die Tessera
   losgelassen hat, sind entweder wieder gezeigt (`release_hidden`) oder minimiert
   (`released_minimized`) und fallen unter den Filter. Tesseras eigene Fenster liefern kein
   `window_info` (`win/info.rs:106`). Eine neue `ignore`-Regel verwaltet nichts; wird sie entfernt,
   wird das Fenster verwaltet (eigener Test). Eine neue Regel mit `workspace = "2"` legt das offene
   Fenster versteckt auf Workspace 2, Vordergrund und Sichtbarkeit des Editors bleiben (eigener
   Test). Doppeltes Verwalten ist durch `is_managed` und `try_manage:1304` ausgeschlossen.
3. **Fokus:** Kein `Effect::Focus`, das Vordergrundfenster bleibt. Aber `place_new` setzt den Fokus
   des Workspaces auf die neue Kachel (`mod.rs:1487-1490`), siehe N1.
4. **Kosten:** Nur bei `loaded.config.rules != self.config.rules`. Ein Reload mit anderen
   Änderungen scannt nicht (eigener Test). `flush` je Fenster ist ohne Änderung billig.
5. **Laufzeitregeln:** `cmd_add_rule` und `set_runtime_rules` bewerten nur verwaltete Fenster neu
   (`commands.rs:621-627`, `:649-654`); der Daemon scannt danach nicht (`manager.rs:1413-1423`),
   siehe N2.
6. **Prüfungen:** `cargo +1.97.0 fmt --all -- --check` sauber;
   `cargo +1.97.0 clippy -p tessera-daemon --all-targets -- -D warnings` sauber;
   `cargo +1.97.0 test -p tessera-daemon --lib`: 266 bestanden, 2 ignoriert (ohne meine Tests).
   `x86_64-pc-windows-gnu` ist nicht installiert, nicht geprüft.
7. **Eigene Tests** (`review-tests/phase-3-attempt-11.rs`):
   - grün: `p3v11_ok_minimized_and_cloaked_windows_wait_until_they_come_back`,
     `p3v11_ok_rule_with_a_workspace_moves_the_open_window_without_the_focus`,
     `p3v11_ok_rescan_only_after_changed_rules`,
     `p3v11_finding_runtime_rule_does_not_manage_the_open_window` (hält das heutige Verhalten zu N2
     fest);
   - rot: `p3v11_bug_reload_moves_the_focus_of_commands_to_the_new_window` (N1).

## Befunde
### Kritisch / Hoch
Keine.

### Mittel
- **P3v11-N1 – Nach dem Neuladen gilt das neu verwaltete Fenster als fokussiert, Fensterbefehle
  treffen es** (`crates/core/src/wm/mod.rs:1487-1490`, `:497-508`;
  `crates/daemon/src/manager.rs:1615-1630`). `manage_unmanaged_windows` meldet das Fenster als
  gezeigt, ohne dass Windows es aktiviert. `place_new` setzt dennoch den Fokus des Workspaces auf
  die neue Kachel. Damit liefert `focused_window` das neue Fenster, während der Nutzer im Editor
  arbeitet. Im Test schließt `close` direkt nach dem Speichern der Regel Claude Desktop statt des
  Editors; Fokuswechsel und Verschieben gehen ebenso vom falschen Fenster aus, bis sich der
  Vordergrund ändert. Der Fehler steckt im gemeinsamen Weg und bestand schon nach neuen
  Community-Regeln. Durch die Änderung tritt er jetzt bei jedem Bearbeiten der Regeln auf, und zwar
  genau dann, wenn der Nutzer im Editor oder in den Einstellungen sitzt. Vorschlag: Nach dem Scan
  das Vordergrundfenster erneut als fokussiert melden (`Event::WindowFocused` mit
  `platform.foreground_window()`), oder in `place_new` den Workspace-Fokus nur setzen, wenn das
  Fenster das Vordergrundfenster ist oder der Workspace nicht der fokussierte ist.

### Niedrig
- **P3v11-N2 – Laufzeitregeln wirken nicht auf offene, unverwaltete Fenster**
  (`crates/core/src/wm/commands.rs:621-627`, `:649-654`; `crates/daemon/src/manager.rs:1413-1423`).
  `identify-layered-application exe app.exe` oder `manage-rule` lassen das offene Fenster
  unverwaltet, bis es aktiviert wird oder seinen Titel ändert; dieselbe Regel in der Datei verwaltet
  es sofort. Gleiches gilt für `clear-*-rules`, die eine `ignore`-Regel entfernen. Startskripte
  fügen Hunderte Regeln einzeln hinzu (`commands.rs:615-616`); ein Scan pro Befehl wäre teuer.
  Vorschlag: nach `AddRule`/`Clear*Rules` einen Scan über einen kurzen Timer bündeln, oder das
  abweichende Verhalten dokumentieren.
- **P3v11-N3 – `configuration.md` nennt die neue Wirkung nicht** (`docs/configuration.md:634-644`).
  Der Abschnitt `[[rules]]` sagt nicht, dass ein Neuladen mit geänderten Regeln sichtbare,
  unverwaltete Fenster verwaltet (minimierte und gecloakte erst bei ihrer Rückkehr, mit
  `unmanage` herausgenommene nie). Für Community-Regeln steht das bei `:978-981`. Ein Satz im
  Abschnitt `[[rules]]` genügt.

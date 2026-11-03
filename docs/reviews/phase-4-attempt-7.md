# Review Phase 4 – Statusleiste tessera-bar (Versuch 7, Nachtrag: Widget `taskbar`)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Kurzes Nachtrags-Review der drei Commits `3c4600d..4c048a3` auf `dev` (Vergleich mit `81d1c36`):
die gemeinsame Icon-Umwandlung in `tessera-common`, der Befehl `focus-window <handle>` und das
neue Bar-Widget `taskbar`. Kriterien und Gewichte wie in Versuch 6, gemessen am Wunsch des
Auftraggebers („Anzeige der vorhandenen Fenster wie die Taskleiste, als Widget, nach exe
gruppiert und gestackt, nur Icons“). Am Produktcode habe ich nichts geändert; meine Tests liegen
in `review-tests/phase-4-attempt-7.rs` (zum Ausführen temporär per `include!` an
`crates/bar/src/taskbar.rs` angehängt, danach zurückgesetzt).

Der Wunsch ist erfüllt: ein Widget, ein Knopf je Programm (Pfad der exe, ohne Groß-/Kleinschreibung),
gestapelte Icons ab zwei Fenstern, keine Texte, Titel nur im Tooltip und im Menü. Die reine Logik
(Reihenfolge, Gruppen, Scopes, Klicks) ist sauber getrennt und gut getestet. Abzug vor allem für
synchrones `ShowWindow` auf fremde Fenster beim Klick (N1, Mittel).

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.6 | Fensterauswahl wie bei Windows plus alle verwalteten (auch versteckte, gestapelte, Scratchpad), eigene Prozessfenster und Shell-Fenster ausgeschlossen. Reihenfolge stabil, Klicks finden ihr Programm auch nach geänderter Liste. Abzug: Klick auf ein hängendes Programm kann die Leiste blockieren (N1); minimierte Store-Apps verlieren ihr Programm (N2); verschobene unverwaltete Fenster wechseln die Leiste erst beim nächsten Ereignis (N3). |
| Feature-Vollständigkeit (Wunsch) | 20 % | 9.0 | Alle Punkte des Wunsches umgesetzt; dazu Scopes, Minimieren/Zyklus wie die Windows-Taskleiste und ein Fenstermenü. Keine Vorschaubilder (nicht verlangt). |
| Testqualität & Abdeckung | 15 % | 8.8 | Gute Tests für `merge`, Gruppen, Scopes, Zellen, Tooltips, Klicks, Szene (Stapel, Dimmen, Hervorhebung), Konfiguration und `focus-window` im Harness. Die Plattformschicht (`tasks.rs`) ist naturgemäß ungetestet. Meine Eigenschaftstests (~12 000 Fälle) sind grün. |
| Performance / geringe Last | 10 % | 8.9 | Hooks, Icon-Thread und Aufzählung nur mit platziertem Widget; Neuaufzählung gebündelt (höchstens alle 60 ms), Prozessdaten 5 s gecacht, Icons einmal je Programm und Größe, Neuzeichnen nur bei geänderter Liste. Ein Fenster mit ständig wechselndem Titel löst bis zu ~16 Aufzählungen und Neuzeichnungen je Sekunde aus (wie bei der Windows-Taskleiste; kein Befund). |
| Codequalität | 10 % | 9.0 | Klare Trennung Logik/Plattform, jeder `unsafe`-Block mit `// SAFETY:`, kein `unwrap`/`expect` im Produktcode, Icon-Code ohne Duplikat zwischen Daemon und Leiste. |
| Dokumentation | 10 % | 8.8 | `bar.md` (`### taskbar`), `configuration.md`, Schema, `commands.md`, CHANGELOG und README vollständig und zutreffend. Abzug: „a hung program cannot block the bar“ gilt nur für das Lesen, nicht für Klicks (N1). |

Rechnung: 0.35·8.6 + 0.20·9.0 + 0.15·8.8 + 0.10·8.9 + 0.10·9.0 + 0.10·8.8
= 3.010 + 1.800 + 1.320 + 0.890 + 0.900 + 0.880 = **8.80 ≈ 8.8**

## Status früherer Befunde
Die Änderung berührt keine offenen Phase-4-Befunde. V3-N6 (Migration) und `--stats` unter Windows
unverändert offen.

## Geprüft
1. **Fensterauswahl** (`platform/tasks.rs:159-201`, `:274-289`): sichtbar, nicht gecloakt, ohne
   Besitzer, kein Tool-/No-Activate-Fenster oder `WS_EX_APPWINDOW`; verwaltete Fenster
   unabhängig davon (also auch auf inaktiven Workspaces, in Stacks, im Scratchpad). Eigener
   Prozess und `Progman`/`WorkerW`/`Shell_*TrayWnd` ausgeschlossen. Nur Abfragen ohne Nachricht
   (`InternalGetWindowText`, Klassen-, Prozessabfragen). `ApplicationFrameHost`-Fenster werden
   über das `CoreWindow` dem Programm zugeordnet, sonst nicht gruppiert (siehe N2).
2. **Klicks** (`taskbar.rs:258-309`, `widget.rs` `taskbar_click`): Hintergrund → zuletzt
   benutztes Fenster (kleinstes `z`); vorn mit einem Fenster → Minimieren; vorn mit mehreren →
   nächstes Fenster im Kreis (Eigenschaftstest: jeder Zyklus besucht alle Fenster genau einmal).
   Verwaltete Fenster über `focus-window` (Workspace-Wechsel, Scratchpad, Wiederherstellen,
   `core/src/wm/commands.rs:1448-1458`), andere direkt. Minimierte verwaltete Fenster stehen nicht
   im Snapshot und werden von der Leiste wiederhergestellt; der Daemon sieht das Ereignis (eigener
   Test). Rechtsklick: Menü über `Deferred::WindowMenu`, Aktion nach dem Schließen des Menüs.
3. **Reihenfolge** (`taskbar.rs:94-107`): Eigenschaftstest über 3 000 Folgen von je sechs
   Aufzählungen: Ergebnis ist genau die neue Fenstermenge, überlebende Fenster behalten ihre
   Reihenfolge, Fenster eines Programms bleiben zusammen, der neue Zustand wird übernommen.
4. **Scopes** (`taskbar.rs:173-201`): Eigenschaftstest (2 000 Fälle, zwei Monitore, Stacks,
   Floating, Sticky, Scratchpad, Fenster außerhalb aller Monitore): mit `monitor` steht jedes
   Fenster auf genau einer Leiste, `workspace` ist Teilmenge davon und zeigt keine versteckten
   Workspaces, `all` zeigt alles.
5. **Lebenszyklus**: `Tasks` nur bei `plan.taskbar` (`app.rs:811-819`), `Drop` entfernt die Hooks
   und beendet den Icon-Thread; Cache und Anfragen werden geleert. Bitmaps gehören zur
   Oberfläche und werden bei Geräteverlust und neuer Oberfläche verworfen (`bar.rs:336`, `:550`).
   Timer einmalig (`KillTimer` in `on_timer`). Icon-Cache begrenzt (1 024).
6. **`focus-window`**: Parser (Hex/Dezimal, 0 abgelehnt), Rundreise über `Display` (5 000 Fälle,
   eigener Test), Policy `NONE`, Test im Harness. Ein führendes `+` wird wie bei `u64` akzeptiert
   (harmlos).
7. **Prüfungen**: `cargo +1.97.0 fmt --all -- --check` sauber;
   `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings` sauber (auch mit meinen Tests);
   Tests von `tessera-bar`, `-core`, `-config`, `-common`, `-daemon`: 1 333 bestanden,
   7 ignoriert, 0 fehlgeschlagen. `x86_64-pc-windows-gnu` ist nicht installiert, nicht geprüft.
8. **Eigene Tests** (`review-tests/phase-4-attempt-7.rs`, alle grün):
   `p4v7_ok_merge_is_a_stable_permutation_that_keeps_programs_together`,
   `p4v7_ok_monitor_scopes_partition_the_windows`,
   `p4v7_ok_left_clicks_cycle_through_every_window_of_the_program`,
   `p4v7_ok_minimized_managed_windows_are_restored_by_the_bar`,
   `p4v7_ok_window_handles_parse_and_round_trip`, `p4v7_ok_icon_pixels_are_bounded`,
   `p4v7_finding_a_window_without_program_gets_a_button_of_its_own` (hält N2 fest).

## Befunde
### Kritisch / Hoch
Keine.

### Mittel
- **P4v7-N1 – Klicks rufen synchron `ShowWindow` auf fremden Fenstern auf**
  (`crates/bar/src/platform/tasks.rs:402`, `:416`; Doku `docs/bar.md:506-509`). `activate`
  (`SW_RESTORE`) und `minimize` (`SW_MINIMIZE`) laufen auf dem UI-Thread der Leiste. Für ein
  Fenster eines anderen Threads wartet `ShowWindow`, bis dessen Thread die Anforderung
  verarbeitet; hängt das Programm, friert die ganze Leiste ein. Gerade ein hängendes Programm
  im Vordergrund per Klick zu minimieren ist ein naheliegender Fall. Der Daemon nutzt für fremde
  Fenster deshalb `ShowWindowAsync` (z. B. `crates/daemon/src/win/icons.rs:333`), und die Doku
  verspricht, dass ein hängendes Programm die Leiste nicht blockieren kann. Vorschlag:
  `ShowWindowAsync` verwenden (beim Wiederherstellen danach `SetForegroundWindow`, das nicht
  wartet).

### Niedrig
- **P4v7-N2 – Minimierte Store-Apps verlieren ihr Programm** (`crates/bar/src/platform/tasks.rs:177-187`,
  `:335-342`). Ist eine App in `ApplicationFrameHost` minimiert oder angehalten, liegt ihr
  `Windows.UI.Core.CoreWindow` nicht mehr im Rahmen; `core_window_pid` findet nichts, die exe
  bleibt leer. Das Fenster bekommt dann einen eigenen Knopf `window:0x…` mit dem Ersatz-Glyph
  statt des Icons und wird nicht mit weiteren Fenstern der App gruppiert (gilt auch beim Start
  der Leiste mit bereits minimierter App). Vorschlag: die zuletzt bekannte exe je Fenster aus der
  vorigen Liste übernehmen, wenn der Rahmen kein `CoreWindow` mehr enthält.
- **P4v7-N3 – Verschobene unverwaltete Fenster wechseln die Leiste verspätet**
  (`crates/bar/src/platform/tasks.rs:106-112`). Mit `scope = "monitor"`/`"workspace"` werden
  unverwaltete Fenster nach ihrem Rechteck zugeordnet, es gibt aber keinen Hook für das Ende
  einer Verschiebung. Zieht der Nutzer ein solches Fenster auf den anderen Monitor, bleibt sein
  Knopf bis zum nächsten Ereignis (Fokuswechsel, Titel, Snapshot) auf der alten Leiste.
  Vorschlag: `EVENT_SYSTEM_MOVESIZEEND` mit beobachten (selten, keine Last).

## Begründung der Note
Die Umsetzung erfüllt den Wunsch vollständig, die Logik ist klar, stabil und gut getestet, die
Last bleibt gering und an das Widget gebunden. Der eine mittlere Befund betrifft nur Klicks auf
hängende Programme, widerspricht aber dem eigenen Anspruch der Leiste und ist mit
`ShowWindowAsync` leicht zu beheben.

Rechnerisch **8.80 ≈ 8.8**. **BESTANDEN.**

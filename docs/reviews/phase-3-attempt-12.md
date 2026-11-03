# Review Phase 3 – Windows-Daemon (Versuch 12, Nachprüfung: P3v11-N1 bis N3)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

Sehr kurze Nachprüfung der uncommitteten Behebung auf `dev` (Stand `b90fe96` plus Arbeitskopie):
`Manager::manage_unmanaged_windows` meldet nach dem erneuten Anbieten, wenn mindestens ein Fenster
angeboten wurde, das Vordergrundfenster per `Event::WindowFocused` an den Kern
(`crates/daemon/src/manager.rs:1615-1640`). Dazu ein Absatz in `docs/configuration.md:646-651` und
die übernommenen Reviewer-Tests in `crates/daemon/src/manager/tests_p3v11.rs`. Kriterien und
Gewichte wie in Versuch 11. Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-3-attempt-12.rs`; zum Ausführen hatte ich sie temporär per `include!` an
`manager/tests.rs` angehängt und das danach zurückgenommen.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.8 | N1 ist für den gemeldeten Fall behoben: Ein verwaltetes Vordergrundfenster bekommt den Fokus im Baum zurück, auch auf einem anderen Monitor. Es entsteht kein `Effect::Focus` und keine Aktivierung. Abzug: Ist das Vordergrundfenster unverwaltet oder gibt es keines, bleibt der Fokus im Baum auf dem neuen Fenster (N1 unten, Niedrig). |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.9 | Wie in Versuch 11. N2 ist dokumentiert. |
| Testqualität & Abdeckung | 15 % | 8.8 | Der Fokus-Test ist übernommen und grün (`close` trifft den Editor). Er deckt nur ein verwaltetes Vordergrundfenster auf einem Monitor ab. |
| Performance / geringe Last | 10 % | 9.0 | Nur ein `foreground_window` plus `window_info`, und nur wenn ein Fenster angeboten wurde. |
| Codequalität | 10 % | 9.0 | Klein, kommentiert, nutzt denselben Weg wie der Start (`manager.rs:564-569`). |
| Dokumentation | 10 % | 9.0 | Der Absatz stimmt: Er nennt sichtbare Fenster, `unmanage` und Laufzeitregeln (Aktivierung oder Zeigen). Dass minimierte oder gecloakte Fenster erst bei ihrer Rückkehr verwaltet werden, steckt nur indirekt in „visible“. Das reicht. |

Rechnung: 0.35·8.8 + 0.20·8.9 + 0.15·8.8 + 0.10·9.0 + 0.10·9.0 + 0.10·9.0
= 3.080 + 1.780 + 1.320 + 0.900 + 0.900 + 0.900 = **8.88 ≈ 8.9**

## Status früherer Befunde
- **P3v11-N1 (Mittel): behoben** für ein verwaltetes Vordergrundfenster. `on_focused`
  (`core/src/wm/events.rs:704-753`) setzt über `focus_location_of` Monitor, Workspace und Container
  auf das Vordergrundfenster zurück und fordert keinen Fokus an. Ein Rest bleibt, siehe P3v12-N1.
- **P3v11-N2 (Niedrig): dokumentiert** (`docs/configuration.md:649-651`). Das passt zum Verhalten:
  Laufzeitregeln greifen beim Aktivieren, Zeigen oder bei einer Titeländerung (`events.rs:765-770`).
- **P3v11-N3 (Niedrig): behoben** (`docs/configuration.md:646-651`).
- R3-4 und R3-7 sind unverändert offen.

## Geprüft
1. **Verwaltetes Vordergrundfenster auf einem anderen Monitor:** Der fokussierte Monitor bleibt der
   des Vordergrundfensters. Es gibt kein `Effect::Focus`, und `close` trifft den Editor (eigener
   Test). Auf dem anderen Monitor hat das neue Fenster danach den Workspace-Fokus, wie bei jedem
   neuen Fenster. Das ist unkritisch.
2. **Vordergrundfenster wird selbst verwaltet und von der neuen Regel auf Workspace 2 gelegt:**
   Es wird versteckt, der Workspace wechselt nicht, und es gibt keine Fokusanforderung
   (eigener Test). Das Verhalten ist wie vor der Änderung.
3. **Vom Nutzer herausgenommenes oder unverwaltetes Vordergrundfenster (auch Desktop und
   Taskleiste, die ein `window_info` liefern):** `try_manage(…, false)` lehnt ab, das Fenster
   bleibt draußen, und es gibt keinen Fokus-Effekt. Der Fokus im Baum bleibt dabei aber auf dem
   neuen Fenster. Mit der Vorgabe `unmanaged_window_operation = "no-op"` lehnt
   `check_operation_target` Fensterbefehle ohnehin ab (`core/src/wm/commands.rs:683-692`). Mit
   `"op"` trifft der Befehl dann das neue Fenster statt des zuletzt benutzten (eigener Test rot,
   P3v12-N1).
4. **Kein Vordergrundfenster** (`GetForegroundWindow` liefert NULL, oder ein eigenes Fenster des
   Daemons ist im Vordergrund, dann ist `window_info` gleich `None`): `on_focused(None)` leert nur
   `foreground`. Befehle treffen dann den Baumfokus, also das neue Fenster (P3v12-N1).
5. **Nebenwirkungen:** Das Ereignis entspricht dem Weg beim Start und bei `RawKind::Foreground`.
   Ein unverwaltetes, geeignetes Vordergrundfenster wäre schon in der Schleife angeboten worden. Es
   gibt nur ein zusätzliches `changed("focus")` für Leiste und Abonnenten.
6. **Prüfungen:** `cargo +1.97.0 fmt --all -- --check` ist sauber.
   `cargo +1.97.0 clippy -p tessera-daemon --all-targets -- -D warnings` ist sauber.
   `cargo +1.97.0 test -p tessera-daemon --lib` meldet ohne meine Tests 271 bestanden und
   2 ignoriert. `x86_64-pc-windows-gnu` habe ich nicht geprüft.
7. **Eigene Tests** (`review-tests/phase-3-attempt-12.rs`):
   - grün: `p3v12_ok_foreground_on_the_other_monitor` und
     `p3v12_ok_foreground_window_moved_away_by_the_new_rule`;
   - rot: `p3v12_unmanaged_foreground_keeps_the_last_managed_window` (P3v12-N1).

## Befunde
### Kritisch / Hoch / Mittel
Keine.

### Niedrig
- **P3v12-N1: Bei unverwaltetem oder fehlendem Vordergrundfenster bleibt der Baumfokus auf dem neu
  verwalteten Fenster** (`crates/daemon/src/manager.rs:1632-1638`;
  `crates/core/src/wm/events.rs:705-711`, `:723-727`). Die Meldung des Vordergrundfensters stellt
  den Baumfokus nur zurück, wenn dieses Fenster verwaltet ist. Ist ein mit `unmanage`
  herausgenommenes Fenster im Vordergrund, ein Dialog, der Desktop oder gar keines, gilt danach
  das neue Fenster als „zuletzt verwaltet fokussiert“. Mit `unmanaged_window_operation = "op"`
  oder ohne Vordergrundfenster schließt `close` dann das neue Fenster statt des zuletzt benutzten.
  Die Vorgabe `"no-op"` verhindert das in den meisten Fällen, deshalb ist der Befund niedrig.
  Vorschlag: Vor dem Scan `focused_window()` merken. Ist das Vordergrundfenster danach nicht
  verwaltet, stellt der Kern den gemerkten Fokus ohne Fokusanforderung wieder her (über
  `focus_location_of`).
  Alternativ übernimmt `place_new` den Workspace-Fokus nur für das Vordergrundfenster.

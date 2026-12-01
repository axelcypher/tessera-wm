# Review Phase 16 – Always on top in Fensterregeln (Versuch 2, Nachtrag: Scratchpad-Optionen und App-Gruppen)
**Note: 8.7 / 10** — BESTANDEN (Schwelle 8.5)

Reviewer: unabhängiger Review-Agent, Reasoning high.

## Zusammenfassung
Geprüft wird der Branch `claude/project-thread-3j2lgo` gegen die Basis `origin/dev` = `5bcf843`. Der
Diff umfasst 31 Dateien mit +2258/−62 Zeilen und besteht aus zwei Commits:

1. `34f914b` „feat(rules): always_on_top …“ bringt den nie gemergten PR #16 (Versuch 1, 8.9) auf
   den aktuellen dev-Stand. Darin stecken die Behebungen von P16-N1 bis P16-N4, die bisher nicht
   nachgeprüft waren.
2. `0340d49` „feat(scratchpad): …“ bringt drei neue Schlüssel in `[scratchpad]`: `monitor`,
   `always_on_top` und `hide_on_focus_loss`. Dazu kommen `always_on_top` für App-Gruppen (Tests,
   Einstellungsanwendung, Doku), der Aufruf von `apply_topmost` vor `windows_in_front`, eine Warnung
   von `tesserac check` und die Anbindung in der Einstellungsanwendung.

Wünsche des Auftraggebers:
- „scratchpad soll die option always on top bekommen“
- „Auf app rule/group rule basis auch eine always on top option einbauen“
- „scratchpad auch eine option, um den monitor zu pinnen“
- „und scratchpad eine option bei fokus verlust automatisch ausblenden, nicht in den hintergrund
  verschieben/always on top lassen“

Was gut ist:
- **Die Befunde aus Versuch 1 sind sauber behoben.**
  - P16-N1: Eine Schutzfrist von 0,4 s (`TOPMOST_GUARD_MS`, `wm/mod.rs:111`; `events.rs:100-107`)
    sorgt dafür, dass veraltete Berichte keine Korrekturen mehr verbrauchen. Beim Start nach einem
    Absturz bekommt der Kern den zurückgegebenen Zustand vorgegeben (`given_back`, `manager.rs:404-420`).
  - P16-N2: `false` gilt nicht für besitzte Fenster (`wm/mod.rs`, `apply_topmost`).
  - P16-N3: Die Zählung ist geändert (die erste Anfrage zählt nicht), und die Doku ist präzisiert.
  - P16-N4: Der Zufallstest ist als `tests_p16v1.rs` übernommen, dazu kommen ein Daemon-Test für
    den Start nach Absturz mit verzögerter Ausführung und Rendertests.
  - Jede Behebung hat einen eigenen Test, der das alte Fehlverhalten ausschließt.
- **`scratchpad.always_on_top` nutzt die vorhandene Topmost-Maschinerie.** Es gibt keinen zweiten
  Zustand. `in_scratchpad` (`wm/mod.rs:2011`) schließt minimierte und geparkte Scratchpad-Fenster
  ein. Die Regel des Fensters gewinnt, auch eine App-Gruppe. Die Rückgabe greift beim Verlassen des
  Scratchpads (`toggle-sticky`, `unmanage`), beim Ausschalten per Neuladen und beim Beenden. Die
  Recovery-Liste des Daemons bleibt automatisch konsistent, weil sie nur den Effektstrom sieht. Mein
  Zufallstest mit unabhängigem Orakel (20 000 Fälle) findet keine Abweichung: Topmost-Zustand ⇔
  „im Scratchpad und Einstellung an“, nach dem Stopp nichts mehr topmost.
- **`scratchpad.monitor` ist schlank.** Die Auflösung ist aus `rule_target` in `resolve_monitor`
  herausgezogen und gilt damit gleich für Regeln und Einstellung. Ein fehlender Monitor fällt auf
  den fokussierten zurück. Nach dem Wiederanschließen wird wieder der gepinnte genutzt (eigener
  Test). `tesserac check` warnt bei unbekanntem Namen, wortgleich mit der Warnung für Regeln.
- **`hide_on_focus_loss` ist klein und gut kommentiert.** Die Funktion sitzt in `on_focused`. Ein
  Fokusbericht, der vor dem Fokus des Scratchpad-Fensters eingereiht wurde, löst das Ausblenden
  nicht aus. Das Fenster behält seinen Platz. Minimieren in beiden Berichtsreihenfolgen,
  `focus-window`/`focus-app` und zwei Scratchpad-Fenster verhalten sich richtig (eigene Tests).
- **Das Zusammenspiel mit `windows_in_front` stimmt.** `apply_topmost` läuft jetzt zuerst in
  `apply_decorations` (`wm/mod.rs:1857`). Ein Scratchpad-Fenster, das im selben Durchlauf topmost
  wird, gilt sofort als „vorne“ (eigener Test). Damit ist der Hinweis zu PR #13 aus Versuch 1
  umgesetzt.
- **Einstellungsanwendung, Schema und Doku sind vollständig.** Die Unterseite Scratchpad zeigt die
  drei Schlüssel (Monitor mit Auswahl der bekannten Monitore über `Source::Monitors`). Die Kachel
  nennt, was gesetzt ist. App-Gruppen zeigen „Always on top“ unter „More options“ (Rendertests).
  `configuration.md` (Abschnitt Scratchpad und Always on top), `settings.md`, CHANGELOG mit
  Downgrade-Hinweis, README und HANDOFF-Checkliste sind ergänzt.
- **Alle Prüfungen sind grün:** fmt, clippy (Linux und Windows-Ziel), 1 807 Tests, die
  Property-Tests des Kerns mit 20 000 Fällen und die Daemon-Simulation mit 2 000 Fällen.

Was offen bleibt:
- **P16v2-M1 (Mittel):** `hide_on_focus_loss` vergleicht nur Prozess-ID und Startzeit. Programme,
  die alle Fenster in einem Prozess halten, schließen damit jedes Ausblenden aus, wenn eines ihrer
  anderen Fenster den Fokus bekommt. Betroffen sind Windows Terminal, Explorer (auch Desktop und
  Taskleiste gehören zu `explorer.exe`), Browser und Electron-Apps. In diesen Fällen stimmt die Doku
  („a click on another window, the desktop or the taskbar“) nicht.
- **P16v2-N1 (Niedrig):** Ein Fokusbericht ohne Fensterinformation löscht den gespeicherten
  Vordergrund. Das passiert etwa bei einem Fenster von Tessera selbst oder bei einem schon
  zerstörten Fenster. Der nächste echte Fokuswechsel blendet dann nicht mehr aus.
- **P16v2-N2 (Niedrig):** Zweimal `toggle-scratchpad` schnell hintereinander, während der
  Fokusbericht des ersten Drückens noch aussteht: Der veraltete Bericht blendet das gerade wieder
  gezeigte Fenster aus.
- **P16v2-N3 (Niedrig):** Kleinere Test- und Modelllücken. Das Harness und die Simulation wenden
  `SetTopmost` sofort an, und die Simulation kennt die Scratchpad-Optionen nicht. Hinzu kommen ein
  Rest von P16-N4 und eine Warnung im Log bei jedem Zeigen, solange der gepinnte Monitor fehlt.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.4 | Die Topmost-Zustandsführung samt Scratchpad-Erweiterung ist korrekt. Schutzfrist und Startpfad beheben P16-N1 nachweislich, und Kern und Recovery-Liste bleiben deckungsgleich, auch im Zufallstest (je 20 000 Fälle für `true`/`false` und Scratchpad-Sitzungen, 12 bestehende Kern-Property-Tests, 2 × 2 000 Simulationsfälle). Abzug vor allem für P16v2-M1: Die Prozessheuristik verfehlt den Wunsch bei verbreiteten Mehrfenster-Programmen. Dazu kommen die zwei Wettläufe P16v2-N1 und P16v2-N2. |
| Erfüllung des Auftrags | 20 % | 8.9 | Alle vier Wünsche sind umgesetzt: Scratchpad always on top, `always_on_top` in Regeln, Varianten und App-Gruppen, Monitor pinnen sowie Ausblenden bei Fokusverlust als Alternative zu „im Hintergrund lassen“ und „oben lassen“. Abzug, weil das Ausblenden bei Terminal, Explorer und Browser nicht in jedem Fall greift (M1). |
| Testqualität & Abdeckung | 15 % | 8.8 | Je Schlüssel gibt es eigene Kern-Tests (8 in `tests_scratchpad_options.rs`), 9 Tests plus Zufallstest aus Versuch 1, 3 Daemon-Tests (Absturz, verzögerte Ausführung, wiederverwendetes Handle), einen Validierungstest und 3 Rendertests. Lücken: keine Zufallstests für die Scratchpad-Optionen, keine Tests für Mehrfenster-Prozesse oder Berichte ohne Info, und das Harness wendet `SetTopmost` synchron an (N3). |
| Konfiguration & Doku | 10 % | 8.8 | Schema, Tabellen, Beispiele, Grenzen (Dialoge, Schutzfrist, Rückgabe, Fokus des gepinnten Monitors), CHANGELOG mit Downgrade-Hinweis, settings.md und HANDOFF-Checkliste sind vorhanden. Ungenau ist der Satz zu Desktop und Taskleiste beim Ausblenden (M1). |
| Einstellungsanwendung/Bedienung | 10 % | 9.0 | Die Scratchpad-Unterseite ist mit Monitor-Auswahl, Hilfetexten in gleicher Tonalität und Kachel-Zusammenfassung angebunden. „Always on top“ steht in App-Gruppen und in den Variantentiteln, und `more_options_set` zählt es. Die Bedienung in der echten Oberfläche ist ungeprüft (nur Rendertests). |
| Codequalität | 10 % | 9.0 | Der Code ist klein, gut kommentiert und folgt den Mustern des Projekts. `resolve_monitor` vermeidet doppelten Code, `STYLE_KEYS` bündelt die Schlüssel. Clippy ist sauber. Kleinigkeit aus Versuch 1 unverändert: `manager.rs:989` berechnet die Identität vorab, obwohl `set_topmost` eine Closure nimmt. |

Gewichtet: 0.35·8.4 + 0.20·8.9 + 0.15·8.8 + 0.10·8.8 + 0.10·9.0 + 0.10·9.0 = 2.940 + 1.780 + 1.320 + 0.880 + 0.900 + 0.900 = **8.72 ≈ 8.7**

## Abgleich mit den Wünschen
| Wunsch | Ergebnis | Beleg |
|---|---|---|
| „scratchpad soll die option always on top bekommen“ | **erfüllt**: Scratchpad-Fenster bleiben topmost, solange sie im Scratchpad sind (auch versteckt, minimiert oder geparkt). Rückgabe beim Verlassen, beim Ausschalten und beim Beenden; die Regel des Fensters gewinnt. | `wm/mod.rs:1957-2015`; `scratchpad_options_always_on_top_*`, eigene `p16v2_always_on_top_minimize_and_leaving`, `p16v2_always_on_top_turned_on_by_reload`, Zufallstest `p16v2_random_scratchpad_sessions` |
| „Auf app rule/group rule basis auch eine always on top option“ | **erfüllt**: `always_on_top` in `[[rules]]`, `[[rules.windows]]` und App-Gruppen (`apps = [...]`). Die eigene Regel einer App gewinnt über die Gruppe, unabhängig von der Reihenfolge (`rules.rs:1567`). | `scratchpad_options_always_on_top_in_app_groups`, `always_on_top_renders_for_app_groups`, `docs/configuration.md` (Always on top) |
| „scratchpad … den monitor zu pinnen“ | **erfüllt** (Index oder Name; fällt auf den fokussierten Monitor zurück; nach Wiederanschließen wieder gepinnt) | `commands.rs:1408-1426`, `wm/mod.rs` `resolve_monitor`; `scratchpad_options_monitor_pins_the_window`, eigene `p16v2_pinned_monitor_disconnect_and_reconnect`; `validate.rs:131-143` |
| „bei fokus verlust automatisch ausblenden“ | **erfüllt mit Einschränkung**: funktioniert bei Fenstern anderer Prozesse; bei einem anderen Fenster desselben Prozesses (Terminal, Explorer samt Desktop und Taskleiste, Browser) nicht (P16v2-M1) | `events.rs:818-832`; `scratchpad_options_hide_on_focus_loss*`, eigene `p16v2_minimize_and_restore_in_both_orders`, `p16v2_focus_commands`, `p16v2_two_scratchpad_windows`; fehlschlagend `p16v2_bug_*` |

## Status der Befunde aus früheren Versuchen
| Befund | Status | Beleg |
|---|---|---|
| P16-N1 (veraltete Berichte nach asynchronem `SetWindowPos`, Start nach Absturz) | **behoben** | Schutzfrist `TOPMOST_GUARD_MS = 400` (`wm/mod.rs:111`, `events.rs:100-107`). Ein abweichender Bericht innerhalb der Frist übernimmt den angefragten Zustand. Nach der Frist wird neu angefragt (`p16v1_stale_reports_do_not_use_up_the_corrections`, `p16v1_a_request_that_did_not_work_is_repeated_after_the_guard`). Beim Start bekommt der Kern den zurückgegebenen Zustand vorgegeben (`manager.rs:404-420`, 490, 524), mit Test für die verzögerte Ausführung (`always_on_top_given_back_at_start_is_set_again_before_the_window_carries_it_out`). Später beim Start gelesene, noch alte Berichte fängt die Schutzfrist ab. Restrisiko: Bei Threads, die länger als 0,4 s brauchen, greift wieder die Begrenzung (selbstheilend). |
| P16-N2 (besitztes Fenster mit `false` pendelt mit dem Besitzer) | **behoben** | `apply_topmost` filtert `false` bei `flags.owned`. Test `p16v1_owned_dialog_follows_its_owner` mit nachgebildeten Besitzer-Regeln: 0 Anfragen in einer Minute. Doku-Satz in `configuration.md` und im Doc-Kommentar von `Rule::always_on_top`. |
| P16-N3 (Doku: Zahl der Korrekturen, Freigabe-Satz, Rückgabe) | **behoben** | Die erste Anfrage zählt nicht mehr (`TOPMOST_BURST_MAX`-Kommentar). Damit gibt es vier Korrekturen wie dokumentiert (`p16v1_four_corrections_within_the_period`). Doku: „(Tessera's first request does not count)“, „also when a rule of yours ignores the window now“ und der Satz zur unbemerkten Änderung in der App sind ergänzt. |
| P16-N4 (Testlücken) | **weitgehend behoben** | Zufallstest übernommen (`tests_p16v1.rs`, `p16v1_random_always_on_top_sessions`, bei mir 20 000 Fälle grün), Property-Orakel `assert_always_on_top`, Rendertests für Feld und Variantentitel. Offen und in `docs/reviews/README.md` vermerkt: Die Simulation kennt nur `true` an `float.exe` und prüft nur nach Stopp und Absturz (siehe P16v2-N3). |

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel

**P16v2-M1 – `hide_on_focus_loss` blendet bei anderen Fenstern desselben Prozesses nicht aus**
- Fundstelle:
  - `crates/core/src/wm/events.rs:824-825`: `same_app` vergleicht nur `pid` und
    `process_started`, und ein solches Fenster schließt das Ausblenden aus;
  - `docs/configuration.md:632-634`: „(a click on another window, the desktop or the taskbar)“.
- **BESTÄTIGT im Modell** (`p16v2_bug_another_window_of_the_same_process_keeps_it_shown`): Ein
  zweites, verwaltetes, nicht besitztes Fenster desselben Prozesses bekommt den Fokus, und das
  Scratchpad-Fenster bleibt sichtbar.
- Praxis: Viele Programme halten alle Top-Level-Fenster in einem Prozess, darunter Windows Terminal
  (Standard), Browser, VS Code und andere Electron-Apps sowie Explorer. Bei Explorer gehören auch
  Desktop (`Progman`/`WorkerW`) und Taskleiste (`Shell_TrayWnd`) zu `explorer.exe`, solange
  „Ordnerfenster in eigenem Prozess“ aus ist. Liegt ein Explorer-Fenster im Scratchpad, blendet ein
  Klick auf Desktop oder Taskleiste es nicht aus, entgegen der Doku. Liegt ein Terminal- oder
  Browserfenster im Scratchpad (etwa über `send-to-scratchpad`), blendet ein Klick auf ein anderes
  Fenster desselben Programms es nicht aus.
- Umgekehrt (Randfall): Bei UWP-Apps meldet das Rahmenfenster die PID von
  `ApplicationFrameHost.exe`, aber die Startzeit der App (`daemon/src/win/info.rs:111-116`).
  Eigene Fenster der App (`CoreWindow`, App-PID) gelten deshalb als „fremd“ und blenden aus.
- Vorschlag: Als „eigen“ nur Fenster desselben Prozesses zählen, die besitzt sind
  (`flags.owned`) oder die Tessera nicht verwaltet (Popups, Menüs). Ein anderes verwaltetes,
  nicht besitztes Fenster und die Shell-Klassen (`Progman`, `WorkerW`, `Shell_TrayWnd`,
  `Shell_SecondaryTrayWnd`) gelten immer als Fokusverlust. Besser wäre der Wurzelbesitzer
  (`GetAncestor(GA_ROOTOWNER)`) als Feld in `WindowInfo`, dann ist „eigen“ gleich „gehört zum
  Scratchpad-Fenster“. Den Doku-Satz anpassen und meinen Test übernehmen.

### Niedrig

**P16v2-N1 – Ein Fokusbericht ohne Fensterinformation hebt das Ausblenden für den nächsten Wechsel auf**
- Fundstelle:
  - `crates/core/src/wm/events.rs:762-766`: `WindowFocused(None)` leert `self.foreground`;
  - `events.rs:822`: Ohne `previous` kehrt `hide_scratchpad_on_focus_loss` sofort zurück.
- **BESTÄTIGT im Modell** (`p16v2_bug_focus_without_information_in_between`).
- `window_info` liefert `None` für Fenster des eigenen Prozesses (`info.rs:106`), für Kindfenster
  und für schon zerstörte Fenster. Ein Beispiel ist das Tray-Menü von Tessera, das zum Anzeigen ein
  eigenes Fenster in den Vordergrund holt. Folgt danach ein Klick auf ein anderes Programm, bleibt
  das Scratchpad-Fenster stehen, bis es selbst wieder den Fokus hatte.
- Vorschlag: Statt des letzten Vordergrunds ein eigenes Merkmal „Scratchpad-Fenster hatte den
  Fokus“ führen. Es wird gesetzt, wenn ein Bericht das Scratchpad-Fenster (oder ein eigenes
  Fenster) meldet, und gelöscht, wenn ausgeblendet oder versteckt wird. Ein `None`-Bericht lässt es
  stehen.

**P16v2-N2 – Doppeltes `toggle-scratchpad` mit ausstehendem Fokusbericht blendet wieder aus**
- Fundstelle: `crates/core/src/wm/events.rs:822-825` zusammen mit `commands.rs:1382-1402`.
- **BESTÄTIGT im Modell** (`p16v2_bug_quick_double_toggle_with_a_queued_focus_report`): Das
  erste Drücken blendet aus, und der Fokus geht an den Editor (Bericht noch in der Warteschlange).
  Das zweite Drücken zeigt das Fenster wieder. Dann kommt der Bericht des Editors an: `previous`
  ist noch das Scratchpad-Fenster, also wird ausgeblendet. Die letzte Absicht des Nutzers war
  „zeigen“.
- Einordnung: Das Fenster für diesen Wettlauf ist kurz (Laufzeit eines Fokusberichts). Bei
  schnellem Doppeldruck oder einem trägen System ist er aber erreichbar, und der Test der Änderung
  behandelt nur den umgekehrten Fall (Bericht vor dem ersten Fokus).
- Vorschlag: Beim Zeigen (`show_scratchpad`) einen Zeitstempel oder eine Sequenz merken. Ein
  Fokusverlust zählt erst, wenn seit dem Zeigen ein Bericht das Scratchpad-Fenster als Vordergrund
  gemeldet hat. Das passt zum Merkmal aus N1: Es wird beim Zeigen gelöscht und erst durch den
  Fokusbericht des Fensters gesetzt.

**P16v2-N3 – Kleinere Test-, Modell- und Protokoll-Lücken**
- `crates/core/src/wm/tests.rs:425-430`: Das Harness wendet `SetTopmost` sofort an.
  `crates/daemon/src/manager/sim.rs:1208-1214`: Die Simulation macht es ebenso und kennt weder
  `false` noch die Scratchpad-Optionen. Sie prüft topmost nur nach Stopp und Absturz (Rest von
  P16-N4). Die Schutzfrist ist nur in Einzeltests abgedeckt.
- Für die Scratchpad-Optionen gibt es keinen Zufallstest. Mein `p16v2_random_scratchpad_sessions`
  (Toggle, Klicks, `send-to-scratchpad`, Minimieren und Wiederherstellen, `toggle-sticky`,
  `focus-window`, Neuladen beider Schalter) ist grün und kann übernommen werden.
- `crates/core/src/wm/commands.rs:1412`: Solange der gepinnte Monitor fehlt, schreibt jedes
  Zeigen des Scratchpads eine `warn`-Zeile ins Log. Einmal pro Monitorwechsel würde reichen, oder
  `debug`.
- Vorschlag: Meinen Zufallstest und die Positivtests übernehmen. In der Simulation eine Regel mit
  `false` und eine Laufzeitprüfung für `float.exe` ergänzen. Die Warnung drosseln.

## Was für 8.5 fehlt
Nichts; der Nachtrag ist bestanden. Zur Behebung empfohlen, nach Priorität:
1. **P16v2-M1:** „Eigene Fenster“ enger fassen (besitzt oder unverwaltet, Shell-Klassen
   ausgenommen), Doku-Satz anpassen, Test übernehmen.
2. **P16v2-N1/N2:** Merkmal „Scratchpad-Fenster hatte seit dem Zeigen den Fokus“ statt des letzten
   Vordergrunds.
3. **P16v2-N3:** Zufallstest übernehmen, Simulation erweitern, Warnung drosseln.

## Ausgeführte Prüfungen
- **Basis:** Arbeitsbaum auf `0340d49` (Branch `claude/project-thread-3j2lgo`, Basis `5bcf843`);
  Linux, kein Windows-Rechner.
- **Lints:**
  - `cargo fmt --all -- --check` → sauber (Exit 0);
  - `cargo clippy -p tessera-core -p tessera-config -p tessera-daemon -p tessera-settings --all-targets --no-deps -j 3 -- -D warnings` → Exit 0;
  - dasselbe mit `--target x86_64-pc-windows-gnu` → Exit 0 (nur die harmlosen windres-Warnungen).
- **Tests:** zusammen **1 807 bestanden, 0 fehlgeschlagen, 8 ignoriert**:
  - `cargo test -p tessera-core -j 3` → 495 bestanden, 1 ignoriert;
  - `cargo test -p tessera-config -j 3` → 461 bestanden, 3 ignoriert;
  - `cargo test -p tessera-daemon -j 3` → 355 bestanden, 3 ignoriert;
  - `cargo test -p tessera-settings --lib -j 2` → 496 bestanden, 1 ignoriert.
- **Property-Tests:**
  - `PROPTEST_CASES=20000 cargo test --release -p tessera-core -- p16v2_random p16v1_random random_sessions` → 14 Tests grün, 18.2 s. Darin: `random_sessions_*`, `rv3_*`, `rv4_*`, `p1v13_ok_*`, `stack_group_*`, `p16v1_random_always_on_top_sessions` und mein `p16v2_random_scratchpad_sessions`, alle mit eingebundenen Review-Tests;
  - `PROPTEST_CASES=2000 cargo test --release -p tessera-daemon --lib random_desktop_sessions` → `_hide` und `_minimize` grün, 8.4 s.
- **Eigene Tests:** `review-tests/phase-16-attempt-2.rs`. Für den Lauf war die Datei vorübergehend
  per `include!` am Ende von `crates/core/src/wm/tests.rs` eingebunden, danach wieder entfernt.
  Ergebnis: 12 Tests, davon 9 grün und 3 `p16v2_bug_*` erwartungsgemäß rot (siehe unten).
  - Eine erste Fassung des Zufallsorakels verlangte das Ausblenden auch dann, wenn
    `hide_on_focus_loss` eingeschaltet wurde, während das Scratchpad-Fenster nicht den Fokus hatte.
    Das widerspricht der Spezifikation („wenn es den Fokus hatte“), deshalb ist das Orakel
    korrigiert.
- **Code gelesen:**
  - der Diff vollständig;
  - `events.rs`: `on_focused`, `update_info`, `record_user_minimize`, `minimized_from`,
    `restore_minimized`, `place_back`, `park`;
  - `commands.rs`: `cmd_toggle_scratchpad`, `show_scratchpad`, `focus_managed`,
    `SendToScratchpad`, `toggle-sticky`;
  - `wm/mod.rs`: `apply_decorations`, `windows_in_front`, `apply_topmost`, `in_scratchpad`,
    `resolve_monitor`, `check_invariants`;
  - `monitors.rs`: `on_monitors_changed`;
  - `daemon`: `manager.rs` (Start, `restore_desktop`, `emergency_restore`, Effektverteilung,
    Fokusberichte) und `win/info.rs` (PID, UWP, `None`-Fälle);
  - `recovery.rs`, `validate.rs`, die Einstellungsseiten und die Doku.
- **Aufräumen:** Produktcode unverändert. `git status` zeigt nur `review-tests/phase-16-attempt-2.rs`.

## Liste der Review-Tests (`review-tests/phase-16-attempt-2.rs`)
| Test | Ergebnis | Zweck |
|---|---|---|
| `p16v2_bug_another_window_of_the_same_process_keeps_it_shown` | **rot** (P16v2-M1) | zweites Fenster desselben Prozesses bekommt den Fokus |
| `p16v2_bug_focus_without_information_in_between` | **rot** (P16v2-N1) | `WindowFocused(None)` zwischen Scratchpad und anderem Programm |
| `p16v2_bug_quick_double_toggle_with_a_queued_focus_report` | **rot** (P16v2-N2) | Doppeldruck mit ausstehendem Fokusbericht |
| `p16v2_minimize_and_restore_in_both_orders` | grün | Minimieren mit Fokusbericht vor bzw. nach dem Minimierbericht, Wiederherstellen zeigt es |
| `p16v2_focus_commands` | grün | `focus-window` zeigt, `focus-app` eines anderen Programms blendet aus |
| `p16v2_two_scratchpad_windows` | grün | Wechsel zwischen zwei Scratchpad-Fenstern verschiedener Programme |
| `p16v2_pinned_monitor_disconnect_and_reconnect` | grün | gepinnter Monitor fehlt bzw. kommt wieder |
| `p16v2_always_on_top_minimize_and_leaving` | grün | minimiert bleibt topmost, `toggle-sticky` gibt zurück, eigenes topmost bleibt unberührt |
| `p16v2_always_on_top_turned_on_by_reload` | grün | Einschalten per Neuladen |
| `p16v2_estimate_in_front_reads_the_new_state` | grün | `windows_in_front` sieht den neuen Zustand im selben Durchlauf |
| `p16v2_random_scratchpad_sessions` (Property) | grün (256 Fälle Debug, 20 000 Release) | unabhängiges Orakel für `always_on_top` und `hide_on_focus_loss` im Scratchpad |

## Nur unter echtem Windows prüfbar
- Ob ein topmost gesetztes Scratchpad-Fenster nach dem Verstecken per Cloak oder Minimieren und
  erneutem Zeigen topmost bleibt (Z-Reihenfolge beim Wiederauftauchen).
- Welche Fensterwechsel Windows tatsächlich meldet: Alt+Tab-Umschalter, Startmenü, Suche,
  Benachrichtigungen. Jeder davon blendet ein Scratchpad-Fenster mit `hide_on_focus_loss` aus,
  der Umschalter schon beim Drücken von Alt+Tab.
- Fokuswechsel beim Wechsel des virtuellen Desktops in Kombination mit `hide_on_focus_loss` (das
  Fenster kommt nach der Rückkehr versteckt zurück).
- Die Punkte aus Versuch 1 (Rahmen und Stapelleiste bei topmost-Fenstern, Laufzeit von
  `SWP_ASYNCWINDOWPOS`).

## Begründung der Note
Alle vier Wünsche des Auftraggebers sind umgesetzt. Die Scratchpad-Optionen fügen sich ohne neuen
Zustand in die vorhandene Topmost-Maschinerie und die Monitorauflösung ein. Die vier Befunde aus
Versuch 1 sind behoben und mit Tests belegt. Alle Prüfungen sind grün, auch mein unabhängiger
Zufallstest über die Scratchpad-Optionen.

Gegen eine höhere Note stehen die zu grobe Prozessheuristik beim Ausblenden (P16v2-M1). Sie trifft
gerade typische Scratchpad-Kandidaten wie Terminal und Explorer, und bei ihnen stimmt der Doku-Satz
zu Desktop und Taskleiste nicht. Dazu kommen zwei Wettläufe mit kleiner Wirkung (P16v2-N1, N2) und
verbliebene Modell- und Testlücken (P16v2-N3). Rechnerisch ergibt sich **8.72 ≈ 8.7**; der
Nachtrag ist bestanden.

## Code-Review-Note (Schulnote)
**2 (gut).** Der Code ist knapp, gut kommentiert und folgt konsequent den Mustern des Projekts.
Die Befunde aus Versuch 1 sind sauber und mit Tests behoben. Für eine 1 fehlt eine robustere
Bestimmung der „eigenen Fenster“ beim Ausblenden bei Fokusverlust; die zwei Fokus-Wettläufe sind
nur Randfälle.

## Nachprüfung der Nachbesserung (d272b89)

Vom selben Review-Agenten (Reasoning high) nach der Nachbesserung, unverändert übernommen.

Nachprüfung von `d272b89`: M1, N1 und N2 sind behoben, N3 nur teilweise. Die Nachbesserung bringt einen neuen niedrigen Fehler mit, `hide_on_focus_loss` greift damit in einem Fall nicht mehr, in dem es vorher griff.

**Prüfungen:**
- `cargo fmt` ist sauber.
- Clippy für core und daemon ist ohne Befund, unter Linux und mit dem Windows-Ziel.
- `cargo test -p tessera-core -j 3`: 507 bestanden, 1 ignoriert.
- `cargo test -p tessera-daemon -j 3`: 355 bestanden, 3 ignoriert.
- Die Property-Tests des Kerns sind grün: 14 Tests mit je 20 000 Fällen, darunter `p16v2_random` und `p16v1_random`.
- Die Daemon-Simulation `random_desktop_sessions` ist mit 1 000 Fällen grün.
- Meine zwei Sondentests hatte ich nur vorübergehend eingebunden; `git status` ist sauber.

**Status je Befund:**
- **P16v2-M1: behoben.** `own_window_of` (`events.rs:843`) zählt als eigene Fenster nur besitzte oder nicht verwaltete Fenster desselben Prozesses. Desktop und Taskleiste sind ausgenommen. Der Aufruf nach `try_manage` ist dafür nötig und richtig. Doku und Hilfetext sind angepasst, und es gibt Tests, auch für Desktop und Flyout.
- **P16v2-N1: behoben.** Das neue Merkmal `scratchpad_focused` ersetzt den Vergleich mit dem letzten Vordergrund. Ein Fokusbericht ohne Fensterinformation lässt es unberührt.
- **P16v2-N2: behoben.** `set_scratchpad_visible` (`mod.rs:2020`) setzt das Merkmal bei jedem Zeigen und Ausblenden zurück. Alle Stellen, die den Sichtbarkeitszustand setzen, laufen jetzt darüber.
- **P16v2-N3: teilweise behoben.**
  - Erledigt: Der Zufallstest und die Positivtests sind übernommen. Die Warnung bei fehlendem Monitor kommt nur noch einmal (`commands.rs:1410-1416`).
  - Offen: Harness und Simulation wenden `SetTopmost` weiterhin sofort an. Die Simulation hat weder eine Regel mit `false` noch eine Topmost-Prüfung während der Sitzung.
  - Die neue Simulationskonfiguration (`sim.rs:1703`) schaltet `hide_on_focus_loss` und `always_on_top` für alle Simulationsläufe ein. Der Standardfall (beides aus) wird dort nicht mehr geprüft.

**Neue Befunde:**
- **Niedrig, durch die Nachbesserung entstanden:** `mod.rs:2020-2023` zusammen mit `events.rs:822-836`. Das Merkmal wird nur durch einen Fokusbericht gesetzt, der nach dem Zeigen kommt. Meldet Windows die Aktivierung vor dem Ereignis, das das Fenster wieder zeigt, bleibt es leer, obwohl das Fenster den Fokus hat. Das passiert beim Wiederherstellen aus der Taskleiste (Fokus vor Wiederherstellen) und vermutlich bei der Rückkehr von einem anderen virtuellen Desktop (Fokus vor dem Uncloak-Ereignis). Der nächste Klick auf ein anderes Programm blendet dann nicht aus. Bestätigt mit einem Sondentest (`probe_focus_report_before_restore`, schlägt fehl). Vor der Nachbesserung hätte der alte Vergleich hier ausgeblendet. Vorschlag: In `restore_minimized` und `place_back`, die Windows auslöst, das Merkmal setzen, wenn der gemeldete Vordergrund schon dieses Fenster ist. Bei den Befehlen (`toggle-scratchpad`) bleibt es leer, damit N2 nicht zurückkommt.
- **Niedrig, Randfall:** `events.rs:848`. Ein besitztes Fenster desselben Prozesses zählt als eigenes, auch wenn es zu einem anderen Fenster gehört, etwa der Dialog eines zweiten, gekachelten Terminalfensters. Das Scratchpad bleibt dann sichtbar (per Sondentest bestätigt). Die Doku sagt dagegen „that belong to it (dialogs)“. Ganz lösen ließe sich das nur mit dem Wurzelbesitzer (`GA_ROOTOWNER`) in `WindowInfo`.

**Code-Review-Note für den Gesamtstand des PRs: 2 (gut).** Die Nachbesserung ist klein, sauber gekapselt (`set_scratchpad_visible`, `own_window_of`) und gut getestet, und sie behebt M1, N1 und N2 an der Ursache. Für eine 1 fehlen der Fall „Fokus vor dem Wiederherstellen“ und die verbliebenen Lücken in der Simulation.

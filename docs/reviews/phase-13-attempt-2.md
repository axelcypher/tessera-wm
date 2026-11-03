# Review Phase 13 – Stapel-Gruppen in Fensterregeln (Versuch 2, Nachprüfung)
**Note: 9.0 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft werden die Korrekturen der Befunde aus `phase-13-attempt-1.md`: `3a6c1ce` („Fix the findings
of review phase 13 attempt 1“) und `8144c6c` („Leave restarts after delayed echoes out of the stack
property test“), auf `dev` zusammengeführt (Stand `28e2418`). Kriterien und Gewichte sind die von
Versuch 1. Am Produktcode habe ich nichts geändert.

Ergebnis:
- **P13-M1 ist behoben, an einer Stelle für beide Wege.** `stack_group_container` gibt auf einem
  Arbeitsbereich ohne Kachelung `None` zurück (`crates/core/src/wm/stack_groups.rs:28-30`); damit
  stapeln weder `place_new` noch `enforce_rules`. `new_window = "append"` stapelt dort ebenfalls
  nicht mehr (`wm/mod.rs:1373`). Diese Verhaltensänderung steht im CHANGELOG unter „Changed“, in
  der Doku-Tabelle von `general.new_window` und im Schema.
- **P13-N1 ist behoben,** wie vorgeschlagen mit `Container::insert` hinter dem vorderen Fenster
  (`wm/events.rs:750-751`). Die Fenster vorne und der Fokus ändern sich nicht. Der Fix verschiebt den
  Fall aber: Ist das *verschobene* Fenster das fokussierte und der Ziel-Arbeitsbereich sichtbar,
  wird jetzt dieses Fenster versteckt, und niemand fordert den Fokus an (P13v2-N1, neu, Niedrig).
- **P13-N2, N3 und N4 sind erledigt:**
  - Doku „ASCII“ mit Beispiel.
  - Reviewer-Szenarien als reguläre Tests. Der Property-Test hat die Orakel „oben im Stapel“ und
    „kein Umstapeln“ und deckt native Maximierung, Vollbild, Desktop-Rundreisen, verzögerte Echos
    und gebündelte Spawns ab.
  - Die Daemon-Simulation hat zwei Fenster einer Gruppe.
  - Die Einstellungsseite hat einen Interaktionstest (Tippen, Leeren, Auswahl, Undo).
  - Die Doku listet, was stapelt und was nicht.
- **Der Ausschluss in `8144c6c` ist für diesen Test vertretbar, deckt aber einen echten Fehler des
  Kerns zu.** Lasse ich Neustarts nach verzögerten Echos wieder zu, schlagen 7 von 8 parallelen
  Läufen zu je 300 000 Fällen im Modus `minimize` fehl, alle mit demselben Orakel („visibility of …
  desired true, os false“). Die Minimalfälle haben keine Gruppen, die Begründung „Groups play no
  part“ stimmt also. Es ist aber kein Artefakt des Testgerüsts: Der Kern verliert beim Neustart sein
  Wissen, dass die Anwendung das Fenster versteckt hat. Ich stufe das als Befund der Phase 1 ein
  (P1v8-N1, Niedrig, siehe `phase-1-attempt-8.md`). Die Begründung im Kommentar („as in the other
  property tests“) ist ungenau, weil `rv3_*` keine Verzögerungen kennt. Dazu P13v2-N3.
- **Alle regulären Läufe sind grün:**
  - die zwei Stapel-Property-Tests mit je 200 000 Fällen, zusammen mit `random_sessions_*`, `rv3_*`
    und `rv4_*` (8 Tests, 145 s);
  - die Daemon-Simulation (jetzt mit Gruppen) mit 5 000 Fällen je Modus.

  In den längeren Läufen fand der Stapel-Test außerdem einen Kernfehler ohne Gruppenbezug: Ein
  Reload nach Leerlauf stapelt um (P1v8-N4).

Neu sind drei niedrige Befunde. Rechnerisch **9.03 ≈ 9.0**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.9 | P13-M1 zentral und für alle Platzierungswege behoben (eigener Test `p13v2_ok_no_join_on_a_workspace_without_tiling`, dazu die übernommenen Tests). P13-N1 behoben. 8 × 200 000 Kernfälle und 2 × 5 000 Simulationsfälle grün. Abzug: P13v2-N1 (der Fix von N1 versteckt jetzt das verschobene Fenster, wenn es das fokussierte ist; vorher blieb es in diesem Fall vorne sichtbar). Ein vor dem Abschalten der Kachelung gebildeter Stapel bleibt ohne Stackbar (P13v2-N2; für vom Nutzer gebildete Stapel älter als die Gruppen). |
| Erfüllung des Auftrags | 20 % | 9.3 | „Nur gekachelte Fenster stapeln“ gilt jetzt auch für Arbeitsbereiche ohne Kachelung. Die Verhaltensänderung bei `append` ist begründet und dokumentiert („Changed“). Alle übrigen Vorgaben aus Versuch 1 gelten weiter (übernommene Szenarien grün). |
| Testqualität & Abdeckung | 15 % | 9.0 | Alle Lücken aus P13-N3 geschlossen: Orakel „oben“ und „kein Umstapeln“, `StackOp` mit nativer Maximierung, Rundreisen, `Delay`, `TimeJump`, `SpawnBatched`, Gruppen in der Simulation (`sim.rs:1617-1618`), Interaktionstest `editing_the_stack_group`. Abzüge: Kein Orakel prüft den Vordergrund nach einem erzwungenen Beitritt (P13v2-N1 bleibt unentdeckt). Der Ausschluss in `8144c6c` verweist nicht auf einen Befund (P13v2-N3). |
| Konfiguration & Doku | 10 % | 9.0 | Liste „places / does not place“, ASCII-Hinweis mit Beispiel, `new_window` in Tabelle, Schema und CHANGELOG. Abzug: „On a workspace without tiling nothing is stacked“ (`docs/configuration.md:657-659`) stimmt nur für neue Stapel (P13v2-N2). |
| Einstellungsanwendung/Bedienung | 10 % | 9.0 | Die Logik ist in testbare Funktionen ausgelagert (`type_stack_group`, `choose_stack_group`, `other_stack_groups`, `rules_page.rs:614-634`). Eine Auswahl aus „Groups in use“ ist ein eigener Undo-Schritt (`end_edit` davor und danach). Der Test deckt Tippen, Leeren, Auswahl und Undo ab. Unverändert: Das Feld steht nach den generischen Feldern. |
| Codequalität | 10 % | 9.0 | Der Ausschluss ohne Kachelung steht an einer Stelle (`stack_group_container`) und ist begründet. Die Kommentare an `place_new` und `enforce_rules` erklären das Verhalten. Die doppelte Beitrittslogik in `place_new`/`enforce_rules` bleibt, ist aber jetzt bewusst verschieden (vorne mit Fokus beim Verwalten, hinten beim Erzwingen). |

Rechnung: 0.35·8.9 + 0.20·9.3 + 0.15·9.0 + 0.10·9.0 + 0.10·9.0 + 0.10·9.0
= 3.115 + 1.860 + 1.350 + 0.900 + 0.900 + 0.900 = **9.025 ≈ 9.0**

## Status der Befunde aus Versuch 1
| ID | Status | Beleg |
|---|---|---|
| P13-M1 (Mittel) | **behoben** | `stack_groups.rs:28-30`; `append` ohne Kachelung: `wm/mod.rs:1373`; Tests `no_stacking_on_a_workspace_without_tiling`, `an_enforced_move_to_a_workspace_without_tiling_creates_a_tile` (`tests_stack.rs:261-305`), mein `p13v2_ok_no_join_on_a_workspace_without_tiling`. Das Orakel des Property-Tests schließt solche Arbeitsbereiche ausdrücklich aus (`tests_stack.rs`, `tiling`). Doku `configuration.md:657-659`, CHANGELOG „Changed“. Rest siehe P13v2-N2. |
| P13-N1 (Niedrig) | **behoben** (mit Nebenwirkung P13v2-N1) | `events.rs:750-751`; Test `an_enforced_join_into_the_focused_stack_keeps_the_focus` (Vordergrund bleibt Discord). |
| P13-N2 (Niedrig) | **behoben** (Doku) | `configuration.md:663-664` mit Beispiel `"ärzte"`/`"ÄRZTE"`; Doc-Kommentar `stack_groups.rs:25-26`; `other_stack_groups` sagt es ebenfalls. |
| P13-N3 (Niedrig) | **behoben** | Property-Test `tests_stack.rs:787-916`: Orakel „oben“ (`front_of`), „kein Umstapeln“ (`stack_pairs`), erweiterte `StackOp`; Simulation mit Gruppen `sim.rs:1617-1618`; `editing_the_stack_group` (`rules_page.rs`). |
| P13-N4 (Niedrig) | **behoben** | `configuration.md:671-686`: was platziert (Verwalten, auch nach App-Hide im Modus `hide`; erzwungene Regel) und was nicht (Wiederherstellen, Rückkehr vom anderen Desktop, `toggle-float`, Reload, eigene Befehle). |

## Prüfung von `8144c6c`
- **Was ausgeschlossen wird:** ein `Restart` im Stapel-Property-Test, sobald in der Sitzung einmal
  Echos verzögert waren (`tests_stack.rs:842-847`).
- **Ist der Fall echt?** Ich habe den Ausschluss im Worktree per Umgebungsvariable abschaltbar
  gemacht (nur die Testdatei, danach zurückgesetzt):
  - Modus `minimize`: 8 parallele Läufe zu je 300 000 Fällen, 7 rot nach 600 bis 290 000 Fällen;
  - Modus `hide`: siehe „Ausgeführte Prüfungen“.

  Der kürzeste Minimalfall (Modus `minimize`, keine Gruppen):
  `[Delay(false), Spawn(0), send-to-scratchpad, Restore(0), AppHide(0), Restart, AppHide(0), toggle-scratchpad]`.
  Als deterministischer Test: `review-tests/phase-1-attempt-8.rs`,
  `p1v8_bug_n1_restart_adopts_a_window_its_application_hid`.
  - Die alte Instanz führt das Fenster als `app_hidden` (von Tessera minimiert, von der Anwendung
    versteckt). Es steht in `hidden_windows()`, also in der Wiederherstellungsliste des Daemons, und
    in der Sitzung.
  - Die neue Instanz übernimmt es als von Tessera verstecktes Fenster. `toggle-scratchpad` will es
    zeigen; der Executor zeigt ein unsichtbares, per Minimieren verstecktes Fenster aber nicht
    (`undo_hide_of`). Der Kern hält ein unsichtbares Fenster für sichtbar.
  - Ohne Neustart ist alles richtig: Die alte Instanz gibt das Fenster frei, sobald es ins Bild
    käme (`p1v8_ok_without_restart_the_window_is_released`).
- **Ist das ein Gerüst-Artefakt?** Nein. `stack_restart` nimmt als Wiederherstellungsliste genau
  `hidden_windows()`, wie der Daemon (`manager.rs:499`, `:941`), und die neue Instanz entscheidet wie
  `Manager::start` (`manager.rs:504-520`: übernommen und in `kept_hidden`, also bleibt es versteckt).
  Es ist ein Fehler des Kerns: `app_hidden` überlebt den Neustart nicht.
- **Urteil:** Für den Stapel-Test ist der Ausschluss vertretbar, die Gruppen spielen keine Rolle.
  Der Fall gehört aber als Befund geführt, nicht nur als Kommentar (P13v2-N3).

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `28e2418`; Windows 11, `cargo +1.97.0`. Freier
  Platz auf F: vor den Builds 102 GB.
- **Diffs gelesen:** `git show 3a6c1ce` (Kern, Simulation, Einstellungen, Doku, Schema, CHANGELOG),
  `git show 8144c6c`; dazu `Container::insert` (`model.rs:99-109`).
- **Lints:** `cargo +1.97.0 fmt --all -- --check` sauber;
  `cargo +1.97.0 clippy -p tessera-core -p tessera-daemon -p tessera-config -p tessera-cli -p tessera-settings --all-targets --locked -- -D warnings`
  sauber. Das Ziel `x86_64-pc-windows-gnu` ist nicht installiert; der Wirt ist Windows (MSVC).
- **Tests:**
  - `tessera-core` (Release): 322 bestanden, 1 ignoriert;
  - `tessera-settings`: alle bestanden, darunter `editing_the_stack_group`;
  - `tessera-config` und `tessera-cli` grün (Zahlen in `phase-2-attempt-7.md`).
- **Property-Tests** (Release, `PROPTEST_CASES=200000`), 8 Tests in 145 s grün:
  `stack_group_random_sessions_hide`/`_minimize`, `random_sessions_*`, `rv3_random_sessions_ext_*`,
  `rv4_random_sessions_ext_*`.
- **Daemon-Simulation:** `PROPTEST_CASES=5000 cargo test -p tessera-daemon --release --lib random_desktop_sessions`
  grün in beiden Modi (203 s), jetzt mit der Gruppe `chat` für `app0`/`app1`.
- **Ausschluss `8144c6c` abgeschaltet** (siehe oben):
  - `minimize`: 20 000 und 400 000 Fälle grün, 8 × 300 000 parallel mit 7 Fehlschlägen desselben
    Orakels;
  - `hide`: 20 000 Fälle grün; 8 × 300 000 parallel mit 2 Fehlschlägen („after Reload: the stack
    relation … changed“, keine Gruppen, kein verzögertes Echo). Ursache ist ein Kernfehler
    (P1v8-N4: `update_settings` ohne Zeitstempel). Der Fall kann also auch den regulären
    Stapel-Test treffen (etwa 1 auf 1,2 Mio. Fälle). Test
    `p13v2_bug_reload_restacks_after_a_restart` (rot).
- **Eigene Tests:** `review-tests/phase-13-attempt-2.rs`. Für den Lauf habe ich die Datei per
  `include!` am Ende von `crates/core/src/wm/tests.rs` eingebunden und danach wieder entfernt.
  - Grün: `p13v2_ok_enforced_move_without_a_group_keeps_the_foreground_visible`,
    `p13v2_ok_no_join_on_a_workspace_without_tiling`,
    `p13v2_obs_a_group_stack_survives_toggle_tiling_without_a_stackbar` (belegt P13v2-N2),
    `p13v2_obs_restart_after_restore_and_app_hide_with_pending_echoes` (gibt die Zustände aus:
    ohne Verzögerung nicht verwaltet; mit Verzögerung verwaltet, als versteckt gelistet, nach dem
    Neustart wieder verwaltet).
  - Rot wie erwartet: `p13v2_bug_enforced_join_hides_the_focused_window` (P13v2-N1),
    `p13v2_bug_reload_restacks_after_a_restart` (P1v8-N4).
- **Aufräumen:** Produktcode unverändert; `tests.rs` und `tests_stack.rs` zurückgesetzt, die von
  proptest angelegten Dateien gelöscht, `cargo clean` am Ende.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P13v2-N1 – Erzwungener Beitritt versteckt das fokussierte Fenster, wenn es selbst verschoben wird**
- Fundstelle: `crates/core/src/wm/events.rs:748-751` (`c.insert(c.focused_index(), w)` ohne Blick
  auf den Fokus).
- **BESTÄTIGT** (`p13v2_bug_enforced_join_hides_the_focused_window`):
  - Zwei Monitore; Discord liegt auf „side“ (Monitor B), Telegram auf „main“ (Monitor A),
    fokussiert und im Vordergrund.
  - Eine Regel mit `enforce = "always"` bringt Telegram bei einem Anruf (Titel) nach „side“, in
    Discords Stapel.
  - Telegram landet hinter Discord und wird versteckt. Danach ist `focused_window()` `None` und das
    Vordergrundfenster des Gerüsts `None`. Unter Windows aktiviert das System dann irgendein
    Fenster (wie bei P13-N1).
  - Ohne Gruppe bekommt Telegram eine eigene Kachel, bleibt sichtbar und im Vordergrund
    (`p13v2_ok_enforced_move_without_a_group_keeps_the_foreground_visible`). Vor `3a6c1ce` kam es
    nach vorne und blieb ebenfalls sichtbar.
- Einordnung: Der Fix von P13-N1 deckt den Fall „das vordere Fenster des Zielstapels war
  fokussiert“ ab, nicht den Fall „das verschobene Fenster war fokussiert“. Der Fall ist selten
  (erzwungene Regel mit Titelbedingung, Zielstapel auf einem sichtbaren Arbeitsbereich).
- Fix: Ist `w` das fokussierte Fenster und der Ziel-Arbeitsbereich sichtbar, nach vorne
  (`c.push(w)`) und den Fokus mitnehmen (`focus_location_of(w)` und `request_focus(Some(w), false)`),
  sonst wie jetzt dahinter. Doku `configuration.md:680-683` angleichen.

**P13v2-N2 – Ohne Kachelung bleibt ein bestehender Gruppenstapel ohne Stackbar**
- Fundstelle: `docs/configuration.md:657-659` („On a workspace without tiling … nothing is
  stacked“); `crates/core/src/wm/commands.rs:263-271` (`toggle-tiling` schaltet nur um).
- **BESTÄTIGT** (`p13v2_obs_a_group_stack_survives_toggle_tiling_without_a_stackbar`): Discord und
  Telegram bilden einen Gruppenstapel; danach `toggle-tiling`. Der Stapel bleibt, Discord bleibt
  versteckt, `stackbars()` ist leer. Das ist genau der Zustand, den P13-M1 vermeiden sollte, nur in
  umgekehrter Reihenfolge.
- Für Stapel, die der Nutzer mit `stack` gebildet hat, gilt das schon länger; neu ist, dass Tessera
  sie mit Gruppen von selbst bildet.
- Fix: entweder die Doku auf neue Stapel einschränken („Tessera does not stack windows there;
  stacks made before tiling was switched off stay, without stackbars“) oder auf einem
  Arbeitsbereich ohne Kachelung Stackbars zeichnen. Alternativ beim Abschalten der Kachelung
  entstapeln.

**P13v2-N3 – Der Ausschluss in `8144c6c` verweist auf keinen Befund**
- Fundstelle: `crates/core/src/wm/tests_stack.rs:842-847`.
- Der Kommentar stellt den Fall als Grenze der Property-Tests dar („as in the other property
  tests“). Tatsächlich hat `rv3_*` gar keine Verzögerungen, und `rv4_*` verbindet Verzögerungen
  und Neustarts nur mit `RV4_DELAYS`; dort bleiben bekannte Mehrdeutigkeiten übrig. Der
  ausgeschlossene Fall ist ein Fehler des Kerns (P1v8-N1).
- Fix: Im Kommentar auf P1v8-N1 verweisen und den Minimalfall als Regressionstest mit `#[ignore]`
  (oder als `_bug`-Test im Archiv) ablegen. Nach dem Fix den Ausschluss entfernen.

## Nur unter echtem Windows prüfbar
- P13v2-N1: welches Fenster Windows aktiviert, wenn das Vordergrundfenster versteckt wird.
- Wie Discord/Telegram sich beim Anruf verhalten (Titelwechsel, eigenes Anruf-Fenster), also ob
  die erzwungene Regel in der Praxis das Hauptfenster trifft.
- Die Einstellungsseite in der echten Oberfläche (Fokusverlust beendet die Undo-Gruppe).

## Begründung der Note
`3a6c1ce` schließt den mittleren Befund sauber an einer Stelle und erledigt alle niedrigen Befunde
vollständig, einschließlich der verlangten Testerweiterungen; die Verhaltensänderung bei `append` ist
dokumentiert. Abzüge gibt es für eine Nebenwirkung des N1-Fixes (P13v2-N1), einen Doku-Satz, der
für bestehende Stapel nicht stimmt (P13v2-N2), und einen Testausschluss, der einen echten
Kernfehler nur kommentiert (P13v2-N3, Kernbefund P1v8-N1).

Rechnerisch **9.025 ≈ 9.0**. **BESTANDEN.**

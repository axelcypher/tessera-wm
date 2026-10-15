# Review Phase 13 – Stapel-Gruppen in Fensterregeln (Versuch 1)
**Note: 8.7 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird die neue Funktion `stack = "<gruppe>"` in `[[rules]]`: Commits `c1e551e` („Add stack
groups to window rules“) und `aa4dadd` („Test the stack group warnings of tesserac check“), auf
`dev` zusammengeführt über `6460c66`, `d7d302b` und `4af7e87`. Basis des Reviews ist `4af7e87`.
Die Änderung umfasst 14 Dateien (ohne Review-Doku) mit rund +850/−8 Zeilen.

Was gut ist:
- **Die Kernlogik ist klein und an der richtigen Stelle.** `stack_groups.rs` (44 Zeilen) bestimmt
  den Gruppenstapel; `place_new` und `enforce_rules` nutzen ihn. Die Gruppe ist Teil des
  `RuleOutcome` und wird mit den Regeln neu ausgewertet. Neue Zustände im Manager gibt es nicht,
  deshalb kann auch nichts zwischen Sitzung, Blueprint und Baum auseinanderlaufen.
- **Alle Vorgaben des Auftrags sind umgesetzt:** gemeinsamer Stapel pro Workspace, bei mehreren
  der zuletzt fokussierte, sonst eigener Container nach `slot`/`new_window_position` (auch bei
  `append`), Vorrang vor `general.new_window`, `slot` wird bei bestehendem Stapel ignoriert, nur
  gekachelte Fenster, Warnungen für `float`/`ignore`/`sticky`/`geometry` und leere Namen, kein
  ungefragtes Zurückstapeln, `implies_management`, Schichtung (letzte Regel gewinnt, Policy zuletzt),
  Sitzung und Blueprints, Feld „Stack group“ in der Einstellungsanwendung.
- **Die Entscheidungen des Umsetzers sind sinnvoll.** Namen ohne Groß-/Kleinschreibung und ohne
  umgebende Leerzeichen; eigener Container auch bei `append` (sonst landete ein Gruppenfenster im
  Stapel eines fremden Fensters); Fokus beim Beitritt wie `append`; kein Stapeln beim
  Wiederherstellen aus der Minimierung, bei `toggle-float` zurück und beim Neuladen. Das passt zu
  „nur beim nächsten Platzieren durch Tessera“.
- **Das Orakel des Property-Tests ist unabhängig.** Es rechnet nicht `stack_group_container`
  nach, sondern prüft von außen: Gab es vor dem Schritt ein gekacheltes Fenster der Gruppe auf dem
  Ziel-Workspace, liegt das platzierte Fenster danach in einem Container mit einem Fenster seiner
  Gruppe; sonst allein. Dazu kommt der Vergleich der gespeicherten Gruppe mit der Konfiguration.
- **Alle Läufe sind grün** (Zahlen unter *Ausgeführte Prüfungen*): je 200 000 Fälle für die
  beiden Stapel-Property-Tests und die bestehenden `random_sessions_*`, `rv3_*`, `rv4_*`; meine
  erweiterte Property-Variante mit nativer Maximierung, Vollbild, Desktop-Rundreise und zwei
  zusätzlichen Orakeln ebenfalls 200 000 Fälle je Modus; die Daemon-Simulation mit 5 000 Fällen je
  Modus. Clippy und rustfmt sind sauber.

Was offen bleibt:
- **P13-M1 (Mittel):** Auf einem Workspace ohne Kachelung (`tiling = false`, `toggle-tiling`)
  stapelt Tessera ebenfalls. Das ältere Fenster der Gruppe verschwindet dann, ohne Stackbar und im
  Standardmodus `hide` ohne Taskleisten-Knopf.
- **Niedrig:** P13-N1 (erzwungener Beitritt in den fokussierten Stapel versteckt das
  Vordergrundfenster, ohne das neue zu aktivieren), P13-N2 (Groß-/Kleinschreibung nur für ASCII,
  die Doku sagt allgemein „ignore case“), P13-N3 (Lücken der Tests), P13-N4 (Doku: welche Wege als
  „Platzieren“ zählen).

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.5 | Platzierung stimmt in BSP, Grid, Scrolling, Custom, Monocle, auf versteckten Workspaces, auf mehreren Monitoren, mit nativ maximierten und Vollbild-Fenstern im Stapel (eigene Szenarien, alle konsistent). Virtuelle Desktops: Rundreise ändert nichts; ein geparktes Gruppenfenster ist kein Stapel und kehrt an seinen Platz zurück. Sitzung und Blueprints behalten die Stapel. Keine Invariante verletzt in 8 × 200 000 + 2 × 200 000 + 2 × 5 000 Fällen. Abzug: P13-M1 (Stapel auf Workspaces ohne Kachelung) und P13-N1 (Vordergrund nach erzwungenem Beitritt). |
| Erfüllung des Auftrags | 20 % | 9.2 | Jede Vorgabe ist umgesetzt und mit mindestens einem Szenario belegt (siehe Tabelle unten). Die eigenen Entscheidungen sind nachvollziehbar und im Commit bzw. der Doku festgehalten. Kleiner Abzug: Workspaces ohne Kachelung sind nicht bedacht, obwohl „nur gekachelte Fenster stapeln“ verlangt war. |
| Testqualität & Abdeckung | 15 % | 8.4 | 16 Szenarien, Validierungs-, Settings- und CLI-Tests, zwei Property-Tests mit unabhängigem Orakel. Lücken (P13-N3): Das Orakel prüft nur die Zugehörigkeit, nicht „oben im Stapel“, nicht „zuletzt fokussiert“ und nicht „kein ungefragtes Umstapeln“. Native Maximierung, Desktop-Rundreisen, verzögerte Echos und gebündelte Spawns fehlen im Stapel-Property-Test; die Daemon-Simulation läuft ohne Stapel-Regeln; die Einstellungsseite ist nur auf Rendern getestet. |
| Konfiguration & Doku | 10 % | 8.7 | Schema, Validierung mit fünf Warnfällen, eigener Doku-Abschnitt mit Beispiel und klaren Regeln, CHANGELOG. Ungenau: „ignore case“ gilt nur für ASCII (P13-N2); Workspaces ohne Kachelung und das Wiederverwalten nach App-Hide (stapelt erneut) stehen nicht drin (P13-N4). |
| Einstellungsanwendung/Bedienung | 10 % | 8.8 | Textfeld plus Auswahl „Groups in use“ (ohne Dubletten, ohne die eigene Gruppe), leeres oder nur aus Leerzeichen bestehendes Feld entfernt den Schlüssel, Undo über die bestehende Dokument-Historie (Tippen = ein Schritt, Ende beim Fokusverlust), gesperrte Regeln deaktivieren das Feld, Zusammenfassung „▶ stack chat“. Kleine Abzüge: Das Feld steht nach allen generischen Feldern statt bei `workspace`/`slot`; kein Interaktionstest (Tippen, Leeren, Auswahl, Undo). |
| Codequalität | 10 % | 9.0 | Klein, lesbar, gut kommentiert; `Rule::stack_group()` bündelt Trimmen und Leer-Prüfung für Kern, Validierung und `implies_management`. Clippy sauber. Kleiner Abzug: Die Beitrittslogik ist in `place_new` und `enforce_rules` doppelt (mit unterschiedlicher Fokusbehandlung, siehe P13-N1). |

Gewichtet: 0.35·8.5 + 0.20·9.2 + 0.15·8.4 + 0.10·8.7 + 0.10·8.8 + 0.10·9.0 = 2.975 + 1.840 + 1.260 + 0.870 + 0.880 + 0.900 = **8.725 ≈ 8.7**

## Prüfung der Vorgaben
| Vorgabe | Ergebnis | Beleg |
|---|---|---|
| Fenster derselben Gruppe landen pro Workspace in einem gemeinsamen Stapel | **stimmt** | `crates/core/src/wm/stack_groups.rs:25-43`, `wm/mod.rs:1352-1367`; Tests `stack_group_windows_share_a_stack`, `stack_groups_apply_per_workspace` |
| Bei mehreren Stapeln der zuletzt fokussierte | **stimmt** (Fokus-Historie, dann fokussierter Container, dann erster). Nach einem Neustart ist die Historie leer; dann entscheidet der fokussierte Container (eigener Test `p13_after_a_restart_the_focused_container_decides`). | `stack_groups.rs:38-42`; `stack_group_joins_the_most_recently_focused_stack` |
| Ohne Gruppenstapel eigener Container nach `slot`/`new_window_position` | **stimmt**, auch bei `append` | `wm/mod.rs:1359`, `1372-1388`; `stack_group_slot_applies_without_a_stack`, `stack_group_goes_before_new_window_and_slot` |
| Gruppe vor `general.new_window`, `slot` ignoriert bei bestehendem Stapel | **stimmt** | `wm/mod.rs:1362-1367`; `stack_group_goes_before_new_window_and_slot` |
| Nur gekachelte Fenster; Warnung bei `float`/`ignore` | **stimmt** für Float, Sticky, Scratchpad, Ignore; Warnungen in `crates/config/src/validate.rs:242-262` und `tesserac check`. **Nicht bedacht:** Workspaces ohne Kachelung (P13-M1). | `floating_and_sticky_windows_do_not_stack`, `stack_groups_are_checked`, CLI-Test aus `aa4dadd` |
| Kein ungefragtes Zurückstapeln; nur beim nächsten Platzieren (erstes Verwalten, `enforce = "always"`) | **stimmt.** Reload, Retile, Workspace-Wechsel, Desktop-Rundreise, native Maximierung und Vollbild ändern keine Stapel (eigenes Orakel über 400 000 Fälle). Restaurieren aus Minimierung und `toggle-float` zurück stapeln nicht. | `stack_groups_do_not_restack_on_their_own`; eigene `p13_toggle_float_back_does_not_stack`, `p13_random_stack_sessions_ext_*` |
| `stack` zählt als Platzierung (`implies_management`, hebt abgedecktes Community-`ignore` auf) | **stimmt**, nur für abgedeckte `ignore`s (`Rule::covers`) | `rules.rs:332-351`; `stack_rules_imply_management`, `a_placed_window_with_a_group_lifts_a_community_ignore` |
| Schichtung (defaults/policy/Nutzer) | **stimmt**: letzte Regel mit Gruppe gewinnt, leere Namen setzen nichts. Folge: Eine Gruppe aus einer unteren Schicht lässt sich nur durch einen anderen Gruppennamen „aufheben“ (wie bei `workspace`/`slot`; kein Befund). | `rules.rs:1358-1360`; `stack_rules_imply_management` |
| Sitzung und Monitor-Blueprints behalten die Stapel | **stimmt** (die Struktur wird gespeichert, die Gruppe kommt aus den Regeln) | `restored_session_keeps_group_stacks`, `monitor_round_trip_keeps_group_stacks` |
| Feld „Stack group“ auf „App rules“ | **stimmt** | `crates/settings/src/ui/rules_page.rs:574-616`, `crates/settings/src/rules.rs:408-429` |

## Status der Befunde aus früheren Versuchen
Keine; dies ist der erste Versuch der Phase.

## Ausgeführte Prüfungen
- **Basis:** Worktree auf `4af7e87` (`dev`). Freier Platz auf F: vor den Builds 102 GB.
- **Lints:**
  - `cargo +1.97.0 fmt --all -- --check` → sauber;
  - `cargo +1.97.0 clippy -p tessera-core -p tessera-config -p tessera-settings -p tessera-cli --all-targets --locked -- -D warnings` → Exit 0.
  - Das Ziel `x86_64-pc-windows-gnu` ist auf diesem Rechner nicht installiert. Der Wirt ist Windows (MSVC), der Windows-Code ist damit nativ geprüft. Die Änderung berührt keinen Windows-spezifischen Code.
- **Tests:**
  - `tessera-core` (Release, ohne meine Tests): 305 bestanden, 1 ignoriert;
  - `tessera-config`, `tessera-settings`, `tessera-cli` (Debug): 719 bestanden, 0 fehlgeschlagen, 5 ignoriert.
- **Property-Tests** (Release, `PROPTEST_CASES=200000`), alle grün in 194 s:
  - `stack_group_random_sessions_hide`, `stack_group_random_sessions_minimize`;
  - `random_sessions_hide`, `random_sessions_minimize`;
  - `rv3_random_sessions_ext_hide`, `rv3_random_sessions_ext_minimize`;
  - `rv4_random_sessions_ext_hide`, `rv4_random_sessions_ext_minimize`.
- **Eigene Property-Tests** (`PROPTEST_CASES=200000`, 211 s): `p13_random_stack_sessions_ext_hide` und `_minimize`, grün.
- **Daemon-Simulation:** `PROPTEST_CASES=5000 cargo test -p tessera-daemon --release --lib random_desktop_sessions` → beide Modi grün (324 s). Die Simulation enthält keine Stapel-Regeln; sie belegt nur, dass sich nichts verschlechtert hat.
- **Eigene Tests:** `review-tests/phase-13-attempt-1.rs`, für den Lauf temporär per `include!` am Ende von `crates/core/src/wm/tests.rs` eingebunden, danach wieder entfernt. 18 Tests:
  - 13 Szenarien bestehen: Monocle, Scrolling mit Viewport, nativ maximiertes und Vollbild-Fenster vorne im Gruppenstapel, versteckter Workspace auf zweitem Monitor, geparktes Gruppenfenster, Desktop-Rundreise, Workspace ohne Kachelung (belegt P13-M1), Neustart ohne Fokus-Historie, `toggle-float` zurück, App-Hide und erneutes Zeigen (stapelt wieder);
  - 2 Property-Tests (siehe oben) mit zusätzlichen Orakeln: das beigetretene Fenster liegt **oben** im Stapel; Schritte, die nicht platzieren (Reload, native Maximierung/Wiederherstellung, Desktop-Rundreise), ändern nicht, welche gekachelten Fenster sich einen Container teilen; dazu `arrangement` unverändert nach einer Desktop-Rundreise und `rv3_assert_maximized_on_own_monitor`;
  - 2 `p13_bug_*` schlagen erwartungsgemäß fehl (P13-N1, P13-N2).
  - Eine erste Fassung des Umstapel-Orakels schlug an, weil im Minimize-Modus ein von der App verstecktes Fenster beim Reload freigegeben wird. Das ist bestehendes, gewolltes Verhalten ohne Bezug zu Gruppen; das Orakel vergleicht deshalb nur Fenster, die vorher und nachher gekachelt sind.
- **Mutationsprüfung:** nicht durchgeführt; vorübergehende Änderungen am Produktcode sind dem Reviewer nicht erlaubt. Die Stärke der Orakel ist oben analytisch bewertet.
- **Code gelesen:** `rules.rs`, `wm/stack_groups.rs`, `wm/mod.rs` (`place_new`, `try_manage`, `sync_maximized`, `reconcile`), `wm/events.rs` (`enforce_rules`, `on_focused`, Parken), `wm/commands.rs` (Stapel-Befehle), `model.rs`, `config/src/validate.rs`, Schema, `settings/src/rules.rs`, `ui/rules_page.rs`, `ui/widgets.rs`, `document.rs` (Undo), Doku und CHANGELOG.
- **Aufräumen:** Produktcode unverändert (`tests.rs` zurückgesetzt, die von proptest angelegte Datei `crates/core/review-tests/` gelöscht), `cargo clean` am Ende.

## Stärken
- **Minimaler Eingriff:** Die Gruppe ist nur ein Attribut des Regel-Ergebnisses; es gibt keinen zusätzlichen Zustand. Deshalb funktionieren Sitzung, Blueprints, Parken und Neustart ohne eigene Pfade.
- **Klare Abgrenzung von „Platzieren“:** Nur erstes Verwalten und erzwungene Verschiebung stapeln. Das erfüllt „nicht ungefragt zurückstapeln“ ohne Merker, wer was getrennt hat.
- **Durchdachte Randfälle:** eigener Container auch bei `append`; Float/Sticky/Scratchpad zählen nicht als Stapel; leere Namen werden ignoriert und gemeldet; `geometry` als implizites Float wird erkannt.
- **Gute Bedienung:** Vorschläge der benutzten Gruppen vermeiden Tippfehler, die die Gruppe still teilen würden.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel

**P13-M1 – Auf Workspaces ohne Kachelung verschwindet das ältere Fenster der Gruppe ohne Stackbar**
- Fundstelle:
  - `crates/core/src/wm/mod.rs:1352-1367` (`place_new`) und `crates/core/src/wm/events.rs:737-756` (`enforce_rules`): der Beitritt prüft `ws.tiling` nicht;
  - `crates/core/src/wm/mod.rs:697-707` (`is_desired_visible`): auch ohne Kachelung ist nur das vordere Fenster eines Containers sichtbar;
  - `crates/core/src/wm/mod.rs:1524-1527` (`reconcile`): ohne Kachelung wird keine Stackbar gezeichnet.
- **BESTÄTIGT** (`p13_join_on_a_workspace_without_tiling_hides_the_other_window`):
  - Workspace mit `toggle-tiling` aus; Discord öffnet, dann Telegram.
  - Telegram tritt Discords Stapel bei, Discord wird versteckt, `stackbars()` ist leer.
  - Im Standardmodus `window_hiding = "hide"` hat Discord dann auch keinen Taskleisten-Knopf. Erreichbar ist es nur noch über `cycle-stack`, `focus-app` oder indem man Telegram schließt.
- Einordnung:
  - Ein Workspace ohne Kachelung lässt Fenster laut Doku „where they are“ (`docs/configuration.md:523`, `model.rs:241`).
  - Die Doku verspricht für Gruppen „one tile, with the stackbar to switch between them“ (`docs/configuration.md:629`).
  - Der Auftrag verlangt „nur gekachelte Fenster stapeln“.
  - Das gleiche Verhalten gab es schon mit `new_window = "append"`. Das ist aber eine bewusste Einstellung; Stapel-Gruppen wirken auch bei der Standardeinstellung `create`.
- Fix: Auf Workspaces mit `tiling = false` nicht beitreten (eigener Container wie bisher), in `place_new` und `enforce_rules`. Dazu ein Satz in der Doku und ein Test.

### Niedrig

**P13-N1 – Erzwungener Beitritt in den fokussierten Stapel versteckt das Vordergrundfenster, ohne das neue zu aktivieren**
- Fundstelle: `crates/core/src/wm/events.rs:737-756` (`c.push(w)` ohne `request_focus`); Doku `docs/configuration.md:648-653`, Commit `aa4dadd` („puts it on top of the stack without moving the focus“).
- **BESTÄTIGT** (`p13_bug_enforced_join_into_the_focused_stack_loses_the_foreground`):
  - Discord ist auf dem sichtbaren Workspace fokussiert. Telegrams Titel ändert sich, eine Regel mit `enforce = "always"` bringt es in Discords Stapel.
  - Telegram liegt nun oben, der Baum-Fokus ist Telegram, Discord wird versteckt.
  - Tessera fordert keinen Fokus an; das Vordergrundfenster des Testgerüsts ist danach `None`.
  - Unter Windows aktiviert das System dann irgendein anderes Fenster, und Tessera folgt diesem (`on_focused`).
- „Ohne Fokuswechsel“ trifft damit nur zu, wenn der Gruppenstapel nicht der fokussierte Container ist. Der Fall ist selten (`enforce = "always"` + Titelwechsel + Gruppenstapel im Fokus), das Ergebnis aber zufällig.
- Fix: Wenn das bisher vordere Fenster des beigetretenen Containers das fokussierte war, `request_focus(Some(w))`; sonst nicht beitreten, sondern hinter dem vorderen Fenster einfügen (`Container::insert`). Danach die Doku angleichen.

**P13-N2 – Gruppennamen ignorieren Groß-/Kleinschreibung nur für ASCII**
- Fundstelle: `crates/core/src/wm/stack_groups.rs:27`, `crates/settings/src/rules.rs:416`, `crates/settings/src/ui/rules_page.rs:600` (`eq_ignore_ascii_case`); Doku `docs/configuration.md:663`.
- **BESTÄTIGT** (`p13_bug_group_names_ignore_case_only_for_ascii`): `"ärzte"` und `"ÄRZTE"` sind verschiedene Gruppen; die Doku sagt allgemein „Group names ignore case“.
- Workspace-Namen verhalten sich ebenso (`model.rs:588`), das ist also projektweit konsistent.
- Fix: Doku präzisieren („ASCII letters“) oder Unicode-Faltung (`to_lowercase`) an allen drei Stellen.

**P13-N3 – Testlücken**
- `crates/core/src/wm/tests_stack.rs:330-380`:
  - Das Orakel prüft nur, ob das Fenster in *einem* Container mit Gruppenmitgliedern liegt. Nicht geprüft: oben im Stapel, Wahl des zuletzt fokussierten Stapels, kein Umstapeln durch andere Schritte. Ein Fehler, der den falschen der Gruppenstapel wählt oder hinten einfügt, fiele nur in den Szenarien auf.
  - `StackOp` lässt native Maximierung/Wiederherstellung, Desktop-Rundreisen (Parken), verzögerte Echos (`Delay`, `TimeJump`) und `SpawnBatched` aus.
- Die Daemon-Simulation (`crates/daemon/src/manager/sim.rs:1589-1620`) hat keine Regel mit `stack`. Der Beitritt über den echten Executor (Hide/Show, Unmaximize, Stackbar) ist damit nur im Kern getestet.
- `the_rule_editor_with_a_stack_group_renders` prüft nur das Rendern, nicht Tippen, Leeren (Schlüssel entfernt), Auswahl aus „Groups in use“ und Undo.
- Fix: Meine Property-Variante `p13_random_stack_sessions_ext_*` (Orakel „oben“ und „kein Umstapeln“, native Maximierung, Rundreisen) übernehmen; eine Variante der Daemon-Simulation mit zwei Gruppen; ein Interaktionstest der Seite.

**P13-N4 – Doku: welche Wege als „Platzieren“ zählen**
- Fundstelle: `docs/configuration.md:648-668`.
- **BESTÄTIGT** (`p13_app_hide_and_show_restacks`): Im Modus `hide` gibt Tessera ein Fenster frei, das seine Anwendung versteckt (Schließen in den Tray). Zeigt die Anwendung es wieder, verwaltet Tessera es neu, und es tritt dem Gruppenstapel wieder bei, auch wenn der Nutzer es vorher herausgenommen hatte. Das folgt aus „when it starts managing the window“, ist für Nutzer aber nicht offensichtlich: Discord geht typischerweise in den Tray.
- Nicht erwähnt sind auch: Wiederherstellen aus der Minimierung, Rückkehr von einem anderen virtuellen Desktop und `toggle-float` zurück stapeln **nicht**; Workspaces ohne Kachelung (P13-M1).
- Fix: Eine kurze Liste „stacks: …; does not stack: …“ im Abschnitt *Stack groups*.

## Nur unter echtem Windows prüfbar
- Ob beim Beitritt das versteckte ältere Fenster (Hide oder Minimize) ohne sichtbares Flackern verschwindet und die Stackbar sofort erscheint.
- Ob Discord, Telegram und ähnliche Electron-/Qt-Anwendungen beim Start mehrere Top-Level-Fenster zeigen (Splash, Updater), die die Regel nach `exe` ebenfalls treffen und einen ersten, kurzlebigen „Gruppenstapel“ bilden. Dann tritt das Hauptfenster einem Splash-Fenster bei und landet nach dessen Schließen im richtigen, aber eventuell anderen Container als erwartet.
- Ob ein Vollbild-Fenster (Video in Discord) beim Beitritt eines anderen Gruppenfensters sauber in den Hintergrund geht. Der Kern behandelt es konsistent (`p13_join_a_stack_whose_front_window_is_fullscreen`), das echte Verhalten exklusiver Vollbild-Anwendungen ist ungeprüft.
- P13-N1: welches Fenster Windows nach dem Verstecken des Vordergrundfensters tatsächlich aktiviert.
- Die Einstellungsseite: Bedienung des Felds, der Auswahl und von Undo/Speichern in der echten Oberfläche.

## Priorisierte Fix-Liste
1. **P13-M1:** Auf Workspaces ohne Kachelung nicht beitreten; Test und Doku-Satz.
2. **P13-N1:** Beim erzwungenen Beitritt den Fokus folgen lassen oder hinter dem vorderen Fenster einfügen; Doku angleichen.
3. **P13-N4:** Doku: Liste der Wege, die stapeln bzw. nicht stapeln (App-Hide/Show im Modus `hide`).
4. **P13-N3:** Meine Property-Variante übernehmen, Daemon-Simulation mit Gruppen, Interaktionstest der Einstellungsseite.
5. **P13-N2:** Doku „ASCII“ oder Unicode-Faltung.

## Begründung der Note
Die Funktion ist schlank, an der richtigen Stelle gebaut und erfüllt alle Vorgaben. Die Gruppe ist
nur ein Attribut des Regel-Ergebnisses; deshalb tragen Sitzung, Blueprints, Parken und Neustart sie
ohne eigene Pfade mit. Das bestätigen meine Szenarien in allen Layouts, mit Monocle, Scrolling,
nativ maximierten und Vollbild-Fenstern sowie zwei Millionen Property-Fälle des Kerns ohne Fehler. Die
Entscheidungen des Umsetzers sind sinnvoll und dokumentiert, das Orakel des Projekts ist
unabhängig, wenn auch schmal.

Gegen eine höhere Note stehen P13-M1 (Workspaces ohne Kachelung verstecken Gruppenfenster ohne
Stackbar, im Standardmodus auch ohne Taskleisten-Knopf) sowie vier niedrige Befunde zu Fokus,
Doku und Tests. Rechnerisch ergibt sich **8.725 ≈ 8.7**. Die Phase ist bestanden; P13-M1 sollte
vor dem Release behoben werden.

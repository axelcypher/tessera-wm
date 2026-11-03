# Review Phase 3 – Windows-Daemon (Versuch 5, Nachprüfung)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird der Daemon-Teil von `ee8907f` („Close the low findings of phases 1, 3, 8 and 10“) auf
`dev` (Stand `9ae6702`): P3v4-N1 und die Vermutung aus `phase-3-attempt-4.md` zu
`unmaximize_now` bei minimiert versteckten, nativ maximierten Fenstern, dazu die Daemon-Seite von
RV6-1 (Phase 1): die neue Trait-Methode `Platform::release_hidden`, ihr Spiegel in der Simulation
und das zurückgestellte Entmaximieren in `show`/`restore`. Die Kernlogik und das Testgerüst des
Kerns prüft der Bericht zu Phase 1, Versuch 7. Kriterien, Gewichte und Format sind die der
Versuche 3 und 4. Am Produktcode habe ich nichts geändert.

Ergebnis:
- **RV6-1 ist auf der Daemon-Seite richtig umgesetzt.** Gibt der Kern ein verstecktes Fenster frei,
  ohne dass Tessera es gezeigt hat, ruft der Manager `release_hidden` statt `release_window`
  (`manager.rs:964`). Die Plattform führt ein zurückgestelltes Entmaximieren dann aus, wenn das
  Fenster sichtbar ist, und vergisst es sonst (`win/platform.rs:798-806`). Die Simulation spiegelt
  das genau (`sim.rs:1518-1524`). In beiden Hiding-Modi grün: der Nutzer holt das Fenster aus der
  Taskleiste, die Anwendung zeigt es selbst.
- **Die Vermutung zu `unmaximize_now` war berechtigt und ist behoben.** Mit `restoring = true`
  (hinter dem eigenen Restore eines minimiert versteckten Fensters, `:333`, `:308`, `:426`) geht
  kein `RestoreToNormal` mehr an den Style-Worker, der nach dem Restore nichts mehr bewirken
  konnte, sondern ein zweites `SW_SHOWNOACTIVATE` in dieselbe Warteschlange des Fensters
  (`:388-412`). Die Reihenfolge ist damit garantiert. Ein zurückgestelltes Restore verwirft ein
  zurückgestelltes Entmaximieren nicht mehr (`:303-311`), und `restore()` führt es mit aus
  (`:415-428`).
- **P3v4-N1 ist behoben.** `kept_at_a_frame` (`manager.rs:1016-1023`) zählt nur Fenster in
  Kacheln eines Arbeitsbereichs **mit** Kachelung als „an einem Rahmen gehalten“; Fenster eines
  Arbeitsbereichs ohne Kachelung bekommen `moved_elsewhere` (`:1110`). Beide Bug-Tests aus Versuch
  4 sind grün, ihre Zusicherungen unverändert.
- Die Simulation `random_desktop_sessions_{hide,minimize}` ist mit je **12 000 Fällen** grün
  (Release, 1 268 s). Meine vier zusätzlichen Simulationstests sind grün.

Neu ist **ein niedriger Befund** (P3v5-N1): Die gewählte Lösung macht das Fenster beim Zeigen kurz
maximiert sichtbar; es gibt eine bessere für den häufigen Fall.

Rechnerisch **8.83 ≈ 8.8**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.9 | Alle drei Punkte an der richtigen Stelle behoben: `release_hidden` schließt den Weg „sichtbar ohne Tesseras Show“, `restoring` ersetzt eine Annahme über die Reihenfolge zweier Threads durch die Reihenfolge einer Warteschlange, `kept_at_a_frame` trifft genau die Fenster, die der Kern hält. Simulation 2 × 12 000 Fälle und alle Tests grün. Abzug: P3v5-N1 (kurz sichtbar maximiert, kosmetisch). |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.8 | Arbeitsbereiche ohne Kachelung verhalten sich beim Wiederherstellen jetzt wie Floating-Fenster. Weiter fehlt der Hiding-Modus Cloak (dokumentiert). |
| Testqualität & Abdeckung | 15 % | 8.7 | Reviewer-Tests übernommen (`tests_p3v4.rs`), zwei neue Simulationstests für `release_hidden` und das Zeigen durch Tessera; der Spiegel der Simulation folgt jeder Änderung. Lücken: Das Geometrie-Orakel der Property-Tests prüft Fenster ohne Kachelung weiterhin nicht (P3v4-N1 fände es nicht von selbst); `Effect::Unmaximize` für versteckte Fenster kommt in der Simulation nur über eingespeiste Effekte vor; weiterhin kein Integrationstest des echten Executors (R3-7). |
| Performance / geringe Last | 10 % | 8.9 | `release_hidden` kostet ein `IsWindowVisible` je freigegebenem Fenster, `kept_at_a_frame` zwei Indexzugriffe je `LocationChanged`. Vernachlässigbar. |
| Codequalität | 10 % | 8.7 | `release_hidden` als Trait-Methode mit Default ist sauber, der Parameter `restoring` ist dokumentiert, die drei Aufrufer begründen ihren Wert. Abzüge wie zuvor: Der Executor-Zustand liegt in vielen Maps (`hidden`, `deferred`, `deferred_restore`, `deferred_unmaximize`, `restoring`, `targets` …); `release_window` räumt nach `unmaximize_now` sofort `targets` und den Plan des Movers ab, die Korrekturzüge dieses Entmaximierens entfallen (Folge gering, der Kern positioniert neu). |
| Dokumentation | 10 % | 8.9 | Trait-Doku (`platform.rs:140-148`, `:160-164`), `daemon.md:97-99` (Arbeitsbereich ohne Kachelung) und CHANGELOG beschreiben die Änderungen genau. Dass das Fenster beim Zeigen kurz maximiert erscheinen kann, steht nirgends. |

Rechnung: 0.35·8.9 + 0.20·8.8 + 0.15·8.7 + 0.10·8.9 + 0.10·8.7 + 0.10·8.9
= 3.115 + 1.760 + 1.305 + 0.890 + 0.870 + 0.890 = **8.83 ≈ 8.8**

## Status der Befunde aus Versuch 4
| Befund | Status | Beleg |
|---|---|---|
| **P3v4-N1** (Niedrig): Fenster eines Arbeitsbereichs ohne Kachelung springen beim Wiederherstellen zurück | **behoben** | `manager.rs:1016-1023` (`kept_at_a_frame`), `:1110`; Tests `tests_p3v4::review_p3v4_window_of_a_workspace_without_tiling_stays_where_it_was_moved_after_a_restore` und `…_whose_tiling_was_switched_off_stays_where_it_was_moved` (vorher `_bug`, rot; jetzt grün, Zusicherungen unverändert); `daemon.md:97-99`. |
| Vermutung `unmaximize_now` prüft zu früh, ob das Fenster noch minimiert ist | **bestätigt und behoben** | `win/platform.rs:333` (`restoring` beim Zeigen eines minimiert versteckten Fensters), `:388-412`; Simulationstest `tests_p3v4::review_p3v4_minimize_hidden_maximized_window_leaves_the_maximization_when_tessera_shows_it` (war ohne Fix rot laut Umsetzer); mein `ok_minimize_hidden_maximized_window_shown_by_tessera_ends_normal` (Zustände nach jedem Auftrag: maximiert, dann normal). |
| R3-4 Wettlauf Mover-Thread / neue Position | **unverändert offen** (dokumentiert) | — |
| R3-7 Kein Integrationstest des echten Executors | **offen** | — |

## Daemon-Seite von RV6-1
- **Wann `release_hidden` läuft:** am Ende von `apply_effects` für jedes Fenster der
  Wiederherstellungsliste, das der Kern nicht mehr versteckt hält und das nicht auf einem anderen
  virtuellen Desktop geparkt ist (`manager.rs:938-975`). Das sind Fenster, die der Nutzer
  wiederhergestellt oder die Anwendung gezeigt oder versteckt hat, oder die der Kern aufgegeben
  hat. In allen diesen Fällen ist der Zustand des Fensters zu diesem Zeitpunkt schon beobachtbar
  (das Ereignis kam vom Fenster), `is_visible` entscheidet also richtig.
- **Sichtbar, aber noch minimiert** (der Kern gibt ein minimiertes Fenster frei):
  `unmaximize_now(…, false)` sieht `IsIconic` und schickt `RestoreToNormal` an den Style-Worker;
  das Fenster bleibt minimiert und kehrt später normal zurück. Richtig.
- **Unsichtbar** (die Anwendung hat es versteckt): Das Entmaximieren wird verworfen. Kommt das
  Fenster später zurück, ist es vom Kern entweder aufgegeben (`detach` entfernt den Wächter,
  `core/src/wm/mod.rs:1071`) oder wird beim Zeigen neu bewertet. Mein Test
  `ok_minimize_hidden_maximized_window_hidden_and_shown_by_its_application` (AppHide, 5 s,
  AppShow bzw. AppReveal) läuft mit allen Orakeln grün: Mit AppShow kommt das Fenster normal und
  gekachelt zurück, mit AppReveal minimiert und mit dem Marker.
- **Reihenfolge mit Positionen desselben Durchlaufs:** `position` für ein noch als versteckt
  geführtes Fenster legt das Ziel in `targets` und stellt die Bewegung zurück; `release_hidden`
  entmaximiert und bewegt zu `targets`, danach verwirft `release_window` die zurückgestellte
  Bewegung. Das Ziel kommt also an. Die Simulation prüft das mit ihrem Geometrie-Orakel.

## Ausgeführte Prüfungen
- **Basis:** Worktree mit `git reset --hard dev` auf `9ae6702`. Gelesen: `git show ee8907f` für
  `platform.rs`, `win/platform.rs`, `manager.rs`, `manager/sim.rs`, `tests_p3v4.rs`, Doku; dazu
  `win/worker.rs` (`restore_to_normal`), `win/info.rs` (`IsZoomed` als `maximized`).
- **Tests (Worktree):**
  - `cargo +1.97.0 test -p tessera-daemon --locked` (Debug) → Lib 216 bestanden, 2 ignoriert;
    Integrationstests 11 + 6 + 10 + 9 + 7 (1 ignoriert) bestanden.
  - `PROPTEST_CASES=12000 … tessera_daemon-….exe random_desktop_sessions` (Release) → beide
    bestanden, 1 268 s; keine Datei in `proptest-regressions/`.
- **Eigene Tests** `review-tests/phase-3-attempt-5.rs`, ausgeführt in einer Kopie des Workspace
  außerhalb des Repositorys (als `manager/review_p3v5.rs` in `sim.rs` eingehängt), mit allen
  Orakeln der Simulation:
  - `ok_hide_hidden_maximized_window_shown_by_its_application_leaves_the_maximization` (grün);
  - `ok_deferred_restore_and_deferred_unmaximize_both_run_at_the_show` (grün, beide Modi);
  - `ok_minimize_hidden_maximized_window_hidden_and_shown_by_its_application` (grün, siehe oben);
  - `ok_minimize_hidden_maximized_window_shown_by_tessera_ends_normal` (grün; Zustände nach jedem
    Auftrag des Fensters: `(minimiert, maximiert)` = `(false, true)`, `(false, false)`, …).
  Im selben Lauf alle 28 Tests mit `review_p3` im Namen grün.
- **Clippy/Format:** `cargo +1.97.0 clippy -p tessera-core -p tessera-daemon -p tessera-config
  --all-targets --locked -- -D warnings` (Ziel `x86_64-pc-windows-msvc`) sauber;
  `cargo fmt --all -- --check` sauber.
- Keine Tessera-Programme gestartet, keine Fenster-Nachrichten an fremde Fenster.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P3v5-N1 – Ein minimiert verstecktes Fenster mit zurückgestelltem Entmaximieren erscheint beim Zeigen kurz maximiert**
- Fundstelle: `crates/daemon/src/win/platform.rs:375-382` (`unmaximize` stellt für jedes
  versteckte Fenster zurück), `:388-412` (`unmaximize_now(…, true)`: zweites `SW_SHOWNOACTIVATE`
  hinter dem Restore).
- Ablauf: Das erste `SW_SHOWNOACTIVATE` stellt das Fenster aus der Minimierung wieder her, und weil
  seine Platzierung `WPF_RESTORETOMAXIMIZED` trägt, **maximiert**; erst das zweite stellt es
  normal her, dann folgt die Bewegung in die Kachel. Mit Fensteranimationen sieht der Nutzer zwei
  Animationen und kurz ein bildschirmfüllendes Fenster. Die Simulation zeigt den Zwischenzustand
  (`(false, true)` nach dem ersten Auftrag). Dasselbe gilt für das Zurückholen aus der Taskleiste
  (RV6-1): Windows stellt maximiert her, `release_hidden` entmaximiert danach.
- Bewertung: Korrekt und für den seltenen Pfad (Marker verloren, während das Fenster versteckt
  war) akzeptabel; die Lösung verlässt sich nur noch auf die Reihenfolge einer Warteschlange.
- Bessere Lösung für den häufigen Fall: Ist das Fenster mit Minimize versteckt und schon
  minimiert (`IsIconic`), in `unmaximize` **sofort** `RestoreToNormal` an den Style-Worker
  schicken statt zurückzustellen. Das ändert nur die Platzierung, zeigt das Fenster nicht (so
  verfährt `unmaximize_now` schon mit vom Nutzer minimierten Fenstern) und hat genug Vorlauf vor
  jedem späteren Zeigen; das Fenster kommt dann beim Zeigen durch Tessera und beim Zurückholen aus
  der Taskleiste direkt in normaler Größe. Den heutigen Weg (`restoring`) nur behalten, wenn das
  Minimieren noch nicht gelaufen ist oder der Worker (hängende Anwendung) den Auftrag nicht
  ausgeführt hat; dafür einen Merker statt `deferred_unmaximize` führen, damit `release_hidden`
  weiter greift.

### Hinweis ohne Befund
- Die Korrekturzüge des Movers aus `unmaximize_now` entfallen bei `release_hidden`, weil
  `release_window` danach `MoveCmd::Cancel` schickt (`win/platform.rs:785-796`). Für ein Fenster mit
  unbekannten Rändern landet es dann einige Pixel neben dem Ziel, bis der Kern es neu positioniert.

## Was nur unter echtem Windows prüfbar ist
- Ob zwei `ShowWindowAsync(SW_SHOWNOACTIVATE)` hintereinander bei allen Anwendungen erst
  maximiert und dann normal herstellen (Anwendungen, die `WM_SYSCOMMAND`/`WM_WINDOWPOSCHANGING`
  selbst behandeln), und wie sichtbar der Zwischenzustand ist (P3v5-N1).
- `moved_elsewhere` mit Aero Snap auf Arbeitsbereichen ohne Kachelung.
- R3-5 an echten Tasten; der Executor insgesamt (R3-7).

## Begründung der Note
Der Commit schließt P3v4-N1 und die Vermutung aus Versuch 4 an der Ursache und setzt die
Daemon-Seite von RV6-1 sauber und gespiegelt in der Simulation um; die Simulation ist mit 2 × 12 000
Fällen grün, meine zusätzlichen Pfade ebenfalls. Gegen eine höhere Note stehen der kosmetische
Zwischenzustand P3v5-N1, für den es eine einfachere Lösung gibt, und die unverändert fehlende
Prüfung des echten Executors.

Rechnerisch **8.83 ≈ 8.8**, über der Schwelle von 8.5. **BESTANDEN.**

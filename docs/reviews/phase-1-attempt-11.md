# Review Phase 1 – tessera-core (Versuch 11, Nachprüfung)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird der Kernteil von `f5be433`, auf `dev` zusammengeführt (Stand `c863fe7`). Den Anlass
hat der Nutzer gemeldet: Beim Ziehen eines Tabs in VS Code flackert der Code-Stapel und springt
zwischen Kacheln. Seine Regel lautet `exe = "Code.exe"`, `action = "tile"`, `stack = "Code"`,
`workspace = "Code"` (Layout `scrolling`). Mitgeprüft wird `80c288f` (P1v10-N1), das seit
Versuch 10 dazugekommen ist. Die Daemon-Seite bewertet `phase-3-attempt-10.md`, die
Community-Regeln `phase-8-attempt-9.md`. Kriterien, Gewichte und Format sind die der Versuche 5
bis 10. Am Produktcode habe ich nichts geändert.

Die Änderung:
- **Nur noch `manage` erzwingt.** `RuleOutcome::forced` wird nur noch von `manage` gesetzt
  (`rules.rs:1366`). `tile` entscheidet wie `float` nur über das Wie. Es kachelt aber weiter
  Dialoge und nicht größenveränderbare Fenster, die die Heuristik schweben ließe
  (`rules.rs:1724-1731`).
- **Nie verwaltet, auch nicht mit `manage`:** `WS_EX_TRANSPARENT` (`WindowFlags::transparent`),
  die Klasse `SysDragImage` und Fenster unter 8 px Breite oder Höhe. Ein unbekanntes Rechteck
  (alles 0) zählt nicht als zu klein (`rules.rs:1679-1692`).
- **Schutz gegen Flackern:** `managed_at` merkt sich, wann Tessera ein Fenster übernommen hat.
  Verschwindet es innerhalb von `SHORT_LIVED_MS = 1500` ms, gibt `detach` dem Fenster, das zuvor
  vorn im Stapel lag, die vordere Stelle zurück. Auch der Fokus des Containers geht zurück
  (`wm/mod.rs:891-923`).

Ergebnis:
- **Die Ursache ist richtig behoben.** Das Ziehbild der Shell (`SysDragImage`) ist geschichtet,
  lässt Klicks durch, ist ein Tool-Fenster ohne Titel und liegt immer oben. Die Heuristik lehnt es
  ab. Nur das erzwingende `tile` zog es in den Stapel. Jetzt schützen drei Dinge unabhängig
  voneinander: `tile` erzwingt nicht mehr, die Klasse wird nie verwaltet, `WS_EX_TRANSPARENT` wird
  nie verwaltet. Der Test des Nutzerfalls (`tests_drag.rs`, 20 Ziehbilder) ist grün.
- **Die neue Bedeutung von `tile` passt zu `float`** (Versuch 10) und zu komorebi: Dort erzwingen
  nur `manage_rules`. Die Migration erzeugt kein `tile`, die Community-Datei auch nicht.
  `float_override` bleibt unverändert, denn es fragt nur, ob eine Aktion gesetzt ist.
- **Der Schutz gegen Flackern stört keine legitimen Fälle,** die ich gefunden habe. Ein kurz
  sichtbarer Dialog schwebt und ist nicht betroffen (der Zweig `Floating` blieb unverändert). Ein
  gekachelter Dialog oder ein Fenster, das der Nutzer sofort wieder schließt, gibt den Fokus an
  das Fenster zurück, das ihn vorher hatte. Das tat Windows ohnehin, und meine vier Varianten
  (vorderes Fenster × Ort des Fokus) bleiben unverändert. Ein Fenster, das binnen 1,5 s auf einen
  anderen Arbeitsbereich verschoben oder minimiert wird, gibt dem alten Arbeitsbereich den
  vorigen Fokus zurück. Das ist eher besser als die Nachbarregel. Einzige Lücke: Ein zuvor
  fokussiertes *schwebendes* Fenster bekommt den Fokus nicht zurück (P1v11-N2). Das war vorher
  genauso, das CHANGELOG verspricht es aber.
- **Die 8-px-Grenze schließt keine echten Fenster aus:**
  - Minimierte Fenster scheitern schon vorher an „minimized“.
  - Bei `adopt` nach einem Neustart wird ein mit Minimieren verstecktes Fenster mit seinem
    Iconic-Rechteck (160 × 28) geprüft, das ist groß genug.
  - Ein unbekanntes Rechteck (`Rect::default()`) ist ausgenommen.
  - Ein Fenster, das mit 0 × 0 gezeigt und erst danach vergrößert wird, wird verwaltet, sobald
    es aktiviert wird oder einen neuen Titel bekommt (`try_manage` in `on_focused` und
    `on_title_changed`).
  - Meine Tests dazu sind grün.
- **P1v10-N1 ist behoben** (`80c288f`): Jede passende `manage`-Regel jeder Schicht erzwingt, in
  beliebiger Reihenfolge.
- **Alle 14 Property-Läufe mit je 200 000 Fällen sind grün,** dazu `layered_rules_with_coverage`
  mit 20 000 Fällen.
- **Zwei neue Befunde, beide Niedrig:** P1v11-N1 (Doku und Fehlermeldung zur Änderung an `tile`
  unvollständig), P1v11-N2 (siehe oben).

Rechnerisch **8.83 ≈ 8.8**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.8 | Ursache des Flackerns an drei Stellen unabhängig behoben. Die Ausschlüsse liegen nach den Prüfungen „minimized“/„not visible“, unbekannte Rechtecke sind ausgenommen. Der Schutz gegen Flackern greift nur bei `Tiled` und nur 1,5 s. 14 × 200 000 Property-Fälle grün. Abzug: P1v11-N2. |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.9 | `tile`/`float` legen jetzt beide nur das Wie fest, `manage` erzwingt, wie bei komorebi (`manage_rules`). Ziehbilder und Overlays mit Klick-Durchlass lässt komorebi über seine Stilprüfung ebenfalls aus. |
| Testqualität & Abdeckung | 15 % | 8.8 | `tests_drag.rs` prüft den Fall des Nutzers mit 20 Ziehbildern, 20 kurzlebige Fenster und die Ausschlüsse auch bei Zwang. Grenzen 7/8 px in `rules.rs`. Lücken: Keine Tests für ein zuvor fokussiertes schwebendes Fenster (N2), für ein 0 × 0 gezeigtes Fenster und für `tile` auf einem geschichteten Fenster. Meine Tests decken das ab. |
| Performance / geringe Last | 10 % | 9.0 | Ein Eintrag je verwaltetem Fenster in `managed_at`. Die Fokus-Historie (64 Einträge) wird nur bei kurzlebigen Fenstern kopiert. |
| Codequalität | 10 % | 8.9 | Klar kommentiert, Konstanten benannt. `detach` ist im Zweig `Tiled` dicht geschrieben (drei Bedingungen über `before`/`previous`/`same_stack`). Zwei seltene Wege entfernen ein Fenster ohne `forget` (keine Monitore, `events.rs:531`, `:671`) und lassen den Eintrag in `managed_at` liegen. Folgenlos. |
| Dokumentation | 10 % | 8.6 | Aktionstabelle, Absatz zu „nie verwaltet“, Schema und CHANGELOG sind aktualisiert. Abzug: P1v11-N1. Das CHANGELOG nennt nicht alle Fensterarten, die `tile` nicht mehr nimmt. Fehlermeldung und Befehlsreferenz von `manage` nennen die neuen Ausnahmen nicht. |

Rechnung: 0.35·8.8 + 0.20·8.9 + 0.15·8.8 + 0.10·9.0 + 0.10·8.9 + 0.10·8.6
= 3.080 + 1.780 + 1.320 + 0.900 + 0.890 + 0.860 = **8.83 ≈ 8.8**

## Status der Befunde aus Versuch 10
| ID | Status | Nachweis |
|---|---|---|
| P1v10-N1 (Niedrig) | **behoben** (`80c288f`) | `RuleOutcome::forced` sammelt über alle passenden Regeln aller Schichten (`rules.rs:1366`). `classify` erzwingt, wenn `forced` gilt (`:1698`). `float`/`geometry`/`sticky` legen nur das Schweben fest. Meine roten Tests aus Versuch 10 sind als `rules_tests_p8v8.rs` übernommen und grün (`p8v8_manage_and_a_float_rule_float_the_window_in_either_order`). |
| `check_invariants` nur in Tests | **unverändert** | nicht Gegenstand. |

## Besonders geprüft

### Wirkung auf bestehende Konfigurationen
- **`tile` auf ein Fenster, das die Heuristik ablehnt,** wirkt nicht mehr. Abhilfe ist
  `manage`. Betroffen sind:
  - Tool-Fenster, Popups ohne Rahmen und Fenster ohne Titel;
  - Fenster mit Besitzer, also auch die Dateidialoge einer Anwendung, die ein `exe`-weites
    `tile` bisher in die Kachel oder den Stapel zog;
  - Fenster mit `WS_EX_NOACTIVATE`;
  - geschichtete Fenster ohne die Option `layered` (`p1v11_ok_tile_no_longer_takes_a_layered_window`).

  Für die Regel des Nutzers ist das gewollt: Dateidialoge von VS Code landen nicht mehr im
  Stapel „Code“. Das CHANGELOG nennt nur die ersten drei Fälle (P1v11-N1).
- **`tile` + Community-`manage`:** Das Fenster wird weiter erzwungen und gekachelt
  (`rules_tests_p8v8.rs:133-136`).
- **`tile` + `geometry`:** `tesserac check` warnt weiter, unverändert.
- **Sitzungsdatei:** `WindowFlags` hat `#[serde(default)]`, das neue Feld `transparent` bricht
  also keine alte Datei.
- **Migration:** komorebi kennt kein `tile`. `manage_rules` → `manage`,
  `floating_applications` → `float` und `applications.json` → `manage`/`float`/`ignore` sind
  unverändert. Die Migration ist nicht betroffen.

### Schutz gegen Flackern (`SHORT_LIVED_MS`)
- **Wirkt nur beim Lösen gekachelter Fenster,** schwebende, Sticky- und Scratchpad-Fenster sind
  ausgenommen.
- **Wirkt bei jedem `detach`:**
  - Zerstören, Verstecken durch die Anwendung, Parken;
  - Minimieren durch den Nutzer;
  - `detach_for_move` (Befehle `move-to-workspace`, `toggle-float`, `send-to-scratchpad`,
    erzwungene Regeln).

  In allen Fällen geht der Fokus des *verlassenen* Arbeitsbereichs an das zuletzt fokussierte
  Fenster dort, statt an den Nachbarn. Für ein Fenster, das binnen 1,5 s verschwindet, ist das
  das erwartete Verhalten. Bei `toggle-float` bekommt das Fenster danach `focused_floating` und
  bleibt fokussiert.
- **Neustart:** `adopt` setzt kein `managed_at`. Nach einem Neustart übernommene Fenster sind
  also nie „kurzlebig“.
- **Geprüfte Varianten** (`p1v11_ok_short_lived_windows_keep_front_and_focus_in_all_variants`):
  vorn im Stapel das erste oder das zweite Fenster, Fokus im Stapel oder im anderen Container,
  je fünf kurzlebige Fenster. Anordnung und Fokus bleiben gleich.
- **Lücke** (P1v11-N2): Hatte vorher ein schwebendes Fenster den Fokus, geht er an ein
  gekacheltes.

### Die 8-px-Grenze und unbekannte Rechtecke
- **Woher das Rechteck kommt:** `frame_rect` liefert `DWMWA_EXTENDED_FRAME_BOUNDS`, sonst
  `GetWindowRect`. Fehlt beides, gilt `Rect::default()`, und das ist ausgenommen.
- **Iconic-Rechteck** (−32000, 160 × 28): kein „too small“ (eigener Test).
- **Spät vergrößerte Fenster:** Ein mit 0 × 0 an (200, 200) gezeigtes Fenster wird zunächst
  abgelehnt und bei der nächsten Aktivierung verwaltet
  (`p1v11_ok_a_window_sized_after_showing_is_managed_on_its_next_activation`). Es bleibt ein
  Fall: Ein Fenster bekommt Fokus und Titel, solange es noch 0 × 0 ist, und wird erst danach
  vergrößert. Es bleibt dann bis zur nächsten Aktivierung unverwaltet. Das kommt praktisch nicht
  vor, denn mit `WS_VISIBLE` zeigt Windows ein Fenster erst nach `WM_CREATE`.

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `c863fe7`; Windows 11 (26200),
  `cargo +1.97.0`, 24 logische Kerne. Freier Platz auf F: vor den Builds 94 GB.
- **Diffs gelesen:**
  - `git show f5be433 80c288f`;
  - dazu `classify` (`rules.rs:1654-1739`), `detach`/`forget`/`try_manage` (`wm/mod.rs`),
    `on_focused`/`on_title_changed` (`events.rs:698-790`), `adopt`/`adopt_minimized`
    (`session.rs:300-385`), `cmd_manage` (`commands.rs:1231-1255`);
  - die Migration (`config/src/migrate`).
- **Lints:** `cargo +1.97.0 fmt --all -- --check` sauber;
  `cargo +1.97.0 clippy -p tessera-core -p tessera-daemon -p tessera-config --all-targets --locked -- -D warnings`
  sauber. Das Ziel `x86_64-pc-windows-gnu` ist nicht installiert, nicht geprüft.
- **Tests:** `cargo +1.97.0 test -p tessera-core -p tessera-config --release`: Kern 373
  bestanden, 1 ignoriert (`rv3_perf`); Config grün, das Schema ist aktuell.
- **Property-Tests** (Release, `PROPTEST_CASES=200000`, ein Prozess je Test, 17 parallel):
  - `random_sessions_hide` (107 s) und `_minimize` (109 s);
  - `rv3_random_sessions_ext_hide` (99 s) und `_minimize` (98 s);
  - `rv4_random_sessions_ext_hide` (83 s) und `_minimize` (86 s);
  - `rv4_random_sessions_delays_hide` (89 s) und `_minimize` (90 s);
  - `stack_group_random_sessions_hide` (173 s) und `_minimize` (179 s);
  - mit `RV4_DELAYS=1`: `rv4_random_sessions_ext_hide` (89 s), `_minimize` (91 s),
    `rv4_random_sessions_delays_hide` (91 s), `_minimize` (92 s).

  Alle 14 Läufe grün, also 2,8 Mio. Fälle. Dazu `layered_rules_with_coverage_follow_the_oracle`
  mit 20 000 Fällen grün (4,7 s).
- **Eigene Tests:** `review-tests/phase-1-attempt-11.rs`. Für den Lauf habe ich die Datei per
  `include!` am Ende von `crates/core/src/wm/tests.rs` eingebunden und danach wieder entfernt.
  - grün: `p1v11_ok_short_lived_windows_keep_front_and_focus_in_all_variants`,
    `p1v11_ok_a_window_closed_at_once_gives_the_focus_back`,
    `p1v11_ok_a_window_sized_after_showing_is_managed_on_its_next_activation`,
    `p1v11_ok_iconic_and_unknown_rectangles_are_not_too_small`,
    `p1v11_ok_tile_no_longer_takes_a_layered_window`;
  - rot: `p1v11_bug_short_lived_window_after_a_floating_window` (P1v11-N2) und
    `p1v11_bug_a_focused_floating_window_leaves_the_accent_on_the_stack` (P3v10-N1, siehe
    `phase-3-attempt-10.md`).
- **Nichts gestartet:** Es lief kein Tessera-Programm.
- **Aufräumen:** `tests.rs` zurückgesetzt, `cargo clean` am Ende.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P1v11-N1 – Die Änderung an `tile` und die neuen Ausnahmen sind nicht vollständig beschrieben**
- `CHANGELOG.md:346-352`:
  - Genannt werden nur „tool windows, popups, windows without a title“.
  - Es fehlen geschichtete Fenster ohne die Option `layered`, Fenster mit Besitzer (die
    Dateidialoge einer Anwendung, die ein `exe`-weites `tile` bisher kachelte) und Fenster mit
    `WS_EX_NOACTIVATE`.
  - Wer `tile` für ein geschichtetes Hauptfenster nutzte (Electron mit `transparent: true`),
    verliert es ohne Hinweis. Abhilfe ist `manage` oder die Option `layered`.
- `crates/core/src/wm/commands.rs:1253`: Der Befehl `manage` meldet bei einem Fenster mit
  Klick-Durchlass, einem Ziehbild oder einem Fenster unter 8 px weiter „cannot be managed
  (system or elevated window)“.
- `docs/commands.md:55` („Force the foreground window to be managed“) nennt die Ausnahmen
  nicht.
- Fix: die drei Fensterarten im CHANGELOG ergänzen. Die Meldung soll den Grund aus `classify`
  nennen. In der Befehlsreferenz auf den Absatz „never managed“ verweisen.

**P1v11-N2 – Ein kurzlebiges Fenster gibt den Fokus nicht an ein zuvor fokussiertes schwebendes Fenster zurück**
- Fundstelle: `crates/core/src/wm/mod.rs:897-923`. `previous` sucht in der Fokus-Historie nur
  Fenster mit Container (`container_index_of`), schwebende werden übersprungen.
- **BESTÄTIGT** (`p1v11_bug_short_lived_window_after_a_floating_window`):
  - Ausgangslage: `a` ist gekachelt, `f` schwebt und hat den Fokus.
  - Ein neues Fenster `d` wird gekachelt und nach wenigen Millisekunden geschlossen.
  - Der Fokus geht an `a`, nicht an `f`.
- Ohne die neue Behandlung (Fenster nach 5 s geschlossen) ist das Ergebnis dasselbe. Es ist
  also keine Regression.
- Das CHANGELOG verspricht aber „gives … the focus of its workspace back“ (`CHANGELOG.md:425-428`).
- Folge: Nach einem kurz aufblitzenden Fenster (z. B. aus einer `tile`-Regel) steht der Fokus
  auf einer Kachel statt auf dem schwebenden Fenster, an dem der Nutzer arbeitete.
- Fix: Die Historie auch für `ws.floating` auswerten und dann `focused_floating` setzen. Oder
  die Zusage im CHANGELOG auf „the stack“ beschränken.

## Nur unter echtem Windows prüfbar
- **Ziehbild:** dass VS Code (Electron) bei einem Tab-Zug wirklich ein Fenster der Klasse
  `SysDragImage` mit `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW` erzeugt und keine
  weiteren Hilfsfenster, die die Heuristik nimmt. Der Nutzer sollte den Zug nach dem Update noch
  einmal prüfen.
- **`WS_EX_TRANSPARENT` ohne `WS_EX_LAYERED`:** Ein solches Fenster lässt Klicks nicht
  zwingend durch, wird aber trotzdem nie verwaltet. Mir ist keine gängige Anwendung bekannt, deren
  Hauptfenster das Flag allein setzt.
- Unverändert aus Versuch 10: wie lange Meldungen im beschäftigten Daemon unterwegs sind.

## Begründung der Note
`f5be433` behebt die Meldung des Nutzers an der Ursache: Das Ziehbild wird nicht mehr in den
Stapel gezwungen, dreifach abgesichert. Die neue Bedeutung von `tile` ist folgerichtig nach der
Änderung an `float` in Versuch 10 und entspricht komorebi. Migration und Community-Regeln
erzeugen kein `tile`. Der Schutz gegen Flackern ist eng begrenzt (gekachelt, 1,5 s) und stört
keinen geprüften legitimen Fall. Die 8-px-Grenze trifft weder minimierte noch unbekannte
Rechtecke. P1v10-N1 ist behoben. 2,8 Mio. Property-Fälle sind grün. Abzüge gibt es für
unvollständige Hinweise zur Änderung an `tile` (N1) und für die Lücke bei schwebenden Fenstern
(N2).

Rechnerisch **8.83 ≈ 8.8**. **BESTANDEN.**

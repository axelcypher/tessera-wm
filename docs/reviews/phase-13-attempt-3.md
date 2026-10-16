# Review Phase 13 – Stapel-Gruppen in Fensterregeln (Versuch 3, Nachprüfung)
**Note: 9.1 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft werden die Korrekturen der Befunde aus `phase-13-attempt-2.md` in `ea1d40a`, auf `dev`
zusammengeführt (Stand `9b1a5aa`). Kriterien und Gewichte sind die der Versuche 1 und 2. Am
Produktcode habe ich nichts geändert.

Ergebnis:
- **P13v2-N1 ist behoben.** Ist das verschobene Fenster das fokussierte und der Ziel-Arbeitsbereich
  sichtbar, kommt es vorn in den Stapel und behält den Fokus (`crates/core/src/wm/events.rs:783`,
  `:801`, `:810-813`). Der übernommene Test prüft den Stapel und dass ein sichtbares Fenster im
  Vordergrund ist. Meine Tests zeigen, dass das auch mit nativer Maximierung auf beiden Seiten
  stimmt: Ist das vordere Fenster des Zielstapels maximiert, kommt Telegram davor, nicht maximiert,
  in Kachelgröße. Ist Telegram selbst maximiert, verlässt es die Maximierung auf dem Weg.
- **P13v2-N2 ist behoben** (Doku). `docs/configuration.md:657-662` sagt jetzt, dass Tessera dort
  nichts Neues stapelt und vorher gebildete Stapel ohne Stackbar bleiben, mit Ausweg
  (`toggle-tiling`, `unstack`). Das CHANGELOG sagt es ebenso.
- **P13v2-N3 ist erledigt.** Der Ausschluss in `tests_stack.rs` ist entfernt, weil der Kernfehler
  P1v8-N1 behoben ist.
  - Die beiden Stapel-Property-Tests sind mit je 300 000 Fällen grün.
  - Grün sind sie auch mit 300 000 Fällen je Modus, wenn ich die beiden neuen Mehrdeutigkeits-
    Markierungen des Gerüsts abschalte (siehe `phase-1-attempt-9.md`). Die Stapel-Tests hängen
    also nicht an diesen Ausnahmen.
- **Neu (Niedrig, nicht gruppenspezifisch):** Verschiebt eine erzwungene Regel das fokussierte
  Fenster auf einen Arbeitsbereich außer Sicht, fordert der Kern keinen Fokus an. Unter Windows
  aktiviert das System dann irgendein Fenster (P13v3-N1). Ohne Gruppe ist es genauso.

Rechnerisch **9.11 ≈ 9.1**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.1 | P13v2-N1 an der richtigen Stelle behoben: `in_view` wird vor dem Herauslösen bestimmt, der Fokus folgt mit `focus_location_of` und `request_focus`. Robust auch mit maximiertem vorderem oder eigenem Fenster (meine Tests). Stapel-Property-Tests 2 × 300 000 grün, mit und ohne die neuen Ausnahmen des Gerüsts. Abzug: P13v3-N1 (Fokus bleibt offen, wenn das fokussierte Fenster außer Sicht geht; ohne Gruppe gleich). |
| Erfüllung des Auftrags | 20 % | 9.3 | Unverändert erfüllt. Der Beitritt mit Fokus ist eine sinnvolle Ergänzung: Das Fenster, in dem man arbeitet, verschwindet nicht hinter einem anderen. |
| Testqualität & Abdeckung | 15 % | 9.1 | Ausschluss entfernt, Reviewer-Tests übernommen (`tests_p13v2.rs`), Neustarts nach verzögerten Echos laufen wieder mit. Kleiner Abzug: `p13v2_enforced_join_keeps_the_focused_window_in_front` prüft nur, dass *ein* sichtbares Fenster im Vordergrund ist, nicht dass es Telegram ist und `focused()` stimmt (`tests_p13v2.rs:93-97`; tatsächlich stimmt beides, siehe Ausgabe). |
| Konfiguration & Doku | 10 % | 9.0 | P13v2-N2 präzise. Abzug: Der Satz zur erzwungenen Regel („what you see and the focus do not change“, `docs/configuration.md:684-686`) beschreibt den Fall nicht, in dem das fokussierte Fenster selbst außer Sicht verschoben wird (P13v3-N1). |
| Einstellungsanwendung/Bedienung | 10 % | 9.0 | Unverändert (nicht Gegenstand). |
| Codequalität | 10 % | 9.0 | Kleine, lokale Änderung mit Kommentar. Die zwei Beitrittswege (`place_new` vorne mit Fokus, `enforce_rules` vorne nur mit Fokus und in Sicht) sind bewusst verschieden und kommentiert. |

Rechnung: 0.35·9.1 + 0.20·9.3 + 0.15·9.1 + 0.10·9.0 + 0.10·9.0 + 0.10·9.0
= 3.185 + 1.860 + 1.365 + 0.900 + 0.900 + 0.900 = **9.11 ≈ 9.1**

## Status der Befunde aus Versuch 2
| ID | Status | Beleg |
|---|---|---|
| P13v2-N1 (Niedrig) | **behoben** | `events.rs:783`, `:801`, `:810-813`; Test `p13v2_enforced_join_keeps_the_focused_window_in_front` (Ausgabe: Telegram sichtbar, Discord versteckt, `focused` und Vordergrund Telegram); meine `p13v3_ok_enforced_join_in_front_of_a_maximized_window`, `p13v3_ok_enforced_join_of_a_maximized_focused_window`. Doku `configuration.md:685-686`, CHANGELOG. |
| P13v2-N2 (Niedrig) | **behoben** (Doku) | `configuration.md:657-662`; CHANGELOG-Eintrag der Stapel-Gruppen; `p13v2_obs_a_group_stack_survives_toggle_tiling_without_a_stackbar` beschreibt das dokumentierte Verhalten. |
| P13v2-N3 (Niedrig) | **erledigt** | Der Ausschluss `StackOp::Restart if delayed` ist entfernt (`tests_stack.rs`), der Kernfehler P1v8-N1 behoben (`phase-1-attempt-9.md`). `stack_restart` nimmt jetzt die Liste des Executors (`exec_hidden`) und übernimmt freigegebene minimierte Fenster wie `Manager::start` (`carry_over_released_minimized`). |

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `9b1a5aa`; Windows 11, `cargo +1.97.0`, 24
  logische Kerne. Freier Platz auf F: vor den Builds 82 GB.
- **Diffs gelesen:** `git show ea1d40a` (Kern `events.rs`, Doku, CHANGELOG, `tests_stack.rs`,
  `tests_p13v2.rs`); dazu `transfer_focused` (`commands.rs:1261-1321`) zum Vergleich.
- **Lints:** `cargo +1.97.0 fmt --all -- --check` sauber;
  `cargo +1.97.0 clippy -p tessera-core -p tessera-daemon --all-targets --locked -- -D warnings`
  sauber.
- **Tests:** `tessera-core` (Release) 347 bestanden, 1 ignoriert (`rv3_perf`).
- **Property-Tests** (Release, `PROPTEST_CASES=300000`):
  `stack_group_random_sessions_hide` (227 s) und `_minimize` (237 s) grün; mit abgeschalteten
  Mehrdeutigkeits-Markierungen des Gerüsts (`REVIEW_NO_AMBIG`, `REVIEW_NO_AMBIG_MIN`, nur im
  Worktree) ebenfalls je 300 000 grün (181 s, 186 s).
- **Eigene Tests:** `review-tests/phase-13-attempt-3.rs`, für den Lauf per `include!` am Ende von
  `crates/core/src/wm/tests.rs` eingebunden und danach wieder entfernt:
  - grün: `p13v3_ok_enforced_join_in_front_of_a_maximized_window` (der Marker bleibt bei Discord,
    Telegram kommt in Kachelgröße 1000 × 772 unter die Stackbar),
    `p13v3_ok_enforced_join_of_a_maximized_focused_window`;
  - Beobachtung: `p13v3_obs_enforced_join_into_a_stack_out_of_view` und
    `p13v3_obs_enforced_move_out_of_view_without_a_group`; beide geben „focused None, foreground
    None“ aus, ohne `Focus`- oder `FocusDesktop`-Effekt (P13v3-N1).
- **Aufräumen:** `tests.rs` zurückgesetzt, `cargo clean` am Ende.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P13v3-N1 – Erzwungener Umzug des fokussierten Fensters außer Sicht lässt den Fokus offen**
- Fundstelle: `crates/core/src/wm/events.rs:783-813` (`enforce_rules`: ein Fokus wird nur für
  `in_view` angefordert); Doku `docs/configuration.md:684-686`.
- **BESTÄTIGT** (`p13v3_obs_enforced_join_into_a_stack_out_of_view`):
  - Discord liegt auf „side“ (Monitor B), dort ist aber ein anderer Arbeitsbereich sichtbar.
  - Telegram ist auf „main“ fokussiert und bekommt einen Anruf; die Regel mit
    `enforce = "always"` verschiebt es hinter Discord.
  - Telegram wird versteckt, es kommt kein `Focus` und kein `FocusDesktop`. Danach sind
    `focused()` und der Vordergrund des Gerüsts `None`.
  - Ohne Gruppe ist es genauso (`p13v3_obs_enforced_move_out_of_view_without_a_group`). Der Fall
    ist also älter als die Stapel-Gruppen und liegt im Kern.
- Unter Windows aktiviert das System dann ein beliebiges Fenster. Das ist dieselbe Folge wie bei
  P13-N1 und P13v2-N1, nur für das Ziel außer Sicht.
- `send-to-workspace` macht es richtig: Nach dem Verschieben ohne Folgen fordert es
  `request_focus(None, false)` an (`commands.rs:1317-1319`). Der Fokus geht dann an das nächste
  Fenster des Quell-Arbeitsbereichs oder an den Desktop.
- Die Doku sagt für die erzwungene Regel „what you see and the focus do not change“. Für das
  fokussierte Fenster stimmt das hier nicht: Es verschwindet vom Bildschirm.
- Fix: War `w` fokussiert und ist das Ziel nicht in Sicht, nach dem Verschieben
  `request_focus(None, false)` wie `transfer_focused`. Die Doku um diesen Fall ergänzen.

## Nur unter echtem Windows prüfbar
- P13v3-N1: welches Fenster Windows aktiviert, wenn das Vordergrundfenster ohne Fokus-Anforderung
  versteckt wird.
- Unverändert aus Versuch 2: das Verhalten von Discord und Telegram bei einem Anruf.

## Begründung der Note
`ea1d40a` schließt alle drei Befunde aus Versuch 2 vollständig. P13v2-N1 ist robust, auch mit
nativer Maximierung. Die Doku ist präzise, und der Testausschluss ist entfernt, weil der Kernfehler
dahinter behoben ist. Die Stapel-Property-Tests sind mit 2 × 300 000 Fällen grün, auch ohne die
neuen Ausnahmen des Gerüsts. Abzug gibt es nur für einen kleinen, älteren Fall ohne
Gruppenbezug: Ein erzwungener Umzug des fokussierten Fensters außer Sicht fordert keinen Fokus an
(P13v3-N1).

Rechnerisch **9.11 ≈ 9.1**. **BESTANDEN.**

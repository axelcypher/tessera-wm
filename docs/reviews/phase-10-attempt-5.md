# Review Phase 10 – Desktop-Icons (Versuch 5, Nachprüfung)
**Note: 9.1 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird der Phase-10-Teil von `ee8907f` („Close the low findings of phases 1, 3, 8 and 10“)
auf `dev` (Stand `9ae6702`): P10v4-N1 und der vermutete Rest von P10v3-N2 aus
`phase-10-attempt-4.md`. Geändert sind `crates/daemon/src/desktop_icons/activity.rs`
(`look`, `still_over_focused_desktop`), `crates/daemon/src/win/icons.rs` (`publish_view`), der
Doc-Kommentar von `Manager::observe_icons`, `docs/daemon.md` und CHANGELOG; die Reviewer-Tests aus
Versuch 4 sind als `desktop_icons/tests_p10a4.rs` übernommen. Kriterien, Gewichte und Format sind
die der Versuche 1 bis 4. Am Produktcode habe ich nichts geändert.

Ergebnis:
- **P10v4-N1 ist behoben.** `look` unterscheidet jetzt drei Fälle für Eingabe ohne Bewegung: zählt
  nicht (Fenster unter dem Cursor, Tasten eines Hotkeys, Desktop ohne Fokus), wird zurückgehalten
  (Modifikator gedrückt) oder zählt. Eingabe, die nicht zählt, verwirft das Zurückgehaltene
  (`activity.rs:147-163`); beim Ablauf ohne neue Eingabe werden Fokus und Cursor neu gelesen
  (`:134-140`, `still_over_focused_desktop` `:172-175`). Beide Bug-Tests aus Versuch 4 sind grün,
  ihre Zusicherungen unverändert (nur umbenannt), dazu ein neuer Test für den Ablauf ohne Eingabe.
- **Der Rest von P10v3-N2 ist behoben**, wie in Versuch 4 vorgeschlagen: Eine neue Ansicht wird erst
  veröffentlicht, wenn der Worker ihr einen Look gegeben hat (`win/icons.rs:160-166`,
  `publish_view` `:218-224`). Zwischen `Found` und dem ersten Look liest `current_look` nichts
  (`known == 0`, `:135`).
- Meine vier Randfall-Tests (`review-tests/phase-10-attempt-5.rs`) sind grün: Bewegung über dem
  Desktop zählt trotz gehaltenem Modifikator sofort; Loslassen des Modifikators nach Fokuswechsel
  zählt nie; Tippen mit gehaltener Umschalttaste zählt nach genau einer Sekunde einmal; die
  Win-Taste zählt nur, wenn der Desktop beim Look nach dem Loslassen noch den Fokus hat.

Keine neuen Befunde. Rechnerisch **9.065 ≈ 9.1**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.1 | Beide Reste an der Ursache behoben: zurückgehaltene Eingabe wird verworfen, sobald die folgende nicht zählt, und beim Ablauf erneut geprüft; eine neue Ansicht ist erst nach ihrem ersten Look lesbar. Kein Weg mehr, auf dem gehaltene Eingabe Sekunden später ohne Bezug zum Desktop gemeldet wird. Verbleibend nur ein Zeitfenster von Millisekunden (Look zwischen Loslassen der Win-Taste und Fokuswechsel zum Startmenü), das ich nur unter Windows bewerten kann. |
| Feature-Vollständigkeit | 20 % | 9.0 | Unverändert erfüllt; „Tessera's hotkeys do not count“ gilt jetzt auch für den Modifikator vor einem Wechsel in ein anderes Programm. Offen wie zuvor: Vollbild auf einem Monitor, Testmatrix der Deckkraft (P10-M1). |
| Testqualität & Abdeckung | 15 % | 9.0 | Reviewer-Tests übernommen, Zusicherungen unverändert, ein Test für den Ablauf ergänzt; die Manager-Tests (`tests_desktop_icons`) und `random_inputs_keep_the_looks_consistent` grün. Lücke wie zuvor: `IconView::apply`/`publish_view` und `current_look` nur unter Windows ausführbar, kein Test für die Reihenfolge `Found` → erster Look. |
| Performance / geringe Last | 10 % | 9.1 | `still_over_focused_desktop` liest Cursor, Fenster unter dem Cursor und Fokus nur einmal beim Ablauf einer zurückgehaltenen Eingabe; sonst unverändert ein Systemaufruf pro Look ohne Eingabe. |
| Codequalität | 10 % | 9.1 | `look` ist mit den drei Zweigen lesbarer als der frühere Ausdruck mit `&&`; jede Stelle, an der `held` endet, ist kommentiert. `publish_view(bool)` ist klein; `publish()` bleibt der Normalfall. |
| Dokumentation | 10 % | 9.1 | `docs/daemon.md:203-209` nennt jetzt die Bedingung beim Ablauf („if the desktop still has the focus and the cursor still rests over it“) und das Verwerfen bei Eingabe anderswo, das Modul-Doc von `activity.rs` und der Doc-Kommentar von `observe_icons` ebenso; CHANGELOG nachgezogen. |

**Rechnung:**
0.35 × 9.1 + 0.20 × 9.0 + 0.15 × 9.0 + 0.10 × 9.1 + 0.10 × 9.1 + 0.10 × 9.1
= 3.185 + 1.800 + 1.350 + 0.910 + 0.910 + 0.910 = **9.065 ≈ 9.1**

## Status früherer Befunde
| Befund | Status | Beleg |
|---|---|---|
| **P10v4-N1** (Niedrig): zurückgehaltene Eingabe spät und ohne Bezug zum Desktop gemeldet | **behoben** | `activity.rs:147-163` (Eingabe, die nicht zählt, setzt `held = None`), `:134-140` und `:172-175` (Ablauf prüft Fokus und Cursor neu). Tests `tests_p10a4::held_input_is_dropped_after_input_elsewhere` (vorher `bug_…`, Meldung bei 20 100 ms; jetzt keine), `held_input_is_dropped_after_the_mouse_moved_to_a_window` (vorher Meldung bei 15 350 ms; jetzt keine), neu `held_input_does_not_count_at_its_expiry_once_the_desktop_lost_the_focus`. Doku `daemon.md:203-209`. |
| Vermuteter Rest von **P10v3-N2**: neue Ansicht zwischen Veröffentlichen und `Found` | **behoben** | `win/icons.rs:160-166` veröffentlicht bei `Lookup::New`/`Missing` keine Ansicht (`publish_view(false)`), erst der nächste Look (`Known`) ruft `publish()`. Alle anderen `publish()`-Aufrufe (`reset`, `unsupported`) betreffen eine bekannte bzw. keine Ansicht. Ein Look, der noch vor `Found` im Worker wartet, gibt der Ansicht Tesseras Zustand; dann stimmt das Gelesene, eine Verwechslung mit „vom Shell gezeigt“ ist ausgeschlossen. Nur unter Windows ausführbar. |
| **P10-M1** (aus Versuch 1): Testmatrix der Deckkraft | **offen** (vor dem Release) | unverändert, ehrlich dokumentiert. |

## Ausgeführte Prüfungen
- **Basis:** Worktree mit `git reset --hard dev` auf `9ae6702`; `git show ee8907f` für
  `activity.rs`, `win/icons.rs`, `manager.rs` (Doc), Doku und CHANGELOG gelesen; `tests_p10a4.rs`
  mit `review-tests/phase-10-attempt-4.rs` verglichen (nur Umbenennungen und Kommentare, ein Test
  ergänzt).
- **Tests:**
  - `cargo +1.97.0 test -p tessera-daemon` (Debug) → siehe Bericht Phase 3 (alle grün).
  - Eigene Tests `review-tests/phase-10-attempt-5.rs` in einer Kopie des Workspace außerhalb des
    Repositorys (als `desktop_icons/review_p10a5.rs` in `activity.rs` eingehängt): 4 von 4 grün;
    im selben Lauf alle 56 Tests mit `desktop_icons` im Namen grün.
- **Clippy/Format:** `cargo +1.97.0 clippy -p tessera-core -p tessera-daemon -p tessera-config
  --all-targets --locked -- -D warnings` (Ziel `x86_64-pc-windows-msvc`, mit dem Windows-Code)
  sauber; `cargo fmt --all -- --check` sauber.
- Kein Zugriff auf Explorer, Desktop-Icons oder Tessera-Pipes.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig
Keine neuen.

### Hinweis ohne Befund
- **Win-Taste und Startmenü:** Ob das Drücken der Win-Taste auf dem Desktop zählt, hängt davon ab,
  ob das Startmenü beim nächsten Look (alle `LOOK_MS`) schon den Fokus hat. Liegt der Look zwischen
  Loslassen und Fokuswechsel, zählt der Tastendruck (mein Test
  `ok_win_key_counts_only_if_the_desktop_still_has_the_focus_at_the_next_look`). Das Zeitfenster
  ist die Zeit, die der Explorer zum Öffnen des Menüs braucht; die Doku verspricht nicht mehr.

## Was nur unter echtem Windows prüfbar ist
- Die Reihenfolge von `TaskbarCreated`, `Found` und dem ersten Look einer neuen Ansicht
  (`publish_view`).
- `GetAsyncKeyState` und `GetForegroundWindow` zum Zeitpunkt des Loslassens der Win-Taste (siehe
  Hinweis), auch mit erhöhtem Vordergrundprogramm.
- Die Testmatrix der Deckkraft (P10-M1); die Zeit, die ein beschäftigter Explorer für `SW_HIDE`
  braucht.

## Begründung der Note
Beide Reste aus Versuch 4 sind an der vorgeschlagenen Stelle behoben, mit unveränderten
Reviewer-Tests und einem ergänzten Test; Doku und CHANGELOG beschreiben das Verhalten jetzt genau.
Neue Befunde gibt es nicht. Höher nicht, weil die Windows-Seite (`IconView`, `current_look`) und
die Deckkraft weiterhin nur am echten System prüfbar sind.

Rechnerisch **9.065 ≈ 9.1**, über der Schwelle von 8.5. **BESTANDEN.**

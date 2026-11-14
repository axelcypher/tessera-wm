# Phase 6 – Einstellungsanwendung (Nachprüfung: P6v17-M1/N1), Versuch 18
**Note: 9.0 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Branch `fix/settings-layout` (Worktree `.claude/worktrees/settings-layout`), Behebung `30c4148`
(fix(settings): review findings of phase 6, attempt 17) und kurz die ganze Änderung
`9cf6370..HEAD` (Device layout als Spalte mit Neueinpassung, Auswahlkacheln teilen die Zeile,
App-Liste und App scrollen getrennt).

Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-6-attempt-18.rs`. Sie liefen vorübergehend über ein `#[path]`-Modul
`review_p6a18` in `ui/mod.rs`; der Eintrag ist wieder entfernt, `mod.rs` ist unverändert.

| Prüfung | Ergebnis |
|---|---|
| `cargo +1.97.0 fmt --all -- --check` | sauber |
| `cargo +1.97.0 clippy -p tessera-settings --all-targets -- -D warnings` | sauber |
| `cargo +1.97.0 test -p tessera-settings` | grün (Bibliothek 452, 2 ignoriert; Integrationstests grün), darin die übernommenen Tests `review_p6a17` (5) |
| meine 2 Review-Tests | grün |
| Gegenprobe: alte Formel `shared.clamp(..)` statt der Behebung | mein Kacheltest meldet 8025 Umbrüche, also trennscharf |

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 9.0 | M1 und N1 sind behoben. Die Kacheln bleiben in einer Zeile bei 2–4 Kacheln, bei 100–200 % Skalierung und bei krummen Breiten. Eine neu gewählte App beginnt oben, jede App behält ihre Stelle. Das Zeichnen schreibt nichts. |
| Feature-Vollständigkeit | 20 % | 9.0 | Alle drei Wünsche halten jetzt auch bei den Breiten, an denen Versuch 17 scheiterte (880 pt bei 3 Kacheln). Offen bleibt nur der Hinweis aus Versuch 17: Ein Sprung zu einer App weit unten scrollt die Liste nicht zu ihrer Zeile. |
| Testqualität & Abdeckung | 15 % | 8.8 | Die Review-Tests aus Versuch 17 sind übernommen und grün. Krumme Skalierungen und das Verhalten im Klick-Frame deckt die reguläre Suite noch nicht ab, das tun meine Tests. |
| Performance / geringe Last | 10 % | 9.0 | Unverändert: Die Behebung ist eine Rundung und eine verschobene Zeile. Je gezeigter App bleibt ein kleiner Scroll-Zustand im Speicher von egui. |
| Codequalität | 10 % | 9.0 | Beide Behebungen sind minimal und an der richtigen Stelle, die Kommentare nennen den Grund. Kein `unwrap`/`expect`. |
| Dokumentation | 10 % | 9.0 | Der Kommentar „Every app keeps its own place“ (`rules_page.rs:120-121`) stimmt jetzt. CHANGELOG und `docs/settings.md` passen weiter. |

**Rechnung:** 0.35·9.0 + 0.20·9.0 + 0.15·8.8 + 0.10·9.0 + 0.10·9.0 + 0.10·9.0
= 3.150 + 1.800 + 1.320 + 0.900 + 0.900 + 0.900 = **8.97 ≈ 9.0**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P6v17-M1 (Mittel) – letzte Auswahlkachel bricht um | **behoben** | `kit.rs:395`: `(shared - 0.5).floor()` vor dem `clamp`. Die Kacheln sind ganze Punkte breit und lassen 0.5–1.5 pt je Kachel frei. Mein Test `quick_choice_rows_fit_at_fractional_widths_and_scales` prüft 2, 3 und 4 Kacheln bei 100, 125, 150, 175 und 200 % und bei verfügbaren Breiten in Schritten von 0.37 pt, von der schmalsten passenden Zeile bis über die breitesten Kacheln hinaus. Ergebnis: kein Umbruch, keine Kachel ragt über die Zeile, und die Kacheln sind höchstens 2 pt schmaler als ohne Abzug. Auch das Randband direkt über `CHOICE_WIDTH` (dort greift `clamp` und die Zeile ist genau voll) bricht nicht um, weil die Kacheln dann ganzzahlig sind. |
| P6v17-N1 (Niedrig) – Scroll-Stelle geht beim Wechsel verloren | **behoben** | `rules_page.rs:153`: `shown_app` wird erst nach `app_list` gelesen. Mein Test `a_new_app_starts_at_the_top_and_long_apps_keep_their_own_places`: Zwei lange Apps, verschieden weit gescrollt, dann eine kurze App und zurück. Beide stehen wieder an ihrer Stelle. Eine neu gewählte App steht schon im Frame des Loslassens oben, im Frame des Drückens ist noch die alte App gewählt (richtig). Der übernommene Test `every_app_keeps_its_own_place` ist grün. |

## Neue Befunde

Keine.

Hinweis für die Übernahme meiner Tests: Ein Klick in der App-Liste lässt egui den ersten Durchlauf
des Frames verwerfen (`request_discard`). Eine Test-Hilfe, die den Seiteninhalt nur im ersten
Durchlauf zeichnet (`FnOnce` mit `take()`, wie in `review_p6a17.rs::frame_of`), liefert in diesem
Frame eine leere Ausgabe. Meine Hilfe zeichnet in jedem Durchlauf (`FnMut`). Den Produktcode
betrifft das nicht.

## Geprüft (kurz)

- `kit.rs`: `choice_size` misst den Text mit derselben gerundeten Breite, mit der `choice_tile`
  zeichnet. Höhe und Umbruch der Beschreibung passen also weiter zusammen.
- `rules_page.rs`: Die ID des Detailbereichs entsteht im Closure nach der Liste. Sprünge (Suche,
  Probleme) setzen `rule_app` in `follow_highlight` vor beiden Bereichen und sind deshalb nicht
  betroffen; `a_jump_scrolls_inside_the_app_scroll_area` ist grün.
- `device_layout.rs` und der Rest von `9cf6370..HEAD`: seit Versuch 17 unverändert, die Tests
  dazu sind grün.

## Nicht geprüft

Keine Programme gestartet, keine Bedienung des Desktops (Vorgabe). Skalierung nur über
`set_pixels_per_point` im kopflosen egui-Kontext; die Darstellung am echten Fenster mit 125 % und
150 % prüft der Auftraggeber.
